use crate::{
    Error, Store, history,
    merge::{full_state, restored},
    notes::save_note,
    part_hashes::Hash,
    parts::{FILES, file_id, listed_parts},
    roots,
};

use rusqlite::params;
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;
use yrs::{Any, Doc, Map, MapRef, Out, ReadTxn, Transact};

pub(crate) const DERIVED: &str = "derived";
const OF: &str = "of";
const ROLE: &str = "role";
const HASHES: &str = "sha256";
const PARTS: &str = "parts";
const HASH_CHARS: usize = 64;
const MARK_DERIVED: &str = "UPDATE local_parts SET derived=1 WHERE id=?1 AND space=?2 AND doc=?3";
const DERIVED_PARTS: &str = "SELECT id FROM local_parts WHERE space=?1 AND derived=1";

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Role {
    Card,
    Text,
}

impl Role {
    fn name(self) -> &'static str {
        match self {
            Role::Card => "card",
            Role::Text => "text",
        }
    }

    fn named(name: &str) -> Option<Self> {
        match name {
            "card" => Some(Role::Card),
            "text" => Some(Role::Text),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DerivedBlob {
    pub id: Uuid,
    pub hash: Hash,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Derived {
    pub of: Uuid,
    pub role: Role,
    pub blob: DerivedBlob,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DerivedBlobs {
    pub card: Option<DerivedBlob>,
    pub text: Option<DerivedBlob>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DrivePlan {
    Read(DerivedBlobs),
    Derive(Vec<Uuid>),
    Remote,
}

fn single_hash(value: Option<&Any>) -> Option<Hash> {
    let Some(Any::Array(items)) = value else {
        return None;
    };

    let [Any::String(hex)] = items.as_ref() else {
        return None;
    };

    let lowercase = hex
        .bytes()
        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));

    if hex.len() != HASH_CHARS || !lowercase {
        return None;
    }

    let mut hash = [0; 32];

    hex::decode_to_slice(hex.as_bytes(), &mut hash).ok()?;

    Some(hash)
}

fn uuid_field(value: Option<&Any>) -> Option<Uuid> {
    match value {
        Some(Any::String(text)) => file_id(text).ok(),
        _ => None,
    }
}

pub(crate) fn entry_of(key: &str, value: &Out) -> Option<Derived> {
    let Out::Any(Any::Map(fields)) = value else {
        return None;
    };

    if fields.contains_key(PARTS) {
        return None;
    }

    let role = match fields.get(ROLE) {
        Some(Any::String(name)) => Role::named(name)?,
        _ => return None,
    };

    Some(Derived {
        of: uuid_field(fields.get(OF))?,
        role,
        blob: DerivedBlob {
            id: file_id(key).ok()?,
            hash: single_hash(fields.get(HASHES))?,
        },
    })
}

fn revisions_and_parts<T: ReadTxn>(files: &MapRef, tx: &T) -> (BTreeSet<Uuid>, BTreeSet<Uuid>) {
    let mut revisions = BTreeSet::new();
    let mut taken = BTreeSet::new();

    for (key, value) in files.iter(tx) {
        let Ok(id) = file_id(key) else {
            continue;
        };

        revisions.insert(id);
        taken.insert(id);
        taken.extend(listed_parts(&value).ok().flatten().unwrap_or_default());
    }

    (revisions, taken)
}

pub(crate) fn derived_in(doc: &Doc) -> Vec<Derived> {
    let files = doc.get_or_insert_map(FILES);
    let derived = doc.get_or_insert_map(DERIVED);
    let tx = doc.transact();
    let (revisions, taken) = revisions_and_parts(&files, &tx);

    derived
        .iter(&tx)
        .filter_map(|(key, value)| entry_of(key, &value))
        .filter(|entry| revisions.contains(&entry.of) && !taken.contains(&entry.blob.id))
        .collect()
}

pub(crate) fn listed_derived(data: &[u8]) -> Result<Vec<Derived>, Error> {
    Ok(derived_in(&restored(data)?))
}

fn blobs_for(found: &[Derived], revision: Uuid) -> DerivedBlobs {
    let mut chosen: BTreeMap<Role, DerivedBlob> = BTreeMap::new();

    for entry in found.iter().filter(|entry| entry.of == revision) {
        let kept = chosen.entry(entry.role).or_insert(entry.blob);

        if entry.blob.id < kept.id {
            *kept = entry.blob;
        }
    }

    DerivedBlobs {
        card: chosen.get(&Role::Card).copied(),
        text: chosen.get(&Role::Text).copied(),
    }
}

pub(crate) fn derived_for(data: &[u8], revision: Uuid) -> Result<DerivedBlobs, Error> {
    Ok(blobs_for(&listed_derived(data)?, revision))
}

fn entry_value(entry: &Derived) -> Any {
    Any::from(std::collections::HashMap::from([
        (OF.to_string(), Any::from(entry.of.to_string())),
        (ROLE.to_string(), Any::from(entry.role.name())),
        (
            HASHES.to_string(),
            Any::from(vec![Any::from(hex::encode(entry.blob.hash))]),
        ),
    ]))
}

fn fresh_entries(doc: &Doc, found: &[Derived]) -> Result<Vec<Derived>, Error> {
    let present: BTreeSet<(Uuid, Role)> = derived_in(doc)
        .iter()
        .map(|entry| (entry.of, entry.role))
        .collect();
    let mut wanted = BTreeSet::new();
    let fresh: Vec<Derived> = found
        .iter()
        .filter(|entry| !present.contains(&(entry.of, entry.role)))
        .copied()
        .collect();

    if !fresh
        .iter()
        .all(|entry| wanted.insert((entry.of, entry.role)))
    {
        return Err(Error::Invalid);
    }

    Ok(fresh)
}

fn remove_entry(doc: &Doc, blob: Uuid) {
    let derived = doc.get_or_insert_map(DERIVED);
    let mut txn = doc.transact_mut();

    derived.remove(&mut txn, &blob.to_string());
}

fn holds_card(doc: &Doc, old: Uuid, revision: Uuid) -> bool {
    derived_in(doc)
        .iter()
        .any(|entry| entry.blob.id == old && entry.role == Role::Card && entry.of == revision)
}

fn insert_entries(doc: &Doc, fresh: &[Derived]) -> Result<(), Error> {
    let derived = doc.get_or_insert_map(DERIVED);

    {
        let mut txn = doc.transact_mut();

        for entry in fresh {
            derived.insert(&mut txn, entry.blob.id.to_string(), entry_value(entry));
        }
    }

    let kept: BTreeSet<Uuid> = derived_in(doc).iter().map(|entry| entry.blob.id).collect();

    if fresh.iter().any(|entry| !kept.contains(&entry.blob.id)) {
        return Err(Error::Invalid);
    }

    Ok(())
}

impl Store {
    pub fn record_derived(
        &mut self,
        space: Uuid,
        doc: Uuid,
        found: &[Derived],
    ) -> Result<bool, Error> {
        let tx = self.0.transaction()?;
        let mut note = Self::read_note(&tx, doc)?
            .filter(|note| note.space == space && note.kind == roots::FILE)
            .ok_or(Error::Invalid)?;
        let state = restored(&note.data)?;
        let fresh = fresh_entries(&state, found)?;

        if fresh.is_empty() {
            return Ok(false);
        }

        insert_entries(&state, &fresh)?;
        note.data = full_state(&state);
        save_note(&tx, &note, history::now(), false)?;

        for entry in &fresh {
            tx.execute(
                MARK_DERIVED,
                params![
                    entry.blob.id.to_string(),
                    space.to_string(),
                    doc.to_string()
                ],
            )?;
        }

        tx.commit()?;

        Ok(true)
    }

    pub fn replace_card(
        &mut self,
        space: Uuid,
        doc: Uuid,
        old: Uuid,
        card: &Derived,
    ) -> Result<bool, Error> {
        if card.role != Role::Card || card.blob.id == old {
            return Err(Error::Invalid);
        }

        let tx = self.0.transaction()?;
        let mut note = Self::read_note(&tx, doc)?
            .filter(|note| note.space == space && note.kind == roots::FILE)
            .ok_or(Error::Invalid)?;
        let state = restored(&note.data)?;

        if !holds_card(&state, old, card.of) {
            return Ok(false);
        }

        remove_entry(&state, old);
        insert_entries(&state, std::slice::from_ref(card))?;
        note.data = full_state(&state);
        save_note(&tx, &note, history::now(), false)?;
        tx.execute(
            MARK_DERIVED,
            params![card.blob.id.to_string(), space.to_string(), doc.to_string()],
        )?;
        tx.commit()?;

        Ok(true)
    }

    pub fn derived_of(
        &self,
        space: Uuid,
        doc: Uuid,
        revision: Uuid,
    ) -> Result<DerivedBlobs, Error> {
        let note = self
            .get(doc)?
            .filter(|note| note.space == space && note.kind == roots::FILE)
            .ok_or(Error::Invalid)?;

        derived_for(&note.data, revision)
    }

    pub fn drive_plan(
        &self,
        space: Uuid,
        doc: Uuid,
        revision: Uuid,
        is_local: impl Fn(Uuid) -> bool,
    ) -> Result<DrivePlan, Error> {
        let derived = self.derived_of(space, doc, revision)?;

        if derived.card.is_some() {
            return Ok(DrivePlan::Read(derived));
        }

        let parts = self.file_parts(space, doc, revision)?.unwrap_or_default();

        if parts.is_empty() || !parts.iter().all(|part| is_local(*part)) {
            return Ok(DrivePlan::Remote);
        }

        Ok(DrivePlan::Derive(parts))
    }

    pub fn derived_parts(&self, space: Uuid) -> Result<BTreeSet<Uuid>, Error> {
        Ok(self
            .0
            .prepare(DERIVED_PARTS)?
            .query_map([space.to_string()], |r| crate::uuid_col(r, 0))?
            .collect::<Result<_, _>>()?)
    }
}
