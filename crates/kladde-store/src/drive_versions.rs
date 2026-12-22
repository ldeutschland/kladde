use crate::{
    drive_derived::{DERIVED, derived_in, entry_of},
    drive_files::{Fields, Revision, heads_of, number},
    merge::restored,
    parts::{FILES, file_id, listed_parts},
};

use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;
use yrs::{Any, Doc, Map, MapRef, Out, ReadTxn, Transact};

pub const MAX_KEPT_REVISIONS: usize = 31;
pub const MAX_KEPT_PARTS: usize = 16_384;
pub const RETENTION_DAYS: [i64; 5] = [0, 7, 30, 90, 365];
pub const RETENTION_MAX: [i64; 3] = [5, 10, 20];
pub const DEFAULT_RETENTION: Retention = Retention { days: 30, max: 20 };
pub const KEPT: Limits = Limits {
    revisions: MAX_KEPT_REVISIONS,
    parts: MAX_KEPT_PARTS,
};

const DAY_MS: i64 = 24 * 60 * 60 * 1000;
const SETTINGS: &str = "settings";
const RETENTION: &str = "retention";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Retention {
    pub days: i64,
    pub max: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    pub revisions: usize,
    pub parts: usize,
}

type Lineages<'a> = BTreeMap<Uuid, &'a Revision>;

fn checked_retention(fields: &Fields) -> Option<Retention> {
    let days = number(fields, "days")?;
    let max = number(fields, "max")?;

    (RETENTION_DAYS.contains(&days) && RETENTION_MAX.contains(&max))
        .then_some(Retention { days, max })
}

pub fn retention_of(root_data: &[u8]) -> Option<Retention> {
    let doc = restored(root_data).ok()?;
    let settings = doc.get_or_insert_map(SETTINGS);
    let tx = doc.transact();

    match settings.get(&tx, RETENTION) {
        None => Some(DEFAULT_RETENTION),
        Some(Out::Any(Any::Map(fields))) => checked_retention(&fields),
        Some(_) => None,
    }
}

fn newest_first(revisions: &[Revision]) -> Vec<&Revision> {
    let mut sorted: Vec<&Revision> = revisions.iter().collect();

    sorted.sort_by_key(|revision| std::cmp::Reverse((revision.at, revision.id)));

    sorted
}

fn lineage(by_id: &Lineages, start: Uuid) -> Vec<Uuid> {
    let mut found = Vec::new();
    let mut next = by_id.contains_key(&start).then_some(start);

    while let Some(id) = next {
        if found.contains(&id) {
            break;
        }

        found.push(id);
        next = by_id
            .get(&id)
            .and_then(|revision| revision.base)
            .filter(|base| by_id.contains_key(base));
    }

    found
}

fn replaced_at(revisions: &[Revision], replaced: &Revision) -> i64 {
    revisions
        .iter()
        .filter(|later| replaced.dropped || later.base == Some(replaced.id))
        .map(|later| later.at)
        .fold(replaced.at, i64::max)
}

fn expired(revisions: &[Revision], heads: &[Uuid], retention: Retention, now_ms: i64) -> Vec<Uuid> {
    let cutoff = now_ms.saturating_sub(retention.days.saturating_mul(DAY_MS));

    newest_first(revisions)
        .into_iter()
        .filter(|revision| !heads.contains(&revision.id))
        .enumerate()
        .filter(|(rank, revision)| {
            retention.days == 0
                || replaced_at(revisions, revision) < cutoff
                || *rank as i64 >= retention.max
        })
        .map(|(_, revision)| revision.id)
        .collect()
}

fn over(revisions: &[Revision], removed: &BTreeSet<Uuid>, limits: Limits) -> bool {
    let kept = revisions.iter().filter(|r| !removed.contains(&r.id));
    let (count, parts) = kept.fold((0, 0), |(count, parts), revision| {
        (count + 1, parts + revision.parts.len())
    });

    count > limits.revisions || parts > limits.parts
}

struct Pruning<'a> {
    revisions: &'a [Revision],
    by_id: Lineages<'a>,
    guarded: BTreeSet<Uuid>,
    removed: BTreeSet<Uuid>,
}

impl Pruning<'_> {
    fn remove(&mut self, id: Uuid) {
        let steps = lineage(&self.by_id, id);

        if steps.iter().all(|step| !self.guarded.contains(step)) {
            self.removed.extend(steps);
        }
    }

    fn enforce(&mut self, limits: Limits) {
        let mut oldest = newest_first(self.revisions);

        oldest.reverse();

        for revision in oldest {
            if !over(self.revisions, &self.removed, limits) {
                return;
            }

            self.remove(revision.id);
        }
    }
}

