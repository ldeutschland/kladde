use super::db::{CloudDb, Failure, Modify, Record, Value};
use super::names::{
    self, ACCOUNT_RECORD, ACCOUNT_ZONE, AUTHOR, BUNDLE, CERT, COST, DEVICE, FORMAT, KEYS, PROOF,
    REMOVAL, RETIRED, REVOKED, SALT, SEEN, SPACE, bytes, expect_kind, int, invalid, named_id,
    optional_bytes, optional_int, text_of,
};

use super::{BATCH_RECORDS, shared::Shared};
use crate::Error;
use ed25519_dalek::VerifyingKey;
use kladde_crypto as c;
use kladde_protocol::{self as p, Certificate, account::AccountBundle};
use std::{
    collections::BTreeMap,
    time::{SystemTime, UNIX_EPOCH},
};

use uuid::Uuid;

const CERT_LIMIT: usize = 4096;

const KEYS_LIMIT: usize = 256 * 1024;

pub(super) const BUNDLE_LIMIT: usize = 64 * 1024;

const COST_LIMIT: usize = 64;

const SALT_BYTES: usize = 16;

const RECENT_SECONDS: i64 = 30 * 24 * 3600;

const DEVICE_KEYS: [&str; 4] = [CERT, FORMAT, SEEN, REVOKED];

const TOUCH_KEYS: [&str; 5] = [CERT, FORMAT, SEEN, REVOKED, BUNDLE];

const SPACE_KEYS: [&str; 2] = [KEYS, FORMAT];

const REMOVAL_KEYS: [&str; 2] = [AUTHOR, PROOF];

const PROOF_LIMIT: usize = 128;

pub struct DeviceEntry {
    pub cert: Certificate,
    pub format: u8,
    pub seen: i64,
    pub revoked: bool,
}

pub struct SpaceEntry {
    pub space: Uuid,
    pub keys: Option<Vec<u8>>,
    pub format: u8,
}

pub struct AccountRecord {
    pub bundle: Vec<u8>,
    pub salt: [u8; SALT_BYTES],
    pub cost: Vec<u8>,
    pub retired: Vec<u8>,
    pub tag: Option<Vec<u8>>,
}

pub struct Rewrapped {
    pub space: Uuid,
    pub opened: Vec<u8>,
    pub next: Vec<u8>,
}

const RETIRED_LIMIT: usize = 512 * 1024;

const ROTATED_AT_ONCE: usize = BATCH_RECORDS / 2 - 1;

const REPLACE_TRIES: usize = 3;

pub fn now_seconds() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs() as i64)
}

fn format_of(record: &Record) -> Result<u8, Error> {
    let format = int(record, FORMAT)?;

    u8::try_from(format).map_err(|_| invalid())
}

fn device_entry(record: &Record) -> Result<DeviceEntry, Error> {
    expect_kind(record, DEVICE)?;
    let cert: Certificate = p::decode(bytes(record, CERT, CERT_LIMIT)?)?;

    if names::device(cert.device) != record.name {
        return Err(invalid());
    }

    Ok(DeviceEntry {
        cert,
        format: format_of(record)?,
        seen: optional_int(record, SEEN)?.unwrap_or(0),
        revoked: optional_int(record, REVOKED)?.unwrap_or(0) != 0,
    })
}

fn space_entry(record: &Record) -> Result<SpaceEntry, Error> {
    expect_kind(record, SPACE)?;

    Ok(SpaceEntry {
        space: named_id(&record.name, "w.").ok_or_else(invalid)?,
        keys: optional_bytes(record, KEYS, KEYS_LIMIT)?.map(<[u8]>::to_vec),
        format: format_of(record)?,
    })
}

pub async fn account_records<D: CloudDb>(shared: &Shared<D>) -> Result<Vec<Record>, Error> {
    let keys: Vec<&'static str> = DEVICE_KEYS
        .iter()
        .chain(&SPACE_KEYS)
        .chain(&REMOVAL_KEYS)
        .copied()
        .collect();

    match shared.collect_changes(ACCOUNT_ZONE, None, &keys).await {
        Ok(collected) => Ok(collected.changed),
        Err(Failure::ZoneMissing) => Ok(Vec::new()),
        Err(failure) => Err(shared.lost(failure)),
    }
}

pub async fn devices<D: CloudDb>(shared: &Shared<D>) -> Result<Vec<DeviceEntry>, Error> {
    let records = account_records(shared).await?;
    let entries: Vec<DeviceEntry> = records
        .iter()
        .filter(|record| record.kind == DEVICE)
        .map(device_entry)
        .collect::<Result<_, _>>()?;

    for entry in &entries {
        shared.cache_cert(entry.cert.clone());
    }

    Ok(entries)
}

