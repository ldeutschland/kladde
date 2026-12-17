use crate::{
    Error, Note, Store,
    drive_files::revisions_of,
    drive_versions::{
        Limits, ListedParts, Retention, deletable, drop_orphans, listed_hashes, named_in, prunable,
        prune_doc, retention_of,
    },
    listing,
    merge::{full_state, restored},
    notes::save_note,
    roots, uuid_col,
};

use rusqlite::{Connection, params};
use std::collections::{BTreeMap, BTreeSet, HashMap, btree_map::Entry};
use uuid::Uuid;

pub const PRUNE_GRACE_SECONDS: i64 = 24 * 60 * 60;
pub const SWEEP_AGE_SECONDS: i64 = 24 * 60 * 60;

const REMEMBER: &str = "INSERT INTO pruned_blobs VALUES(?1,?2,?3,?4) ON CONFLICT(id) DO NOTHING";
const REMEMBER_AGAIN: &str = "INSERT INTO pruned_blobs VALUES(?1,?2,?3,?4) ON CONFLICT(id) DO UPDATE SET due=max(pruned_blobs.due,excluded.due) WHERE pruned_blobs.doc=excluded.doc";
const DUE: &str = "SELECT id,doc FROM pruned_blobs WHERE space=?1 AND due<=?2";
const STALE_PARTS: &str = "SELECT id FROM local_parts WHERE space=?1 AND doc=?2 AND used_at<?3";
const DRIVE_FILES: &str = "SELECT id FROM notes WHERE space=?1 AND kind='file'";
const SAVED_SINCE: &str = "SELECT n.id FROM notes n JOIN save_times s ON s.id=n.id WHERE n.space=?1 AND n.kind='file' AND s.time>=?2";
const OWNED_ELSEWHERE: &str = "SELECT exists(SELECT 1 FROM file_owners WHERE id=?1 AND doc!=?2) OR exists(SELECT 1 FROM local_parts WHERE id=?1 AND doc!=?2)";
const ERASE: [&str; 4] = [
    "INSERT OR IGNORE INTO erased_files VALUES(?1,?2)",
    "DELETE FROM local_parts WHERE id=?1 AND space=?2",
    "DELETE FROM file_owners WHERE id=?1 AND space=?2",
    "DELETE FROM pruned_blobs WHERE id=?1 AND space=?2",
];

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Pruned {
    pub revisions: BTreeSet<Uuid>,
    pub blobs: BTreeSet<Uuid>,
}

fn require_drive(db: &Connection, space: Uuid) -> Result<(), Error> {
    if roots::root_kind(db, space)?.as_deref() != Some(roots::DRIVE) {
        return Err(Error::Invalid);
    }

    Ok(())
}

fn drive_file(db: &Connection, space: Uuid, doc: Uuid) -> Result<Note, Error> {
    Store::read_note(db, doc)?
        .filter(|note| note.space == space && note.kind == roots::FILE)
        .ok_or(Error::Invalid)
}

fn retention_in(db: &Connection, space: Uuid) -> Result<Option<Retention>, Error> {
    let root = Store::read_note(db, space)?.ok_or(Error::Invalid)?;

    Ok(retention_of(&root.data))
}

fn owned_elsewhere(db: &Connection, blob: Uuid, doc: Uuid) -> Result<bool, Error> {
    let ids = params![blob.to_string(), doc.to_string()];

    Ok(db.query_row(OWNED_ELSEWHERE, ids, |r| r.get(0))?)
}

fn remember(
    db: &Connection,
    query: &str,
    note: &Note,
    blobs: &BTreeSet<Uuid>,
    due: i64,
) -> Result<(), Error> {
    for blob in blobs {
        if owned_elsewhere(db, *blob, note.id)? {
            continue;
        }

        db.execute(
            query,
            params![
                blob.to_string(),
                note.space.to_string(),
                note.id.to_string(),
                due
            ],
        )?;
    }

    Ok(())
}

fn apply_removal(
    db: &Connection,
    mut note: Note,
    revisions: BTreeSet<Uuid>,
    now: i64,
    grace: i64,
) -> Result<Pruned, Error> {
    let state = restored(&note.data)?;
    let blobs = prune_doc(&state, &revisions);

    note.data = full_state(&state);
    save_note(db, &note, now, false)?;
    remember(db, REMEMBER_AGAIN, &note, &blobs, now.saturating_add(grace))?;

    Ok(Pruned { revisions, blobs })
}

