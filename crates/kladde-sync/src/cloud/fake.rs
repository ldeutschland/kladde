use super::db::{Changes, CloudDb, Failure, Modify, Record, Value, ZoneChanges};
use std::{
    collections::{BTreeMap, HashMap, VecDeque},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use uuid::Uuid;

const PAGE: usize = 40;

const MAX_RECORDS: usize = 250;

const MAX_BYTES: usize = 2 * 1024 * 1024;

const RECORD_CHARGE: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    Fetch,
    Modify,
    Changes,
}

#[derive(Clone)]
enum Kept {
    Plain(Value),
    Asset(Vec<u8>),
}

#[derive(Clone)]
struct Stored {
    kind: String,
    fields: BTreeMap<String, Kept>,
    tag: u64,
}

#[derive(Default)]
struct Zone {
    records: BTreeMap<String, Stored>,
    changed: BTreeMap<String, u64>,
    purged: bool,
}

struct Fault {
    op: Op,
    passed: usize,
    failure: Failure,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Reply {
    Sent,
    Lost,
}

#[derive(Default)]
struct State {
    zones: HashMap<String, Zone>,
    clock: u64,
    faults: VecDeque<Fault>,
    calls: Vec<Op>,
    quota: Option<usize>,
    replies: VecDeque<Reply>,
}

#[derive(Clone)]
pub struct FakeCloudDb {
    state: Arc<Mutex<State>>,
    folder: PathBuf,
}

impl FakeCloudDb {
    pub fn new(folder: &Path) -> Self {
        Self {
            state: Arc::default(),
            folder: folder.to_path_buf(),
        }
    }

    pub fn set_quota(&self, bytes: usize) {
        self.lock().quota = Some(bytes);
    }

    pub fn fail_next(&self, op: Op, failure: Failure) {
        self.fail_after(0, op, failure);
    }

    pub fn fail_after(&self, passed: usize, op: Op, failure: Failure) {
        self.lock().faults.push_back(Fault {
            op,
            passed,
            failure,
        });
    }

    pub fn lose_reply_after(&self, passed: usize) {
        let mut state = self.lock();

        state.replies = vec![Reply::Sent; passed].into();
        state.replies.push_back(Reply::Lost);
    }

    pub fn clear_faults(&self) {
        let mut state = self.lock();

        state.faults.clear();
        state.replies.clear();
    }

    pub fn purge_zone(&self, zone: &str) {
        let mut state = self.lock();

        if let Some(found) = state.zones.get_mut(zone) {
            *found = Zone {
                purged: true,
                ..Zone::default()
            };
        }
    }

    pub fn names(&self, zone: &str) -> Vec<String> {
        self.lock()
            .zones
            .get(zone)
            .map(|found| found.records.keys().cloned().collect())
            .unwrap_or_default()
    }

    pub fn has_zone(&self, zone: &str) -> bool {
        self.lock().zones.contains_key(zone)
    }

    pub fn calls(&self, op: Op) -> usize {
        self.lock().calls.iter().filter(|call| **call == op).count()
    }

    pub fn remove(&self, zone: &str, name: &str) {
        let mut state = self.lock();
        let clock = state.tick();

        if let Some(found) = state.zones.get_mut(zone) {
            found.records.remove(name);
            found.changed.insert(name.into(), clock);
        }
    }