pub async fn spaces<D: CloudDb>(shared: &Shared<D>) -> Result<Vec<SpaceEntry>, Error> {
    let records = account_records(shared).await?;

    records
        .iter()
        .filter(|record| record.kind == SPACE)
        .map(space_entry)
        .collect()
}

pub struct Removal {
    pub space: Uuid,
    pub device: Uuid,
    pub proof: Vec<u8>,
}

fn removal_entry(record: &Record) -> Option<Removal> {
    Some(Removal {
        space: named_id(&record.name, "r.")?,
        device: names::uuid(record, AUTHOR).ok()?,
        proof: bytes(record, PROOF, PROOF_LIMIT).ok()?.to_vec(),
    })
}

pub async fn removals<D: CloudDb>(shared: &Shared<D>) -> Result<Vec<Removal>, Error> {
    let records = account_records(shared).await?;

    Ok(records
        .iter()
        .filter(|record| record.kind == REMOVAL)
        .filter_map(removal_entry)
        .collect())
}

pub async fn recent_formats<D: CloudDb>(shared: &Shared<D>) -> Result<Vec<(Uuid, u8)>, Error> {
    let oldest = now_seconds() - RECENT_SECONDS;

    Ok(devices(shared)
        .await?
        .into_iter()
        .filter(|entry| !entry.revoked && entry.seen >= oldest)
        .map(|entry| (entry.cert.device, entry.format))
        .collect())
}

pub async fn certificate<D: CloudDb>(
    shared: &Shared<D>,
    device: Uuid,
) -> Result<Certificate, Error> {
    if let Some(cert) = shared.cached_cert(device) {
        return Ok(cert);
    }

    let keys = Some(&DEVICE_KEYS[..]);
    let record = shared
        .fetch_one(ACCOUNT_ZONE, names::device(device), keys)
        .await?
        .ok_or(Error::Denied)?;
    let entry = device_entry(&record)?;

    shared.cache_cert(entry.cert.clone());

    Ok(entry.cert)
}

fn device_record(cert: &Certificate, format: u8, tag: Option<Vec<u8>>) -> Result<Record, Error> {
    let mut record = Record::new(names::device(cert.device), DEVICE)
        .with(CERT, Value::Bytes(p::encode(cert)?))
        .with(FORMAT, Value::Int(i64::from(format)))
        .with(SEEN, Value::Int(now_seconds()))
        .with(REVOKED, Value::Int(0));

    record.tag = tag;

    Ok(record)
}

pub async fn enroll<D: CloudDb>(
    shared: &Shared<D>,
    cert: &Certificate,
    format: u8,
) -> Result<(), Error> {
    shared.ensure_account_zone().await?;
    let existing = shared
        .fetch_one(ACCOUNT_ZONE, names::device(cert.device), Some(&DEVICE_KEYS))
        .await?;

    if existing
        .as_ref()
        .map(device_entry)
        .transpose()?
        .is_some_and(|entry| entry.revoked)
    {
        return Err(Error::Auth);
    }

    let record = device_record(cert, format, existing.and_then(|found| found.tag))?;

    save_one(shared, ACCOUNT_ZONE, record, false).await?;
    shared.cache_cert(cert.clone());

    Ok(())
}

pub async fn save_one<D: CloudDb>(
    shared: &Shared<D>,
    zone: &str,
    record: Record,
    overwrite: bool,
) -> Result<(), Error> {
    let modify = Modify {
        zone: zone.into(),
        save: vec![record],
        atomic: true,
        overwrite,
        ..Modify::default()
    };

    shared
        .modify(modify)
        .await
        .map_err(|failure| match failure.of_single() {
            Some(Failure::Changed) => Error::Stale,
            _ => shared.lost(failure),
        })
}

fn only_gone(failures: &BTreeMap<String, Failure>) -> bool {
    !failures.is_empty()
        && failures
            .values()
            .all(|failure| matches!(failure, Failure::Missing | Failure::ZoneMissing))
}

pub async fn delete_quietly<D: CloudDb>(
    shared: &Shared<D>,
    zone: &str,
    names: Vec<String>,
) -> Result<(), Error> {
    for chunk in names.chunks(BATCH_RECORDS) {
        let modify = Modify {
            zone: zone.into(),
            delete: chunk.to_vec(),
            ..Modify::default()
        };

        match shared.modify(modify).await {
            Ok(()) | Err(Failure::ZoneMissing) => {}
            Err(Failure::Partial(failures)) if only_gone(&failures) => {}
            Err(failure) => return Err(shared.lost(failure)),
        }
    }

    Ok(())
}