pub fn prunable(
    revisions: &[Revision],
    retention: Retention,
    protected: &BTreeSet<Uuid>,
    now_ms: i64,
    limits: Limits,
) -> BTreeSet<Uuid> {
    let heads = heads_of(revisions);

    if heads.is_empty() {
        return BTreeSet::new();
    }

    let mut pruning = Pruning {
        revisions,
        by_id: revisions.iter().map(|r| (r.id, r)).collect(),
        guarded: heads.iter().chain(protected).copied().collect(),
        removed: BTreeSet::new(),
    };

    for id in expired(revisions, &heads, retention, now_ms) {
        pruning.remove(id);
    }

    pruning.enforce(limits);

    pruning.removed
}

pub fn deletable(
    revisions: &[Revision],
    protected: &BTreeSet<Uuid>,
    revision: Uuid,
) -> Option<BTreeSet<Uuid>> {
    let heads = heads_of(revisions);
    let by_id: Lineages = revisions.iter().map(|r| (r.id, r)).collect();
    let steps = lineage(&by_id, revision);
    let guarded = |id: &Uuid| heads.contains(id) || protected.contains(id);

    if heads.is_empty() || steps.is_empty() || steps.iter().any(guarded) {
        return None;
    }

    Some(steps.into_iter().collect())
}

fn parts_named<T: ReadTxn>(files: &MapRef, tx: &T) -> BTreeSet<Uuid> {
    let mut named = BTreeSet::new();

    for (key, value) in files.iter(tx) {
        named.extend(file_id(key).ok());
        named.extend(listed_parts(&value).ok().flatten().unwrap_or_default());
    }

    named
}

pub(crate) fn named_in(doc: &Doc) -> BTreeSet<Uuid> {
    let files = doc.get_or_insert_map(FILES);
    let mut named = parts_named(&files, &doc.transact());

    named.extend(derived_in(doc).iter().map(|entry| entry.blob.id));

    named
}

fn derived_keys<T: ReadTxn>(
    derived: &MapRef,
    tx: &T,
    drop: impl Fn(Uuid) -> bool,
) -> Vec<(String, Uuid)> {
    derived
        .iter(tx)
        .filter_map(|(key, value)| {
            let entry = entry_of(key, &value)?;

            drop(entry.of).then(|| (key.to_string(), entry.blob.id))
        })
        .collect()
}

fn remove_derived(doc: &Doc, drop: impl Fn(Uuid) -> bool) -> BTreeSet<Uuid> {
    let derived = doc.get_or_insert_map(DERIVED);
    let mut txn = doc.transact_mut();
    let found = derived_keys(&derived, &txn, drop);

    for (key, _) in &found {
        derived.remove(&mut txn, key);
    }

    found.into_iter().map(|(_, blob)| blob).collect()
}

fn remove_revisions(doc: &Doc, removed: &BTreeSet<Uuid>) -> BTreeSet<Uuid> {
    let files = doc.get_or_insert_map(FILES);
    let mut txn = doc.transact_mut();
    let mut dropped = BTreeSet::new();

    for id in removed {
        if let Some(value) = files.remove(&mut txn, &id.to_string()) {
            dropped.extend(listed_parts(&value).ok().flatten().unwrap_or_default());
        }
    }

    dropped
}

fn unnamed(doc: &Doc, mut dropped: BTreeSet<Uuid>) -> BTreeSet<Uuid> {
    let named = named_in(doc);

    dropped.retain(|blob| !named.contains(blob));

    dropped
}

pub fn prune_doc(doc: &Doc, removed: &BTreeSet<Uuid>) -> BTreeSet<Uuid> {
    let mut dropped = remove_revisions(doc, removed);

    dropped.extend(remove_derived(doc, |of| removed.contains(&of)));

    unnamed(doc, dropped)
}

fn revision_keys(doc: &Doc) -> BTreeSet<Uuid> {
    let files = doc.get_or_insert_map(FILES);
    let tx = doc.transact();

    files
        .keys(&tx)
        .filter_map(|key| file_id(key).ok())
        .collect()
}

pub fn drop_orphans(doc: &Doc) -> BTreeSet<Uuid> {
    let present = revision_keys(doc);
    let dropped = remove_derived(doc, |of| !present.contains(&of));

    unnamed(doc, dropped)
}

fn hashes_of(value: &Out) -> Option<Vec<String>> {
    let Out::Any(Any::Map(fields)) = value else {
        return None;
    };

    let Some(Any::Array(items)) = fields.get("sha256") else {
        return None;
    };

    items
        .iter()
        .map(|item| match item {
            Any::String(hex) => Some(hex.to_string()),
            _ => None,
        })
        .collect()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListedParts {
    pub parts: Vec<Uuid>,
    pub sha256: Vec<String>,
}

pub(crate) fn listed_hashes(data: &[u8], revision: Uuid) -> Option<ListedParts> {
    let doc = restored(data).ok()?;
    let files = doc.get_or_insert_map(FILES);
    let tx = doc.transact();
    let value = files.get(&tx, &revision.to_string())?;
    let parts = listed_parts(&value).ok().flatten()?;
    let sha256 = hashes_of(&value)?;

    (parts.len() == sha256.len()).then_some(ListedParts { parts, sha256 })
}
