use super::db::{Record, Value};
use crate::Error;
use kladde_protocol as p;
use std::path::Path;
use uuid::Uuid;

pub const ACCOUNT_ZONE: &str = "account";

pub const ACCOUNT_RECORD: &str = "account";

const ROTATION_PREFIX: &str = "x.rotation.";

pub const HEAD: &str = "Head";
pub const UPDATE: &str = "Update";
pub const COUNTER: &str = "Counter";
pub const TOMBSTONE: &str = "Tombstone";
pub const CLOSING: &str = "Closing";
pub const BLOB: &str = "Blob";
pub const DEVICE: &str = "Device";
pub const SPACE: &str = "Space";
pub const REMOVAL: &str = "Removal";
pub const ACCOUNT: &str = "Account";

pub const SEQ: &str = "seq";
pub const BASE: &str = "base";
pub const SNAPSHOT: &str = "snapshot";
pub const AUTHOR: &str = "device";
pub const COUNT: &str = "counter";
pub const DIGEST: &str = "digest";
pub const ENVELOPE: &str = "envelope";
pub const ENVELOPE_FILE: &str = "envelopeFile";
pub const PROOF: &str = "proof";
pub const HEADS: &str = "heads";
pub const HEADS_FILE: &str = "headsFile";
pub const SIZE: &str = "size";
pub const FILE: &str = "file";
pub const CERT: &str = "cert";
pub const FORMAT: &str = "format";
pub const SEEN: &str = "seen";
pub const REVOKED: &str = "revoked";
pub const KEYS: &str = "keys";
pub const BUNDLE: &str = "bundle";
pub const SALT: &str = "salt";
pub const COST: &str = "cost";
pub const RETIRED: &str = "retired";

#[derive(Debug, PartialEq, Eq)]
pub enum Name {
    Head(Uuid),
    Update(Uuid, i64),
    Counter(Uuid, Uuid, u64),
    Tombstone(Uuid),
    Closing(Uuid),
    Other,
}

pub fn space_zone(space: Uuid) -> String {
    format!("s.{space}")
}

pub fn parts_zone(space: Uuid) -> String {
    format!("p.{space}")
}

pub fn head(doc: Uuid) -> String {
    format!("h.{doc}")
}

pub fn update(doc: Uuid, seq: i64) -> String {
    format!("u.{doc}.{seq}")
}

pub fn counter(doc: Uuid, device: Uuid, counter: u64) -> String {
    format!("c.{doc}.{device}.{counter}")
}

pub fn tombstone(doc: Uuid) -> String {
    format!("t.{doc}")
}

pub fn closing(signer: Uuid) -> String {
    format!("x.{signer}")
}

pub fn blob(id: Uuid) -> String {
    format!("b.{id}")
}

pub fn device(id: Uuid) -> String {
    format!("d.{id}")
}

pub fn space(id: Uuid) -> String {
    format!("w.{id}")
}

pub fn removal(id: Uuid) -> String {
    format!("r.{id}")
}

pub fn rotation_closing(identity: &[u8; 32]) -> String {
    let hex: String = identity.iter().map(|byte| format!("{byte:02x}")).collect();

    format!("{ROTATION_PREFIX}{hex}")
}

pub fn invalid() -> Error {
    Error::Protocol(p::Invalid)
}

pub fn exact_uuid(text: &str) -> Option<Uuid> {
    let id = Uuid::parse_str(text).ok()?;

    (id.hyphenated().to_string() == text).then_some(id)
}

fn exact_number<T: std::str::FromStr + ToString>(text: &str) -> Option<T> {
    let number = text.parse::<T>().ok()?;

    (number.to_string() == text).then_some(number)
}

impl Name {
    pub fn parse(name: &str) -> Name {
        let parts: Vec<&str> = name.split('.').collect();

        Name::from_parts(&parts).unwrap_or(Name::Other)
    }

    fn from_parts(parts: &[&str]) -> Option<Name> {
        let doc = || exact_uuid(parts.get(1)?);

        match (parts.first()?, parts.len()) {
            (&"h", 2) => Some(Name::Head(doc()?)),
            (&"t", 2) => Some(Name::Tombstone(doc()?)),
            (&"x", 2) => Some(Name::Closing(doc()?)),
            (&"u", 3) => Some(Name::Update(doc()?, positive(exact_number(parts[2])?)?)),
            (&"c", 4) => Some(Name::Counter(
                doc()?,
                exact_uuid(parts[2])?,
                exact_number(parts[3])?,
            )),
            _ => None,
        }
    }
}

fn positive(seq: i64) -> Option<i64> {
    (seq > 0).then_some(seq)
}

pub fn named_id(name: &str, prefix: &str) -> Option<Uuid> {
    exact_uuid(name.strip_prefix(prefix)?)
}

pub fn expect_kind(record: &Record, kind: &str) -> Result<(), Error> {
    match record.kind == kind {
        true => Ok(()),
        false => Err(invalid()),
    }
}

pub fn optional_int(record: &Record, key: &str) -> Result<Option<i64>, Error> {
    match record.fields.get(key) {
        None => Ok(None),
        Some(Value::Int(value)) => Ok(Some(*value)),
        Some(_) => Err(invalid()),
    }
}

pub fn int(record: &Record, key: &str) -> Result<i64, Error> {
    optional_int(record, key)?.ok_or_else(invalid)
}

pub fn seq_and_base(record: &Record) -> Result<(i64, i64), Error> {
    let seq = int(record, SEQ)?;
    let base = optional_int(record, BASE)?.unwrap_or(0);

    match (0..=seq).contains(&base) {
        true => Ok((seq, base)),
        false => Err(invalid()),
    }
}

pub fn optional_bytes<'a>(
    record: &'a Record,
    key: &str,
    limit: usize,
) -> Result<Option<&'a [u8]>, Error> {
    match record.fields.get(key) {
        None => Ok(None),
        Some(Value::Bytes(bytes)) if bytes.len() <= limit => Ok(Some(bytes)),
        Some(_) => Err(invalid()),
    }
}

pub fn bytes<'a>(record: &'a Record, key: &str, limit: usize) -> Result<&'a [u8], Error> {
    optional_bytes(record, key, limit)?.ok_or_else(invalid)
}

pub fn digest(record: &Record) -> Result<[u8; 32], Error> {
    bytes(record, DIGEST, 32)?.try_into().map_err(|_| invalid())
}

pub fn optional_uuid(record: &Record, key: &str) -> Result<Option<Uuid>, Error> {
    match record.fields.get(key) {
        None => Ok(None),
        Some(Value::Text(text)) => exact_uuid(text).map(Some).ok_or_else(invalid),
        Some(_) => Err(invalid()),
    }
}

pub fn uuid(record: &Record, key: &str) -> Result<Uuid, Error> {
    optional_uuid(record, key)?.ok_or_else(invalid)
}

pub fn asset<'a>(record: &'a Record, key: &str) -> Result<Option<&'a Path>, Error> {
    match record.fields.get(key) {
        None => Ok(None),
        Some(Value::Asset(path)) => Ok(Some(path)),
        Some(_) => Err(invalid()),
    }
}

pub fn text_of(id: Uuid) -> Value {
    Value::Text(id.to_string())
}