fn space_record(space: Uuid, keys: Option<&[u8]>, format: u8) -> Record {
    let mut record =
        Record::new(names::space(space), SPACE).with(FORMAT, Value::Int(i64::from(format)));

    if let Some(keys) = keys {
        record.set(KEYS, Value::Bytes(keys.to_vec()));
    }

    record
}

pub async fn save_space<D: CloudDb>(
    shared: &Shared<D>,
    space: Uuid,
    keys: &[u8],
    format: u8,
) -> Result<(), Error> {
    shared.ensure_account_zone().await?;

    save_one(
        shared,
        ACCOUNT_ZONE,
        space_record(space, Some(keys), format),
        false,
    )
    .await
}

pub async fn save_removal<D: CloudDb>(
    shared: &Shared<D>,
    space: Uuid,
    device: Uuid,
    proof: Vec<u8>,
) -> Result<(), Error> {
    shared.ensure_account_zone().await?;
    let record = Record::new(names::removal(space), REMOVAL)
        .with(AUTHOR, text_of(device))
        .with(PROOF, Value::Bytes(proof));

    save_one(shared, ACCOUNT_ZONE, record, true).await?;

    delete_quietly(shared, ACCOUNT_ZONE, vec![names::space(space)]).await
}

pub async fn account_record<D: CloudDb>(
    shared: &Shared<D>,
) -> Result<Option<AccountRecord>, Error> {
    let found = shared
        .fetch_one(
            ACCOUNT_ZONE,
            ACCOUNT_RECORD.into(),
            Some(&[BUNDLE, SALT, COST, RETIRED]),
        )
        .await?;
    let Some(record) = found else {
        return Ok(None);
    };

    expect_kind(&record, names::ACCOUNT)?;

    Ok(Some(AccountRecord {
        bundle: bytes(&record, BUNDLE, BUNDLE_LIMIT)?.to_vec(),
        salt: bytes(&record, SALT, SALT_BYTES)?
            .try_into()
            .map_err(|_| invalid())?,
        cost: bytes(&record, COST, COST_LIMIT)?.to_vec(),
        retired: optional_bytes(&record, RETIRED, RETIRED_LIMIT)?
            .map(<[u8]>::to_vec)
            .unwrap_or_default(),
        tag: record.tag.clone(),
    }))
}

pub async fn create_account_record<D: CloudDb>(
    shared: &Shared<D>,
    account: &AccountRecord,
    space: Uuid,
    format: u8,
) -> Result<(), Error> {
    shared.ensure_account_zone().await?;
    let modify = Modify {
        zone: ACCOUNT_ZONE.into(),
        save: vec![account_fields(account), space_record(space, None, format)],
        atomic: true,
        ..Modify::default()
    };

    shared
        .modify(modify)
        .await
        .map_err(|failure| match failure.only_lost_races() {
            true => Error::Conflict,
            false => shared.lost(failure),
        })
}

fn account_fields(account: &AccountRecord) -> Record {
    let mut record = Record::new(ACCOUNT_RECORD.into(), names::ACCOUNT)
        .with(BUNDLE, Value::Bytes(account.bundle.clone()))
        .with(SALT, Value::Bytes(account.salt.to_vec()))
        .with(COST, Value::Bytes(account.cost.clone()))
        .with(RETIRED, Value::Bytes(account.retired.clone()));

    record.tag = account.tag.clone();

    record
}

fn is_active_device(record: &Record) -> bool {
    let revoked = optional_int(record, REVOKED).ok().flatten().unwrap_or(0);

    record.kind == DEVICE && revoked == 0
}

fn revoked(mut record: Record) -> Record {
    record.set(REVOKED, Value::Int(1));

    record
}

fn rewrapped_record(records: &[Record], entry: &Rewrapped) -> Option<Record> {
    let name = names::space(entry.space);
    let mut record = records.iter().find(|record| record.name == name)?.clone();

    if optional_bytes(&record, KEYS, KEYS_LIMIT).ok()? != Some(entry.opened.as_slice()) {
        return None;
    }

    record.set(KEYS, Value::Bytes(entry.next.clone()));

    Some(record)
}

async fn replace_once<D: CloudDb>(
    shared: &Shared<D>,
    account: &AccountRecord,
    spaces: &[Rewrapped],
) -> Result<(), Error> {
    let records = account_records(shared).await?;
    let devices = records
        .iter()
        .filter(|record| is_active_device(record))
        .take(ROTATED_AT_ONCE)
        .map(|record| revoked(record.clone()));
    let spaces = spaces
        .iter()
        .filter_map(|entry| rewrapped_record(&records, entry));
    let modify = Modify {
        zone: ACCOUNT_ZONE.into(),
        save: devices
            .chain(spaces)
            .chain([account_fields(account)])
            .collect(),
        atomic: true,
        ..Modify::default()
    };

    shared
        .modify(modify)
        .await
        .map_err(|failure| match failure.only_lost_races() {
            true => Error::Stale,
            false => shared.lost(failure),
        })
}

