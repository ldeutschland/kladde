use base64::{Engine, engine::general_purpose::STANDARD};
use kladde_sync::cloud::{Changes, CloudDb, Failure, Modify, Record, Value, Watcher, ZoneChanges};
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

type Progressed = extern "C" fn(*mut c_void, f64);

pub type Signal = extern "C" fn();

unsafe extern "C" {
    fn kladde_cloud_call(
        request: *const u8,
        length: usize,
        context: *mut c_void,
        reply: Replied,
        progressed: Option<Progressed>,
    );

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

struct Waiting {
    answer: oneshot::Sender<Vec<u8>>,
    watcher: Option<Watcher>,
}

extern "C" fn replied(context: *mut c_void, bytes: *const u8, length: usize) {
    let waiting = unsafe { Box::from_raw(context.cast::<Waiting>()) };
    let answer = match bytes.is_null() || length > MAX_REPLY {
        true => Vec::new(),
        false => unsafe { std::slice::from_raw_parts(bytes, length) }.to_vec(),
    };

    let _ = waiting.answer.send(answer);
}

extern "C" fn progressed(context: *mut c_void, share: f64) {
    let waiting = unsafe { &*context.cast::<Waiting>() };

    if let Some(watcher) = &waiting.watcher
        && share.is_finite()
    {
        watcher.moved(share.clamp(0.0, 1.0));
    }
}

async fn call(request: &Request<'_>) -> Result<Answer, Failure> {
    call_watched(request, None).await
}

async fn call_watched(request: &Request<'_>, watcher: Option<Watcher>) -> Result<Answer, Failure> {
    let body = serde_json::to_vec(request).map_err(|_| Failure::Refused)?;
    let (send, receive) = oneshot::channel::<Vec<u8>>();
    let progress = watcher.is_some().then_some(progressed as Progressed);
    let waiting = Waiting {
        answer: send,
        watcher,
    };

    let context = Box::into_raw(Box::new(waiting)).cast::<c_void>();

    unsafe { kladde_cloud_call(body.as_ptr(), body.len(), context, replied, progress) };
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

    unsafe {
        kladde_cloud_call(
            body.as_ptr(),
            body.len(),
            std::ptr::null_mut(),
            ignored,
            None,
        )
    };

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

    async fn fetch_with(
        &self,
        zone: &str,
        names: &[String],
        keys: Option<&[&'static str]>,
        watcher: Option<Watcher>,
    ) -> Result<Vec<Option<Record>>, Failure> {
        self.verified().await?;
        let request = Request {
            names: Some(names),
            keys: keys.map(<[&str]>::to_vec),
            ..self.request("fetch", Some(zone))
        };

        let records = call_watched(&request, watcher)
            .await?
            .records
            .ok_or(Failure::Refused)?;

        records
            .into_iter()
            .map(|record| record.map(record_of).transpose())
            .collect()
    }
}

impl CloudDb for SwiftCloudDb {
    async fn fetch(
        &self,
        zone: &str,
        names: &[String],
        keys: Option<&[&'static str]>,
    ) -> Result<Vec<Option<Record>>, Failure> {
        self.fetch_with(zone, names, keys, None).await
    }

    async fn fetch_watched(
        &self,
        zone: &str,
        names: &[String],
        keys: Option<&[&'static str]>,
        watcher: Watcher,
    ) -> Result<Vec<Option<Record>>, Failure> {
        self.fetch_with(zone, names, keys, Some(watcher)).await
    }

    async fn modify(&self, modify: Modify) -> Result<(), Failure> {
        self.verified().await?;
        let Modify {
            zone,
            save,
            delete,
            atomic,
            overwrite,
            watcher,
        } = modify;
        let save = save
            .into_iter()
            .map(wire_record)
            .collect::<Result<Vec<_>, Failure>>()?;
        let request = Request {
            save: Some(save),
            delete: Some(&delete),
            atomic: Some(atomic),
            overwrite: Some(overwrite),
            ..self.request("modify", Some(&zone))
        };

        call_watched(&request, watcher).await.map(drop)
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

    async fn zone_changes(&self, token: Option<&[u8]>) -> Result<ZoneChanges, Failure> {
        self.verified().await?;
        let request = Request {
            token: token.map(|token| STANDARD.encode(token)),
            ..self.request("zoneChanges", None)
        };

        let answer = call(&request).await?;
        let token = answer.token.ok_or(Failure::Refused)?;

        Ok(ZoneChanges {
            changed: answer.zones.unwrap_or_default(),
            deleted: answer.deleted.unwrap_or_default(),
            token: STANDARD.decode(token).map_err(|_| Failure::Refused)?,
        })
    }

    fn pause_requested(&self) -> bool {
        crate::platform::app_lifecycle::pause_requested()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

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

    const SWIFT: &str = include_str!("../native/cloudkit.swift");

    const ASSET: &str = "/Users/a/Library/Caches/cloudkit-in/6F9619FF-8B86-D011-B42D-00C04FC964FF";

    fn swift_fields(declaration: &str) -> BTreeSet<&'static str> {
        let body = SWIFT.split(declaration).nth(1).expect("a Swift wire type");
        let body = body.split("\n}").next().unwrap_or_default();

        body.lines()
            .filter_map(|line| line.trim().strip_prefix("var "))
            .filter_map(|line| line.split(':').next())
            .collect()
    }

    fn keys(sent: &serde_json::Value) -> BTreeSet<String> {
        sent.as_object()
            .expect("a JSON object")
            .keys()
            .cloned()
            .collect()
    }

    fn quoted_after<'a>(text: &'a str, marker: &str) -> Vec<&'a str> {
        text.split(marker)
            .skip(1)
            .filter_map(|rest| rest.split('"').next())
            .collect()
    }

    fn wire(fields: Vec<(&str, WireValue)>, tag: Option<&str>) -> WireRecord {
        WireRecord {
            name: "h.x".into(),
            kind: "Head".into(),
            tag: tag.map(Into::into),
            fields: fields
                .into_iter()
                .map(|(key, value)| (key.into(), value))
                .collect(),
        }
    }

    #[test]
    fn every_request_field_rust_sends_is_one_the_bridge_reads() {
        let names = vec!["h.x".to_string()];
        let request = Request {
            names: Some(&names),
            keys: Some(vec!["seq"]),
            save: Some(vec![wire(vec![("seq", WireValue::Int(3))], Some("AAE="))]),
            delete: Some(&names),
            atomic: Some(true),
            overwrite: Some(false),
            token: Some("AAE=".into()),
            long_lived: Some(true),
            cellular: Some(false),
            ..SwiftCloudDb {
                container: "iCloud.test",
            }
            .request("modify", Some("s.x"))
        };

        let sent = serde_json::to_value(&request).unwrap();
        let read = swift_fields("private struct Request: Decodable {");
        let record = swift_fields("private struct WireRecord: Codable {");

        assert!(keys(&sent).iter().all(|key| read.contains(key.as_str())));
        assert!(
            keys(&sent["save"][0])
                .iter()
                .all(|key| record.contains(key.as_str()))
        );
    }

    #[test]
    fn rust_reads_every_field_the_bridge_sends() {
        let reply: serde_json::Map<String, serde_json::Value> =
            swift_fields("private struct Reply: Encodable {")
                .into_iter()
                .map(|key| (key.to_string(), serde_json::Value::Null))
                .collect();
        let record =
            serde_json::json!({"name": "h.x", "kind": "Head", "tag": "AAE=", "fields": {}});
        let failure = serde_json::json!({"kind": "busy", "retry": 5, "partial": {}});
        let values = [
            serde_json::json!({"int": 1}),
            serde_json::json!({"text": "t"}),
            serde_json::json!({"bytes": "AAE="}),
            serde_json::json!({"asset": ASSET}),
        ];
        let value_keys: BTreeSet<String> = values.iter().flat_map(keys).collect();
        let as_strings = |fields: BTreeSet<&str>| -> BTreeSet<String> {
            fields.into_iter().map(Into::into).collect()
        };

        assert!(reply.contains_key("records") && reply.contains_key("failure"));
        assert!(serde_json::from_value::<Answer>(reply.into()).is_ok());
        assert_eq!(
            keys(&record),
            as_strings(swift_fields("private struct WireRecord: Codable {"))
        );
        assert!(serde_json::from_value::<WireRecord>(record).is_ok());
        assert_eq!(
            keys(&failure),
            as_strings(swift_fields("private struct WireFailure: Codable {"))
        );
        assert!(serde_json::from_value::<WireFailure>(failure).is_ok());
        assert_eq!(
            value_keys,
            as_strings(swift_fields("private struct WireValue: Codable {"))
        );
        assert!(
            values
                .into_iter()
                .all(|value| serde_json::from_value::<WireValue>(value).is_ok())
        );
    }

    #[test]
    fn every_failure_the_bridge_reports_keeps_its_meaning() {
        let failure = |kind: &str, retry| WireFailure {
            kind: kind.into(),
            retry,
            partial: None,
        };

        let cases = [
            ("changed", Failure::Changed),
            ("missing", Failure::Missing),
            ("zoneMissing", Failure::ZoneMissing),
            ("zoneDeleted", Failure::ZoneDeleted),
            ("full", Failure::Full),
            ("busy", Failure::Busy(0)),
            ("network", Failure::Network),
            ("account", Failure::Account),
            ("limit", Failure::Limit),
            ("expired", Failure::Expired),
            ("refused", Failure::Refused),
            ("never heard of", Failure::Refused),
        ];
        let partial = WireFailure {
            kind: "partial".into(),
            retry: None,
            partial: Some(BTreeMap::from([("u.x.1".into(), failure("changed", None))])),
        };

        let kinds_body = SWIFT
            .split("private func failureKind")
            .nth(1)
            .and_then(|rest| rest.split("\n}").next())
            .expect("the Swift failure kinds");
        let mut sent = quoted_after(kinds_body, "return \"");

        sent.extend(quoted_after(SWIFT, ".fail(\""));
        sent.extend(quoted_after(SWIFT, "WireFailure(kind: \""));

        for (kind, meaning) in cases {
            assert_eq!(failure_of(failure(kind, None)), meaning);
        }

        assert_eq!(failure_of(failure("busy", Some(30))), Failure::Busy(30));
        assert_eq!(
            failure_of(partial),
            Failure::Partial(BTreeMap::from([("u.x.1".into(), Failure::Changed)]))
        );
        assert!(sent.len() > 10);

        for kind in sent {
            let meaning = failure_of(failure(kind, None));

            assert!(kind == "refused" || meaning != Failure::Refused, "{kind}");
        }
    }

    #[test]
    fn a_reply_from_the_bridge_becomes_records() {
        let sent = serde_json::json!({
            "records": [
                {
                    "name": "h.x",
                    "kind": "Head",
                    "tag": "AAEC",
                    "fields": {
                        "seq": {"int": 3},
                        "snapshot": {"text": "s"},
                        "digest": {"bytes": "AQID"},
                        "envelopeFile": {"asset": ASSET}
                    }
                },
                null
            ]
        });
        let answer: Answer = serde_json::from_value(sent).unwrap();
        let mut records = answer.records.unwrap().into_iter();
        let head = record_of(records.next().flatten().unwrap()).unwrap();

        assert_eq!(head.tag, Some(vec![0, 1, 2]));
        assert_eq!(head.fields["seq"], Value::Int(3));
        assert_eq!(head.fields["snapshot"], Value::Text("s".into()));
        assert_eq!(head.fields["digest"], Value::Bytes(vec![1, 2, 3]));
        assert_eq!(head.fields["envelopeFile"], Value::Asset(ASSET.into()));
        assert!(records.next().flatten().is_none());
    }

    #[test]
    fn a_malformed_reply_from_the_bridge_is_refused() {
        let outside = vec![("file", WireValue::Asset("/etc/passwd".into()))];
        let not_base64 = vec![("digest", WireValue::Bytes("not base64!".into()))];

        assert!(serde_json::from_str::<Answer>(r#"{"surprise": true}"#).is_err());
        assert_eq!(record_of(wire(outside, None)).err(), Some(Failure::Refused));
        assert_eq!(
            record_of(wire(not_base64, None)).err(),
            Some(Failure::Refused)
        );
        assert_eq!(
            record_of(wire(Vec::new(), Some("%%"))).err(),
            Some(Failure::Refused)
        );
    }
}
