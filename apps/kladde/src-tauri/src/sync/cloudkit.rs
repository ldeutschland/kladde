use base64::{Engine, engine::general_purpose::STANDARD};
use kladde_sync::cloud::{Changes, CloudDb, Failure, Modify, Record, Value};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    ffi::c_void,
    path::{Component, PathBuf},
    sync::{Mutex, MutexGuard, PoisonError},
};

use tokio::sync::oneshot;

pub const CONTAINER: Option<&str> = option_env!("KLADDE_ICLOUD_CONTAINER");

const MAX_REPLY: usize = 128 * 1024 * 1024;

const CALL_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(15 * 60);

const MAX_IDENTITY: usize = 255;

const INCOMING_FOLDER: &str = "cloudkit-in";

const STALE_INCOMING_SECONDS: f64 = 30.0 * 60.0;

type Replied = extern "C" fn(*mut c_void, *const u8, usize);

pub type Signal = extern "C" fn();

unsafe extern "C" {
    fn kladde_cloud_call(request: *const u8, length: usize, context: *mut c_void, reply: Replied);

    fn kladde_cloud_listen(pushed: Signal, account_changed: Signal);

    fn kladde_cloud_sweep(older_than: f64);
}

enum Bound {
    Unloaded,
    Nobody,
    Account(String),
}

struct Binding {
    bound: Bound,
    confirmed: bool,
    generation: u64,
}

enum Check {
    Pass,
    Refuse,
    Ask(String, u64),
}

static BINDING: Mutex<Binding> = Mutex::new(Binding {
    bound: Bound::Unloaded,
    confirmed: false,
    generation: 0,
});

fn binding() -> MutexGuard<'static, Binding> {
    BINDING.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn bind_identity(expected: Option<String>) {
    let mut binding = binding();

    binding.bound = expected.map_or(Bound::Nobody, Bound::Account);
    binding.confirmed = false;
    binding.generation += 1;
}

pub fn identity_changed() {
    let mut binding = binding();

    binding.confirmed = false;
    binding.generation += 1;
}

pub fn identity_confirmed() -> bool {
    let binding = binding();

    matches!(binding.bound, Bound::Account(_)) && binding.confirmed
}

fn check() -> Check {
    let binding = binding();

    match &binding.bound {
        Bound::Unloaded => Check::Refuse,
        Bound::Nobody => Check::Pass,
        Bound::Account(_) if binding.confirmed => Check::Pass,
        Bound::Account(expected) => Check::Ask(expected.clone(), binding.generation),
    }
}

fn confirm(generation: u64) {
    let mut binding = binding();

    if binding.generation == generation {
        binding.confirmed = true;
    }
}

fn valid_identity(identity: &str) -> bool {
    !identity.is_empty()
        && identity.len() <= MAX_IDENTITY
        && identity.chars().all(|letter| letter.is_ascii_graphic())
}

