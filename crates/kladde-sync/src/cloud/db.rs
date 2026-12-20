use std::{collections::BTreeMap, fmt, future::Future, path::PathBuf, sync::Arc};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    Int(i64),
    Text(String),
    Bytes(Vec<u8>),
    Asset(PathBuf),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Record {
    pub name: String,
    pub kind: String,
    pub fields: BTreeMap<String, Value>,
    pub tag: Option<Vec<u8>>,
}

impl Record {
    pub fn new(name: String, kind: &str) -> Self {
        Self {
            name,
            kind: kind.into(),
            fields: BTreeMap::new(),
            tag: None,
        }
    }

    pub fn with(mut self, key: &str, value: Value) -> Self {
        self.fields.insert(key.into(), value);

        self
    }

    pub fn set(&mut self, key: &str, value: Value) {
        self.fields.insert(key.into(), value);
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    Changed,
    Missing,
    ZoneMissing,
    ZoneDeleted,
    Full,
    Busy(u64),
    Network,
    Account,
    Limit,
    Expired,
    Refused,
    Partial(BTreeMap<String, Failure>),
}

impl Failure {
    pub fn of(&self, name: &str) -> Option<&Failure> {
        match self {
            Failure::Partial(failures) => failures.get(name),
            _ => None,
        }
    }

    pub fn of_single(&self) -> Option<&Failure> {
        match self {
            Failure::Partial(failures) if failures.len() == 1 => failures.values().next(),
            Failure::Partial(_) => None,
            other => Some(other),
        }
    }

    pub fn lacks_zone(&self) -> bool {
        match self {
            Failure::ZoneMissing => true,
            Failure::Partial(failures) => failures.values().any(|f| *f == Failure::ZoneMissing),
            _ => false,
        }
    }

    pub fn only_lost_races(&self) -> bool {
        match self {
            Failure::Partial(failures) => failures
                .values()
                .all(|failure| matches!(failure, Failure::Changed | Failure::Missing)),
            Failure::Changed | Failure::Missing => true,
            _ => false,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Changes {
    pub changed: Vec<Record>,
    pub deleted: Vec<String>,
    pub token: Vec<u8>,
    pub more: bool,
}

#[derive(Clone)]
pub struct Watcher(Arc<dyn Fn(f64) + Send + Sync>);

impl Watcher {
    pub fn new(watch: impl Fn(f64) + Send + Sync + 'static) -> Self {
        Self(Arc::new(watch))
    }

    pub fn moved(&self, share: f64) {
        (self.0)(share);
    }
}

impl fmt::Debug for Watcher {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Watcher")
    }
}

#[derive(Clone, Debug, Default)]
pub struct ZoneChanges {
    pub changed: Vec<String>,
    pub deleted: Vec<String>,
    pub token: Vec<u8>,
}

#[derive(Clone, Debug, Default)]
pub struct Modify {
    pub zone: String,
    pub save: Vec<Record>,
    pub delete: Vec<String>,
    pub atomic: bool,
    pub overwrite: bool,
    pub watcher: Option<Watcher>,
}

pub trait CloudDb: Send + Sync + 'static {
    fn fetch(
        &self,
        zone: &str,
        names: &[String],
        keys: Option<&[&'static str]>,
    ) -> impl Future<Output = Result<Vec<Option<Record>>, Failure>> + Send;

    fn fetch_watched(
        &self,
        zone: &str,
        names: &[String],
        keys: Option<&[&'static str]>,
        _watcher: Watcher,
    ) -> impl Future<Output = Result<Vec<Option<Record>>, Failure>> + Send {
        self.fetch(zone, names, keys)
    }

    fn modify(&self, modify: Modify) -> impl Future<Output = Result<(), Failure>> + Send;

    fn changes(
        &self,
        zone: &str,
        token: Option<&[u8]>,
        keys: &[&'static str],
    ) -> impl Future<Output = Result<Changes, Failure>> + Send;

    fn create_zone(&self, zone: &str) -> impl Future<Output = Result<(), Failure>> + Send;

    fn delete_zone(&self, zone: &str) -> impl Future<Output = Result<(), Failure>> + Send;

    fn zones(&self) -> impl Future<Output = Result<Vec<String>, Failure>> + Send;

    fn zone_changes(
        &self,
        token: Option<&[u8]>,
    ) -> impl Future<Output = Result<ZoneChanges, Failure>> + Send;

    fn pause_requested(&self) -> bool {
        false
    }
}
