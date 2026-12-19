use std::{collections::BTreeMap, future::Future, path::PathBuf};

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

#[derive(Clone, Debug, Default)]
pub struct Modify {
    pub zone: String,
    pub save: Vec<Record>,
    pub delete: Vec<String>,
    pub atomic: bool,
    pub overwrite: bool,
}

pub trait CloudDb: Send + Sync + 'static {
    fn fetch(
        &self,
        zone: &str,
        names: &[String],
        keys: Option<&[&'static str]>,
    ) -> impl Future<Output = Result<Vec<Option<Record>>, Failure>> + Send;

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
}