fn stale_parts(db: &Connection, note: &Note, before: i64) -> Result<Vec<Uuid>, Error> {
    let ids = params![note.space.to_string(), note.id.to_string(), before];

    Ok(db
        .prepare(STALE_PARTS)?
        .query_map(ids, |r| uuid_col(r, 0))?
        .collect::<Result<_, _>>()?)
}

fn named_by(db: &Connection, space: Uuid, doc: Uuid) -> Result<BTreeSet<Uuid>, Error> {
    match Store::read_note(db, doc)? {
        Some(note) if note.space == space && note.kind == roots::FILE => {
            Ok(named_in(&restored(&note.data)?))
        }
        _ => Ok(BTreeSet::new()),
    }
}

fn settle_pruned(
    db: &Connection,
    space: Uuid,
    (blob, doc): (Uuid, Uuid),
    named: &BTreeSet<Uuid>,
) -> Result<bool, Error> {
    if named.contains(&blob) || owned_elsewhere(db, blob, doc)? {
        db.execute("DELETE FROM pruned_blobs WHERE id=?1", [blob.to_string()])?;

        return Ok(false);
    }

    for statement in ERASE {
        db.execute(statement, params![blob.to_string(), space.to_string()])?;
    }

    Ok(true)
}

fn ids(db: &Connection, query: &str, args: impl rusqlite::Params) -> Result<Vec<Uuid>, Error> {
    Ok(db
        .prepare(query)?
        .query_map(args, |r| uuid_col(r, 0))?
        .collect::<Result<_, _>>()?)
}

pub struct PruneRun<'a> {
    pub now: i64,
    pub grace: i64,
    pub limits: Limits,
    pub docs: &'a [Uuid],
}

impl Store {
    pub fn drive_retention(&self, space: Uuid) -> Result<Option<Retention>, Error> {
        require_drive(&self.0, space)?;

        retention_in(&self.0, space)
    }

    pub fn drive_files(&self, space: Uuid) -> Result<Vec<Uuid>, Error> {
        ids(&self.0, DRIVE_FILES, [space.to_string()])
    }

    pub fn drive_files_saved_since(&self, space: Uuid, since: i64) -> Result<Vec<Uuid>, Error> {
        ids(&self.0, SAVED_SINCE, params![space.to_string(), since])
    }

    fn prune_one(
        &mut self,
        space: Uuid,
        doc: Uuid,
        retention: Retention,
        protected: &BTreeSet<Uuid>,
        run: &PruneRun,
    ) -> Result<Pruned, Error> {
        let tx = self.0.transaction()?;
        let note = drive_file(&tx, space, doc)?;
        let revisions = revisions_of(&note.data)?;
        let now_ms = run.now.saturating_mul(1000);
        let removed = prunable(&revisions, retention, protected, now_ms, run.limits);

        if removed.is_empty() {
            return Ok(Pruned::default());
        }

        let pruned = apply_removal(&tx, note, removed, run.now, run.grace)?;

        tx.commit()?;

        Ok(pruned)
    }

    pub fn prune_drive(
        &mut self,
        space: Uuid,
        run: &PruneRun,
    ) -> Result<BTreeMap<Uuid, Pruned>, Error> {
        require_drive(&self.0, space)?;

        let Some(retention) = retention_in(&self.0, space)? else {
            return Ok(BTreeMap::new());
        };

        let listed: HashMap<Uuid, BTreeSet<Uuid>> =
            listing::listed_revisions(&self.0, space, run.docs)?;
        let mut changed = BTreeMap::new();

        for doc in run.docs {
            let protected = listed.get(doc).cloned().unwrap_or_default();
            let pruned = self.prune_one(space, *doc, retention, &protected, run)?;

            if !pruned.revisions.is_empty() {
                changed.insert(*doc, pruned);
            }
        }

        Ok(changed)
    }