    pub fn tamper(&self, zone: &str, name: &str, key: &str, value: Value) {
        let mut state = self.lock();
        let clock = state.tick();

        if let Some(found) = state.zones.get_mut(zone)
            && let Some(stored) = found.records.get_mut(name)
        {
            stored.fields.insert(key.into(), Kept::Plain(value));
            stored.tag = clock;
            found.changed.insert(name.into(), clock);
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn materialize(&self, name: &str, stored: &Stored, keys: Option<&[&str]>) -> Record {
        let wanted = |key: &str| keys.is_none_or(|keys| keys.contains(&key));
        let fields = stored
            .fields
            .iter()
            .filter(|(key, _)| wanted(key))
            .map(|(key, kept)| (key.clone(), self.shown(kept)))
            .collect();

        Record {
            name: name.into(),
            kind: stored.kind.clone(),
            fields,
            tag: Some(stored.tag.to_le_bytes().to_vec()),
        }
    }

    fn shown(&self, kept: &Kept) -> Value {
        match kept {
            Kept::Plain(value) => value.clone(),
            Kept::Asset(bytes) => {
                let _ = std::fs::create_dir_all(&self.folder);
                let path = self.folder.join(Uuid::new_v4().to_string());
                let _ = std::fs::write(&path, bytes);

                Value::Asset(path)
            }
        }
    }
}

impl State {
    fn tick(&mut self) -> u64 {
        self.clock += 1;

        self.clock
    }

    fn fault(&mut self, op: Op) -> Option<Failure> {
        self.calls.push(op);
        let position = self.faults.iter().position(|fault| fault.op == op)?;

        if self.faults[position].passed > 0 {
            self.faults[position].passed -= 1;

            return None;
        }

        self.faults.remove(position).map(|fault| fault.failure)
    }

    fn zone(&mut self, name: &str) -> Result<&mut Zone, Failure> {
        let zone = self.zones.get_mut(name).ok_or(Failure::ZoneMissing)?;

        match zone.purged {
            true => Err(Failure::ZoneDeleted),
            false => Ok(zone),
        }
    }
}

fn kept_size(kept: &Kept) -> usize {
    match kept {
        Kept::Asset(bytes) => bytes.len(),
        Kept::Plain(Value::Bytes(bytes)) => bytes.len(),
        Kept::Plain(Value::Text(text)) => text.len(),
        Kept::Plain(_) => 8,
    }
}

fn stored_size(stored: &Stored) -> usize {
    RECORD_CHARGE + stored.fields.values().map(kept_size).sum::<usize>()
}

fn record_size(record: &Record) -> usize {
    let asset = |path: &PathBuf| std::fs::metadata(path).map_or(0, |meta| meta.len() as usize);
    let field = |value: &Value| match value {
        Value::Asset(path) => asset(path),
        Value::Bytes(bytes) => bytes.len(),
        Value::Text(text) => text.len(),
        Value::Int(_) => 8,
    };

    RECORD_CHARGE + record.fields.values().map(field).sum::<usize>()
}

fn used(state: &State) -> usize {
    state
        .zones
        .values()
        .flat_map(|zone| zone.records.values())
        .map(stored_size)
        .sum()
}

fn exceeds_quota(state: &State, zone: &Zone, modify: &Modify) -> bool {
    let Some(quota) = state.quota else {
        return false;
    };

    let freed: usize = modify
        .save
        .iter()
        .map(|record| &record.name)
        .chain(&modify.delete)
        .filter_map(|name| zone.records.get(name))
        .map(stored_size)
        .sum();
    let added: usize = modify.save.iter().map(record_size).sum();

    added > freed && used(state) + added - freed > quota
}

fn kept(value: &Value) -> Result<Kept, Failure> {
    match value {
        Value::Asset(path) => std::fs::read(path)
            .map(Kept::Asset)
            .map_err(|_| Failure::Refused),
        other => Ok(Kept::Plain(other.clone())),
    }
}

fn inline_bytes(record: &Record) -> usize {
    record
        .fields
        .values()
        .map(|value| match value {
            Value::Bytes(bytes) => bytes.len(),
            Value::Text(text) => text.len(),
            _ => 8,
        })
        .sum()
}

fn over_limit(modify: &Modify) -> bool {
    let bytes: usize = modify.save.iter().map(inline_bytes).sum();

    modify.save.len() + modify.delete.len() > MAX_RECORDS || bytes > MAX_BYTES
}

fn save_failure(zone: &Zone, record: &Record, overwrite: bool) -> Option<Failure> {
    if overwrite {
        return None;
    }

    let existing = zone.records.get(&record.name);

    match (&record.tag, existing) {
        (None, Some(_)) => Some(Failure::Changed),
        (Some(tag), Some(stored)) if *tag != stored.tag.to_le_bytes() => Some(Failure::Changed),
        (Some(_), None) => Some(Failure::Missing),
        _ => None,
    }
}

fn failures(zone: &Zone, modify: &Modify) -> BTreeMap<String, Failure> {
    let mut found = BTreeMap::new();

    for record in &modify.save {
        if let Some(failure) = save_failure(zone, record, modify.overwrite) {
            found.insert(record.name.clone(), failure);
        }
    }

    for name in &modify.delete {
        if !zone.records.contains_key(name) {
            found.insert(name.clone(), Failure::Missing);
        }
    }

    found
}

fn stored_from(record: &Record, tag: u64) -> Result<Stored, Failure> {
    let fields = record
        .fields
        .iter()
        .map(|(key, value)| Ok((key.clone(), kept(value)?)))
        .collect::<Result<_, Failure>>()?;

    Ok(Stored {
        kind: record.kind.clone(),
        fields,
        tag,
    })
}

fn apply(
    state: &mut State,
    modify: &Modify,
    skip: &BTreeMap<String, Failure>,
) -> Result<(), Failure> {
    let mut prepared = Vec::new();

    for record in modify.save.iter().filter(|r| !skip.contains_key(&r.name)) {
        let tag = state.tick();

        prepared.push((record.name.clone(), stored_from(record, tag)?, tag));
    }

    let deletes: Vec<String> = modify
        .delete
        .iter()
        .filter(|name| !skip.contains_key(*name))
        .cloned()
        .collect();
    let clock = state.tick();
    let zone = state.zone(&modify.zone)?;

    for (name, mut stored, tag) in prepared {
        if let Some(existing) = zone.records.remove(&name) {
            let mut fields = existing.fields;

            fields.extend(stored.fields);
            stored.fields = fields;
        }

        zone.records.insert(name.clone(), stored);
        zone.changed.insert(name, tag);
    }

    for name in deletes {
        zone.records.remove(&name);
        zone.changed.insert(name, clock);
    }

    Ok(())
}

fn decode_token(token: Option<&[u8]>) -> Result<u64, Failure> {
    let Some(bytes) = token else {
        return Ok(0);
    };

    bytes
        .try_into()
        .map(u64::from_le_bytes)
        .map_err(|_| Failure::Expired)
}

impl CloudDb for FakeCloudDb {
    async fn fetch(
        &self,
        zone: &str,
        names: &[String],
        keys: Option<&[&'static str]>,
    ) -> Result<Vec<Option<Record>>, Failure> {
        let mut state = self.lock();

        if let Some(failure) = state.fault(Op::Fetch) {
            return Err(failure);
        }

        let found = state.zone(zone)?;
        let stored: Vec<Option<(String, Stored)>> = names
            .iter()
            .map(|name| found.records.get(name).map(|s| (name.clone(), s.clone())))
            .collect();

        drop(state);

        Ok(stored
            .into_iter()
            .map(|entry| entry.map(|(name, stored)| self.materialize(&name, &stored, keys)))
            .collect())
    }

    async fn modify(&self, modify: Modify) -> Result<(), Failure> {
        let mut state = self.lock();

        if let Some(failure) = state.fault(Op::Modify) {
            return Err(failure);
        }

        if over_limit(&modify) {
            return Err(Failure::Limit);
        }

        state.zone(&modify.zone)?;
        let zone = &state.zones[&modify.zone];

        if exceeds_quota(&state, zone, &modify) {
            return Err(Failure::Full);
        }

        let found = failures(zone, &modify);

        if found.is_empty() {
            apply(&mut state, &modify, &found)?;

            return match state.replies.pop_front() {
                Some(Reply::Lost) => Err(Failure::Network),
                _ => Ok(()),
            };
        }

        if !modify.atomic {
            apply(&mut state, &modify, &found)?;
        }

        Err(Failure::Partial(found))
    }

    async fn changes(
        &self,
        zone: &str,
        token: Option<&[u8]>,
        keys: &[&'static str],
    ) -> Result<Changes, Failure> {
        let mut state = self.lock();

        if let Some(failure) = state.fault(Op::Changes) {
            return Err(failure);
        }

        let since = decode_token(token)?;
        let clock = state.clock;
        let found = state.zone(zone)?;
        let mut entries: Vec<(u64, String)> = found
            .changed
            .iter()
            .filter(|(_, seq)| **seq > since)
            .map(|(name, seq)| (*seq, name.clone()))
            .collect();

        entries.sort();

        if token.is_none() {
            entries.retain(|(_, name)| found.records.contains_key(name));
        }

        let more = entries.len() > PAGE;
        let page: Vec<(u64, String)> = entries.into_iter().take(PAGE).collect();
        let last = page.last().map_or(clock.max(since), |(seq, _)| *seq);
        let mut changed = Vec::new();
        let mut deleted = Vec::new();

        for (_, name) in page {
            match found.records.get(&name) {
                Some(stored) => changed.push((name, stored.clone())),
                None => deleted.push(name),
            }
        }

        drop(state);

        Ok(Changes {
            changed: changed
                .into_iter()
                .map(|(name, stored)| self.materialize(&name, &stored, Some(keys)))
                .collect(),
            deleted,
            token: last.to_le_bytes().to_vec(),
            more,
        })
    }

    async fn create_zone(&self, zone: &str) -> Result<(), Failure> {
        let mut state = self.lock();
        let existing = state.zones.entry(zone.into()).or_default();

        if existing.purged {
            *existing = Zone::default();
        }

        Ok(())
    }

    async fn delete_zone(&self, zone: &str) -> Result<(), Failure> {
        self.lock().zones.remove(zone);

        Ok(())
    }

    async fn zones(&self) -> Result<Vec<String>, Failure> {
        Ok(self.lock().zones.keys().cloned().collect())
    }

    async fn zone_changes(&self, token: Option<&[u8]>) -> Result<ZoneChanges, Failure> {
        let mut state = self.lock();

        if let Some(failure) = state.fault(Op::Changes) {
            return Err(failure);
        }

        let since = decode_token(token)?;
        let touched = |zone: &Zone| zone.changed.values().any(|seq| *seq > since);
        let mut changes = ZoneChanges {
            token: state.clock.to_le_bytes().to_vec(),
            ..ZoneChanges::default()
        };

        for (name, zone) in &state.zones {
            match (zone.purged, touched(zone)) {
                (true, _) => changes.deleted.push(name.clone()),
                (false, true) => changes.changed.push(name.clone()),
                (false, false) => {}
            }
        }

        Ok(changes)
    }
}

#[derive(Default)]
pub struct MemoryMemo(Mutex<HashMap<String, Vec<u8>>>);

impl super::Memo for MemoryMemo {
    fn recall(&self, key: &str) -> Result<Option<Vec<u8>>, crate::Error> {
        Ok(self
            .0
            .lock()
            .map_err(|_| crate::Error::Storage)?
            .get(key)
            .cloned())
    }

    fn keep(&self, key: &str, value: &[u8]) -> Result<(), crate::Error> {
        self.0
            .lock()
            .map_err(|_| crate::Error::Storage)?
            .insert(key.into(), value.to_vec());

        Ok(())
    }

    fn forget(&self, key: &str) -> Result<(), crate::Error> {
        self.0
            .lock()
            .map_err(|_| crate::Error::Storage)?
            .remove(key);

        Ok(())
    }
}
