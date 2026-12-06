use crate::{
    Error, Note, Store, history,
    merge::{full_state, restored},
    notes::save_note,
    roots::{DRIVE, LISTING},
    uuid_col,
};

use rusqlite::{Connection, params};
use uuid::Uuid;
use yrs::{Any, Doc, Map, MapRef, Out, Transact};

const REGISTRY: &str = "index";
const LEGACY_PAGES: &str = "pages";
const EDITS: &str = "edits";
const SYNCED: &str = "SELECT exists(SELECT 1 FROM private_state WHERE substr(id,1,5)='head:' AND instr(id,':'||?1||':')>0)";
const LEGACY_ASSETS: &str =
    "SELECT exists(SELECT 1 FROM private_state WHERE substr(id,1,43)='asset:'||?1||':')";
const MOVED: &str = "SELECT id FROM notes WHERE space=?1 AND id!=?1 AND kind!=?2 ORDER BY rowid";
const STALE_STATE: &str =
    "DELETE FROM private_state WHERE substr(id,1,length(?2))=?2 AND instr(id,':'||?1||':')>0";
const STALE_KINDS: [&str; 5] = ["head:", "wire:", "relay:", "rescue:", "uploaded:"];
const MOVE_SPACE: [&str; 9] = [
    "UPDATE notes SET parent=?2 WHERE space=?1 AND kind='index' AND parent=?1",
    "UPDATE notes SET space=?2 WHERE space=?1 AND id!=?1",
    "UPDATE listing SET space=?2 WHERE space=?1 AND shard!=?1",
    "UPDATE words SET space=?2 WHERE space=?1 AND id!=?1",
    "UPDATE file_owners SET space=?2 WHERE space=?1",
    "UPDATE local_parts SET space=?2 WHERE space=?1",
    "UPDATE drive_meta SET space=?2 WHERE space=?1",
    "UPDATE pruned_blobs SET space=?2 WHERE space=?1",
    "UPDATE deletions SET space=?2,confirmed=1 WHERE space=?1",
];
const CLEAR_SPACE: [&str; 7] = [
    "DELETE FROM listing WHERE shard=?1",
    "DELETE FROM words WHERE id=?1",
    "DELETE FROM erased_file_docs WHERE file IN (SELECT id FROM erased_files WHERE space=?1)",
    "DELETE FROM erased_files WHERE space=?1",
    "DELETE FROM erased_texts WHERE space=?1",
    "DELETE FROM discards WHERE space=?1",
    "DELETE FROM notes WHERE id=?1",
];

fn is_drive(note: Option<&Note>, space: Uuid) -> bool {
    note.is_some_and(|note| note.kind == DRIVE && note.id == space && note.space == space)
}

fn flag(db: &Connection, query: &str, space: Uuid) -> Result<bool, Error> {
    Ok(db.query_row(query, [space.to_string()], |r| r.get(0))?)
}

fn check_adoptable(db: &Connection, from: Option<&Note>, into: Option<&Note>) -> Result<(), Error> {
    let (Some(source), Some(target)) = (from, into) else {
        return Err(Error::Invalid);
    };

    let valid = is_drive(from, source.id) && is_drive(into, target.id) && source.id != target.id;

    if !valid || flag(db, SYNCED, source.id)? || flag(db, LEGACY_ASSETS, source.id)? {
        return Err(Error::Invalid);
    }

    Ok(())
}

fn home_in(home: &str, from: Uuid, into: Uuid) -> String {
    match home.rsplit_once('/') {
        Some((owner, bucket)) if owner == from.to_string() => format!("{into}/{bucket}"),
        _ => home.to_string(),
    }
}

fn entries(doc: &Doc, map: &str) -> Vec<(String, Out)> {
    let map = doc.get_or_insert_map(map);
    let txn = doc.transact();

    map.iter(&txn)
        .map(|(key, value)| (key.to_string(), value))
        .collect()
}

fn copy_into(target: &Doc, map: &MapRef, copied: Vec<(String, Any)>) {
    let mut txn = target.transact_mut();

    for (key, value) in copied {
        map.insert(&mut txn, key, value);
    }
}

fn plain(entries: Vec<(String, Out)>, from: Uuid, into: Uuid) -> Vec<(String, Any)> {
    entries
        .into_iter()
        .filter_map(|(key, value)| match value {
            Out::Any(Any::String(home)) => Some((key, Any::from(home_in(&home, from, into)))),
            Out::Any(any) => Some((key, any)),
            _ => None,
        })
        .collect()
}

fn merged_manifest(from: &Note, into: &Note) -> Result<Vec<u8>, Error> {
    let source = restored(&from.data)?;
    let target = restored(&into.data)?;

    for name in [REGISTRY, LEGACY_PAGES, EDITS] {
        let copied = plain(entries(&source, name), from.id, into.id);

        copy_into(&target, &target.get_or_insert_map(name), copied);
    }

    Ok(full_state(&target))
}

fn moved_ids(db: &Connection, space: Uuid) -> Result<Vec<Uuid>, Error> {
    Ok(db
        .prepare(MOVED)?
        .query_map(params![space.to_string(), LISTING], |r| uuid_col(r, 0))?
        .collect::<Result<_, _>>()?)
}

fn move_space(db: &Connection, from: Uuid, into: Uuid) -> Result<(), Error> {
    let (from, into) = (from.to_string(), into.to_string());

    for statement in MOVE_SPACE {
        db.execute(statement, params![from, into])?;
    }

    for kind in STALE_KINDS {
        db.execute(STALE_STATE, params![from, kind])?;
    }

    for statement in CLEAR_SPACE {
        db.execute(statement, [&from])?;
    }

    Ok(())
}

impl Store {
    pub fn adopt_drive(&mut self, from: Uuid, into: Uuid) -> Result<Vec<Uuid>, Error> {
        let tx = self.0.transaction()?;
        let source = Self::read_note(&tx, from)?;
        let target = Self::read_note(&tx, into)?;

        check_adoptable(&tx, source.as_ref(), target.as_ref())?;
        let (source, mut target) = (source.ok_or(Error::Invalid)?, target.ok_or(Error::Invalid)?);
        let moved = moved_ids(&tx, from)?;

        target.data = merged_manifest(&source, &target)?;
        move_space(&tx, from, into)?;
        save_note(&tx, &target, history::now(), false)?;
        tx.commit()?;

        Ok(moved)
    }
}