    pub fn delete_versions(
        &mut self,
        space: Uuid,
        doc: Uuid,
        revision: Uuid,
        now: i64,
        grace: i64,
    ) -> Result<Pruned, Error> {
        require_drive(&self.0, space)?;
        let listed = listing::listed_revisions(&self.0, space, &[doc])?;
        let protected = listed.get(&doc).cloned().unwrap_or_default();
        let tx = self.0.transaction()?;
        let note = drive_file(&tx, space, doc)?;
        let revisions = revisions_of(&note.data)?;
        let removed = deletable(&revisions, &protected, revision).ok_or(Error::Invalid)?;
        let pruned = apply_removal(&tx, note, removed, now, grace)?;

        tx.commit()?;

        Ok(pruned)
    }

    fn sweep_one(&mut self, space: Uuid, doc: Uuid, now: i64, grace: i64) -> Result<bool, Error> {
        let tx = self.0.transaction()?;
        let mut note = drive_file(&tx, space, doc)?;
        let state = restored(&note.data)?;
        let orphans = drop_orphans(&state);
        let changed = !orphans.is_empty();
        let named = named_in(&state);
        let stale = stale_parts(&tx, &note, now.saturating_sub(SWEEP_AGE_SECONDS))?;
        let unnamed = stale.into_iter().filter(|part| !named.contains(part));
        let due = now.saturating_add(grace);

        if changed {
            note.data = full_state(&state);
            save_note(&tx, &note, now, false)?;
        }

        remember(&tx, REMEMBER_AGAIN, &note, &orphans, due)?;
        remember(&tx, REMEMBER, &note, &unnamed.collect(), due)?;
        tx.commit()?;

        Ok(changed)
    }

    pub fn sweep_drive(&mut self, space: Uuid, run: &PruneRun) -> Result<Vec<Uuid>, Error> {
        require_drive(&self.0, space)?;
        let mut changed = Vec::new();

        for doc in run.docs {
            if self.sweep_one(space, *doc, run.now, run.grace)? {
                changed.push(*doc);
            }
        }

        Ok(changed)
    }

    pub fn erase_due(&mut self, space: Uuid, now: i64) -> Result<Vec<Uuid>, Error> {
        require_drive(&self.0, space)?;
        let tx = self.0.transaction()?;
        let due: Vec<(Uuid, Uuid)> = tx
            .prepare(DUE)?
            .query_map(params![space.to_string(), now], |r| {
                Ok((uuid_col(r, 0)?, uuid_col(r, 1)?))
            })?
            .collect::<Result<_, _>>()?;
        let mut named: BTreeMap<Uuid, BTreeSet<Uuid>> = BTreeMap::new();
        let mut erased = Vec::new();

        for (blob, doc) in due {
            let still_named = match named.entry(doc) {
                Entry::Occupied(found) => found.into_mut(),
                Entry::Vacant(slot) => slot.insert(named_by(&tx, space, doc)?),
            };

            if settle_pruned(&tx, space, (blob, doc), still_named)? {
                erased.push(blob);
            }
        }

        tx.commit()?;

        Ok(erased)
    }

    pub fn names_part(&self, doc: Uuid, part: Uuid) -> Result<bool, Error> {
        let Some(note) = self.get(doc)? else {
            return Ok(false);
        };

        Ok(note.kind == roots::FILE && named_in(&restored(&note.data)?).contains(&part))
    }

    pub fn may_reupload(&self, doc: Uuid, part: Uuid) -> Result<bool, Error> {
        let Some(note) = self.get(doc)? else {
            return Ok(false);
        };

        if note.kind != roots::FILE {
            return Ok(true);
        }

        Ok(named_in(&restored(&note.data)?).contains(&part))
    }

    pub fn revision_hashes(
        &self,
        space: Uuid,
        doc: Uuid,
        revision: Uuid,
    ) -> Result<Option<ListedParts>, Error> {
        let note = drive_file(&self.0, space, doc)?;

        Ok(listed_hashes(&note.data, revision))
    }

    pub fn pruned_blobs(&self, space: Uuid) -> Result<Vec<(Uuid, i64)>, Error> {
        Ok(self
            .0
            .prepare("SELECT id,due FROM pruned_blobs WHERE space=?1 ORDER BY due,id")?
            .query_map([space.to_string()], |r| Ok((uuid_col(r, 0)?, r.get(1)?)))?
            .collect::<Result<_, _>>()?)
    }
}