async fn holds_bundle<D: CloudDb>(shared: &Shared<D>, account: &AccountRecord) -> bool {
    matches!(account_record(shared).await, Ok(Some(stored)) if stored.bundle == account.bundle)
}

pub async fn replace_account<D: CloudDb>(
    shared: &Shared<D>,
    account: &AccountRecord,
    spaces: &[Rewrapped],
) -> Result<(), Error> {
    if account.tag.is_none() {
        return Err(Error::Stale);
    }

    let (together, later) = spaces.split_at(spaces.len().min(ROTATED_AT_ONCE));
    let mut outcome = Err(Error::Stale);

    for _ in 0..REPLACE_TRIES {
        outcome = replace_once(shared, account, together).await;

        if !matches!(outcome, Err(Error::Stale)) {
            break;
        }
    }

    if outcome.is_err() && !holds_bundle(shared, account).await {
        return outcome;
    }

    for entry in later {
        swap_space_keys(shared, entry.space, &entry.opened, &entry.next).await?;
    }

    Ok(())
}

fn is_certified(record: &Record, account: Uuid, identity: &VerifyingKey) -> bool {
    device_entry(record).is_ok_and(|entry| c::device_key(identity, account, &entry.cert).is_ok())
}

pub async fn revoke_uncertified<D: CloudDb>(
    shared: &Shared<D>,
    account: Uuid,
    identity: &VerifyingKey,
) -> Result<(), Error> {
    let left: Vec<Record> = account_records(shared)
        .await?
        .into_iter()
        .filter(|record| is_active_device(record) && !is_certified(record, account, identity))
        .map(revoked)
        .collect();

    for chunk in left.chunks(BATCH_RECORDS) {
        let modify = Modify {
            zone: ACCOUNT_ZONE.into(),
            save: chunk.to_vec(),
            overwrite: true,
            ..Modify::default()
        };

        shared
            .modify(modify)
            .await
            .map_err(|failure| shared.lost(failure))?;
    }

    Ok(())
}

const TOUCH_EVERY: i64 = 12 * 3600;

fn touched_key(access: &crate::account::Access) -> String {
    format!("cloud:{}:{}:touched", access.account, access.cert.device)
}

async fn check_membership<D: CloudDb>(
    shared: &Shared<D>,
    access: &crate::account::Access,
) -> Result<(), Error> {
    let names = [names::device(access.cert.device), ACCOUNT_RECORD.into()];
    let found = shared
        .fetch(ACCOUNT_ZONE, &names, Some(&TOUCH_KEYS))
        .await?;
    let [Some(own), Some(account)] = found.as_slice() else {
        return Err(Error::Auth);
    };

    let bundle: AccountBundle = p::decode(bytes(account, BUNDLE, BUNDLE_LIMIT)?)?;

    match device_entry(own)?.revoked || bundle.identity != access.identity {
        true => Err(Error::Auth),
        false => Ok(()),
    }
}

pub async fn touch<D: CloudDb>(
    shared: &Shared<D>,
    access: &crate::account::Access,
) -> Result<(), Error> {
    check_membership(shared, access).await?;
    let key = touched_key(access);
    let last = shared
        .memo
        .recall(&key)?
        .and_then(|bytes| bytes.try_into().ok())
        .map_or(0, i64::from_le_bytes);

    if now_seconds() - last < TOUCH_EVERY {
        return Ok(());
    }

    match enroll(shared, &access.cert, kladde_protocol::compat::FORMAT).await {
        Ok(()) => shared.memo.keep(&key, &now_seconds().to_le_bytes()),
        Err(Error::Stale) => Ok(()),
        Err(error) => Err(error),
    }
}

pub async fn swap_space_keys<D: CloudDb>(
    shared: &Shared<D>,
    space: Uuid,
    opened: &[u8],
    next: &[u8],
) -> Result<bool, Error> {
    let found = shared
        .fetch_one(ACCOUNT_ZONE, names::space(space), Some(&SPACE_KEYS))
        .await?;
    let Some(mut record) = found else {
        return Ok(false);
    };

    if optional_bytes(&record, KEYS, KEYS_LIMIT)? != Some(opened) {
        return Ok(false);
    }

    record.set(KEYS, Value::Bytes(next.to_vec()));

    match save_one(shared, ACCOUNT_ZONE, record, false).await {
        Ok(()) => Ok(true),
        Err(Error::Stale) => Ok(false),
        Err(error) => Err(error),
    }
}