pub fn listen(pushed: Signal, account_changed: Signal) {
    unsafe { kladde_cloud_listen(pushed, account_changed) };
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum WireValue {
    Int(i64),
    Text(String),
    Bytes(String),
    Asset(String),
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WireRecord {
    name: String,
    kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tag: Option<String>,
    fields: BTreeMap<String, WireValue>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WireFailure {
    kind: String,
    #[serde(default)]
    retry: Option<u64>,
    #[serde(default)]
    partial: Option<BTreeMap<String, WireFailure>>,
}

#[derive(Serialize, Default)]
struct Request<'a> {
    op: &'a str,
    container: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    zone: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    names: Option<&'a [String]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    keys: Option<Vec<&'a str>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    save: Option<Vec<WireRecord>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    delete: Option<&'a [String]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    atomic: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    overwrite: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    token: Option<String>,
    #[serde(rename = "longLived", skip_serializing_if = "Option::is_none")]
    long_lived: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    cellular: Option<bool>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct Answer {
    #[serde(default)]
    failure: Option<WireFailure>,
    #[serde(default)]
    records: Option<Vec<Option<WireRecord>>>,
    #[serde(default)]
    changed: Option<Vec<WireRecord>>,
    #[serde(default)]
    deleted: Option<Vec<String>>,
    #[serde(default)]
    token: Option<String>,
    #[serde(default)]
    more: Option<bool>,
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    zones: Option<Vec<String>>,
    #[serde(default)]
    identity: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CloudStatus {
    Available,
    NoAccount,
    Restricted,
    TemporarilyUnavailable,
    Unknown,
}

fn failure_of(wire: WireFailure) -> Failure {
    match wire.kind.as_str() {
        "changed" => Failure::Changed,
        "missing" => Failure::Missing,
        "zoneMissing" => Failure::ZoneMissing,
        "zoneDeleted" => Failure::ZoneDeleted,
        "full" => Failure::Full,
        "busy" => Failure::Busy(wire.retry.unwrap_or(0)),
        "network" => Failure::Network,
        "account" => Failure::Account,
        "limit" => Failure::Limit,
        "expired" => Failure::Expired,
        "partial" => partial_of(wire.partial.unwrap_or_default()),
        _ => Failure::Refused,
    }
}

fn partial_of(failures: BTreeMap<String, WireFailure>) -> Failure {
    Failure::Partial(
        failures
            .into_iter()
            .map(|(name, failure)| (name, failure_of(failure)))
            .collect(),
    )
}

fn wire_value(value: Value) -> Result<WireValue, Failure> {
    Ok(match value {
        Value::Int(int) => WireValue::Int(int),
        Value::Text(text) => WireValue::Text(text),
        Value::Bytes(bytes) => WireValue::Bytes(STANDARD.encode(bytes)),
        Value::Asset(path) => WireValue::Asset(path.to_str().ok_or(Failure::Refused)?.into()),
    })
}

fn value_of(wire: WireValue) -> Result<Value, Failure> {
    Ok(match wire {
        WireValue::Int(int) => Value::Int(int),
        WireValue::Text(text) => Value::Text(text),
        WireValue::Bytes(text) => {
            Value::Bytes(STANDARD.decode(text).map_err(|_| Failure::Refused)?)
        }
        WireValue::Asset(path) => Value::Asset(incoming_path(path)?),
    })
}

fn incoming_path(path: String) -> Result<PathBuf, Failure> {
    let path = PathBuf::from(path);
    let named = path
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| uuid::Uuid::parse_str(name).is_ok());
    let kept = path
        .parent()
        .and_then(|parent| parent.file_name())
        .is_some_and(|folder| folder == INCOMING_FOLDER);
    let plain = path.is_absolute()
        && path
            .components()
            .all(|part| matches!(part, Component::RootDir | Component::Normal(_)));

    match named && kept && plain {
        true => Ok(path),
        false => Err(Failure::Refused),
    }
}

fn wire_record(record: Record) -> Result<WireRecord, Failure> {
    let fields = record
        .fields
        .into_iter()
        .map(|(key, value)| Ok((key, wire_value(value)?)))
        .collect::<Result<_, Failure>>()?;

    Ok(WireRecord {
        name: record.name,
        kind: record.kind,
        tag: record.tag.map(|tag| STANDARD.encode(tag)),
        fields,
    })
}

fn record_of(wire: WireRecord) -> Result<Record, Failure> {
    let fields = wire
        .fields
        .into_iter()
        .map(|(key, value)| Ok((key, value_of(value)?)))
        .collect::<Result<_, Failure>>()?;
    let tag = wire
        .tag
        .map(|tag| STANDARD.decode(tag).map_err(|_| Failure::Refused))
        .transpose()?;

    Ok(Record {
        name: wire.name,
        kind: wire.kind,
        fields,
        tag,
    })
}

extern "C" fn replied(context: *mut c_void, bytes: *const u8, length: usize) {
    let waiting = unsafe { Box::from_raw(context.cast::<oneshot::Sender<Vec<u8>>>()) };
    let answer = match bytes.is_null() || length > MAX_REPLY {
        true => Vec::new(),
        false => unsafe { std::slice::from_raw_parts(bytes, length) }.to_vec(),
    };

    let _ = waiting.send(answer);
}

async fn call(request: &Request<'_>) -> Result<Answer, Failure> {
    let body = serde_json::to_vec(request).map_err(|_| Failure::Refused)?;
    let (send, receive) = oneshot::channel::<Vec<u8>>();
    let context = Box::into_raw(Box::new(send)).cast::<c_void>();

    unsafe { kladde_cloud_call(body.as_ptr(), body.len(), context, replied) };
    let bytes = tokio::time::timeout(CALL_TIMEOUT, receive)
        .await
        .map_err(|_| Failure::Network)?
        .map_err(|_| Failure::Network)?;
    let answer: Answer = serde_json::from_slice(&bytes).map_err(|_| Failure::Refused)?;

    match answer.failure {
        Some(failure) => Err(failure_of(failure)),
        None => Ok(answer),
    }
}

extern "C" fn ignored(_: *mut c_void, _: *const u8, _: usize) {}

pub fn submit_detached(
    db: &SwiftCloudDb,
    zone: &str,
    records: Vec<Record>,
    cellular: bool,
) -> bool {
    if !identity_confirmed() {
        return false;
    }

    let Ok(save) = records
        .into_iter()
        .map(wire_record)
        .collect::<Result<Vec<_>, _>>()
    else {
        return false;
    };

    let request = Request {
        save: Some(save),
        atomic: Some(false),
        overwrite: Some(false),
        long_lived: Some(true),
        cellular: Some(cellular),
        ..db.request("modify", Some(zone))
    };

    let Ok(body) = serde_json::to_vec(&request) else {
        return false;
    };

    unsafe { kladde_cloud_call(body.as_ptr(), body.len(), std::ptr::null_mut(), ignored) };

    true
}

pub fn sweep_incoming() {
    unsafe { kladde_cloud_sweep(0.0) };
}

pub fn sweep_stale_incoming() {
    unsafe { kladde_cloud_sweep(STALE_INCOMING_SECONDS) };
}

#[derive(Clone, Copy)]
pub struct SwiftCloudDb {
    container: &'static str,
}

impl SwiftCloudDb {
    pub fn configured() -> Option<Self> {
        CONTAINER.map(|container| Self { container })
    }

    fn request<'a>(&'a self, op: &'a str, zone: Option<&'a str>) -> Request<'a> {
        Request {
            op,
            container: self.container,
            zone,
            ..Request::default()
        }
    }

    pub async fn status(&self) -> Result<CloudStatus, Failure> {
        let answer = call(&self.request("account", None)).await?;

        Ok(match answer.status.as_deref() {
            Some("available") => CloudStatus::Available,
            Some("noAccount") => CloudStatus::NoAccount,
            Some("restricted") => CloudStatus::Restricted,
            Some("temporarilyUnavailable") => CloudStatus::TemporarilyUnavailable,
            _ => CloudStatus::Unknown,
        })
    }

    pub async fn identity(&self) -> Result<String, Failure> {
        let answer = call(&self.request("identity", None)).await?;

        answer
            .identity
            .filter(|identity| valid_identity(identity))
            .ok_or(Failure::Refused)
    }

    async fn verified(&self) -> Result<(), Failure> {
        let (expected, generation) = match check() {
            Check::Pass => return Ok(()),
            Check::Refuse => return Err(Failure::Account),
            Check::Ask(expected, generation) => (expected, generation),
        };

        if self.identity().await? != expected {
            return Err(Failure::Account);
        }

        confirm(generation);

        Ok(())
    }

    pub async fn subscribe(&self) -> Result<(), Failure> {
        self.verified().await?;

        call(&self.request("subscribe", None)).await.map(drop)
    }
}

impl CloudDb for SwiftCloudDb {
    async fn fetch(
        &self,
        zone: &str,
        names: &[String],
        keys: Option<&[&'static str]>,
    ) -> Result<Vec<Option<Record>>, Failure> {
        self.verified().await?;
        let request = Request {
            names: Some(names),
            keys: keys.map(<[&str]>::to_vec),
            ..self.request("fetch", Some(zone))
        };

        let records = call(&request).await?.records.ok_or(Failure::Refused)?;

        records
            .into_iter()
            .map(|record| record.map(record_of).transpose())
            .collect()
    }

    async fn modify(&self, modify: Modify) -> Result<(), Failure> {
        self.verified().await?;
        let save = modify
            .save
            .into_iter()
            .map(wire_record)
            .collect::<Result<Vec<_>, Failure>>()?;
        let request = Request {
            save: Some(save),
            delete: Some(&modify.delete),
            atomic: Some(modify.atomic),
            overwrite: Some(modify.overwrite),
            ..self.request("modify", Some(&modify.zone))
        };

        call(&request).await.map(drop)
    }

    async fn changes(
        &self,
        zone: &str,
        token: Option<&[u8]>,
        keys: &[&'static str],
    ) -> Result<Changes, Failure> {
        self.verified().await?;
        let request = Request {
            keys: Some(keys.to_vec()),
            token: token.map(|token| STANDARD.encode(token)),
            ..self.request("changes", Some(zone))
        };

        let answer = call(&request).await?;
        let token = answer.token.ok_or(Failure::Refused)?;

        Ok(Changes {
            changed: answer
                .changed
                .unwrap_or_default()
                .into_iter()
                .map(record_of)
                .collect::<Result<_, Failure>>()?,
            deleted: answer.deleted.unwrap_or_default(),
            token: STANDARD.decode(token).map_err(|_| Failure::Refused)?,
            more: answer.more.unwrap_or(false),
        })
    }

    async fn create_zone(&self, zone: &str) -> Result<(), Failure> {
        self.verified().await?;
        call(&self.request("createZone", Some(zone)))
            .await
            .map(drop)
    }

    async fn delete_zone(&self, zone: &str) -> Result<(), Failure> {
        self.verified().await?;
        call(&self.request("deleteZone", Some(zone)))
            .await
            .map(drop)
    }

    async fn zones(&self) -> Result<Vec<String>, Failure> {
        self.verified().await?;
        call(&self.request("zones", None))
            .await?
            .zones
            .ok_or(Failure::Refused)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asked() -> (String, u64) {
        match check() {
            Check::Ask(expected, generation) => (expected, generation),
            _ => panic!("no check of the Apple Account was asked for"),
        }
    }

    #[test]
    fn an_account_change_needs_a_fresh_check_of_the_apple_account() {
        assert!(matches!(check(), Check::Refuse));
        assert!(!identity_confirmed());
        bind_identity(Some("_a1b2".into()));
        assert!(!identity_confirmed());
        let (expected, before) = asked();

        assert_eq!(expected, "_a1b2");
        identity_changed();
        confirm(before);
        assert!(!identity_confirmed());
        let (_, current) = asked();

        confirm(current);
        assert!(identity_confirmed());
        assert!(matches!(check(), Check::Pass));
        bind_identity(None);
        assert!(matches!(check(), Check::Pass));
        assert!(!identity_confirmed());
        assert!(valid_identity("_0123abcdef"));
        assert!(!valid_identity(""));
        assert!(!valid_identity("_a b"));
        assert!(!valid_identity(&"x".repeat(MAX_IDENTITY + 1)));
    }

    #[test]
    fn asset_paths_from_the_bridge_stay_in_the_incoming_folder() {
        let id = "6F9619FF-8B86-D011-B42D-00C04FC964FF";
        let kept = format!("/Users/a/Library/Caches/cloudkit-in/{id}");

        assert!(incoming_path(kept).is_ok());

        for outside in [
            "/etc/passwd".to_string(),
            format!("cloudkit-in/{id}"),
            format!("/Users/a/Caches/other/{id}"),
            format!("/Users/a/cloudkit-in/../cloudkit-in/{id}"),
            "/Users/a/Library/Caches/cloudkit-in/notes.txt".to_string(),
        ] {
            assert!(incoming_path(outside).is_err());
        }
    }
}
