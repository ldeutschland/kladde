use crate::{
    Error, Store,
    drive_files::{Revision, file_state},
    roots::FILE,
    transfer_jobs::{PINNED, PREFETCH, Wanted},
    uuid_col,
};

use rusqlite::{OptionalExtension, Transaction, named_params, params};
use std::collections::BTreeSet;
use uuid::Uuid;

pub const MAX_PINNED_AT_ONCE: usize = 10_000;
const MAX_DEPTH: i64 = 64;

const PINNABLE: &str = "SELECT exists(SELECT 1 FROM notes n JOIN notes r ON r.id=n.space AND r.kind='drive' WHERE n.id=?1 AND n.space=?2 AND n.kind IN ('folder','file'))";
const PIN: &str =
    "INSERT INTO drive_pins(doc,at) VALUES(?1,unixepoch()) ON CONFLICT(doc) DO NOTHING";
const UNPIN: &str = "DELETE FROM drive_pins WHERE doc=?1";
const DIRECT_PINS: &str = "SELECT p.doc FROM drive_pins p JOIN notes n ON n.id=p.doc WHERE n.space=?1 ORDER BY p.at,p.doc";
const PINNED_FILES: &str = "WITH RECURSIVE pinned(id,depth) AS (
    SELECT n.id,0 FROM drive_pins p JOIN notes n ON n.id=p.doc
     WHERE n.space=:space AND n.archived=0 AND n.kind IN ('folder','file')
    UNION
    SELECT n.id,s.depth+1 FROM pinned s CROSS JOIN notes n ON n.parent=s.id
     WHERE n.space=:space AND n.archived=0 AND n.kind IN ('folder','file') AND s.depth<:depth
 ) SELECT DISTINCT n.id FROM pinned s JOIN notes n ON n.id=s.id WHERE n.kind='file' ORDER BY n.id";
const IS_PINNED: &str = "WITH RECURSIVE up(id,depth) AS (
    SELECT id,0 FROM notes WHERE id=:doc AND space=:space AND archived=0 AND kind='file'
    UNION
    SELECT n.id,u.depth+1 FROM up u CROSS JOIN notes c ON c.id=u.id CROSS JOIN notes n ON n.id=c.parent
     WHERE n.space=:space AND n.archived=0 AND n.kind IN ('folder','file') AND u.depth<:depth
 ) SELECT exists(SELECT 1 FROM up JOIN drive_pins p ON p.doc=up.id)";
const FILES_BELOW: &str = "WITH RECURSIVE below(id,depth) AS (
    SELECT id,0 FROM notes WHERE id=:doc AND space=:space AND archived=0 AND kind IN ('folder','file')
    UNION
    SELECT n.id,b.depth+1 FROM below b CROSS JOIN notes n ON n.parent=b.id
     WHERE n.space=:space AND n.archived=0 AND n.kind IN ('folder','file') AND b.depth<:depth
 ) SELECT DISTINCT n.id FROM below b JOIN notes n ON n.id=b.id WHERE n.kind='file'";
const DRIVE_SIZE: &str = "SELECT size FROM drive_meta WHERE doc=?1";
const DRIVE_FILES: &str =
    "SELECT id FROM notes WHERE space=?1 AND kind='file' AND archived=0 ORDER BY id";
const HAS_DRIVE_FILE: &str =
    "SELECT exists(SELECT 1 FROM notes WHERE id=?2 AND space=?1 AND kind='file' AND archived=0)";

fn pinnable(tx: &Transaction<'_>, space: Uuid, doc: Uuid) -> Result<bool, Error> {
    Ok(
        tx.query_row(PINNABLE, params![doc.to_string(), space.to_string()], |r| {
            r.get(0)
        })?,
    )
}

impl Store {
    pub fn pin(&mut self, space: Uuid, docs: &[Uuid], on: bool) -> Result<(), Error> {
        if docs.len() > MAX_PINNED_AT_ONCE {
            return Err(Error::Invalid);
        }

        let tx = self.0.transaction()?;

        for doc in docs {
            if !pinnable(&tx, space, *doc)? {
                return Err(Error::Invalid);
            }

            tx.execute(if on { PIN } else { UNPIN }, [doc.to_string()])?;
        }

        tx.commit()?;

        Ok(())
    }

    pub fn direct_pins(&self, space: Uuid) -> Result<Vec<Uuid>, Error> {
        Ok(self
            .0
            .prepare(DIRECT_PINS)?
            .query_map([space.to_string()], |r| uuid_col(r, 0))?
            .collect::<Result<_, _>>()?)
    }

    pub fn pinned_files(&self, space: Uuid) -> Result<Vec<Uuid>, Error> {
        let found = named_params! {":space": space.to_string(), ":depth": MAX_DEPTH};

        Ok(self
            .0
            .prepare(PINNED_FILES)?
            .query_map(found, |r| uuid_col(r, 0))?
            .collect::<Result<_, _>>()?)
    }

    pub fn is_pinned(&self, space: Uuid, doc: Uuid) -> Result<bool, Error> {
        let found = named_params! {
            ":doc": doc.to_string(),
            ":space": space.to_string(),
            ":depth": MAX_DEPTH,
        };

        Ok(self.0.query_row(IS_PINNED, found, |r| r.get(0))?)
    }

    pub fn drive_file_ids(&self, space: Uuid) -> Result<Vec<Uuid>, Error> {
        Ok(self
            .0
            .prepare(DRIVE_FILES)?
            .query_map([space.to_string()], |r| uuid_col(r, 0))?
            .collect::<Result<_, _>>()?)
    }

    pub fn has_drive_file(&self, space: Uuid, doc: Uuid) -> Result<bool, Error> {
        Ok(self.0.query_row(
            HAS_DRIVE_FILE,
            params![space.to_string(), doc.to_string()],
            |r| r.get(0),
        )?)
    }

    pub fn current_revision(&self, space: Uuid, doc: Uuid) -> Result<Option<Revision>, Error> {
        let Some(note) = self
            .get(doc)?
            .filter(|note| note.space == space && note.kind == FILE)
        else {
            return Ok(None);
        };

        let mut state = file_state(&note.data)?;
        let current = state.current;

        state
            .revisions
            .retain(|revision| Some(revision.id) == current);

        Ok(state.revisions.pop())
    }

    pub fn drive_size(&self, doc: Uuid) -> Result<Option<u64>, Error> {
        Ok(self
            .0
            .query_row(DRIVE_SIZE, [doc.to_string()], |r| r.get::<_, i64>(0))
            .optional()?
            .map(|size| u64::try_from(size).unwrap_or(0)))
    }

    pub fn files_below(&self, space: Uuid, docs: &[Uuid]) -> Result<Vec<Uuid>, Error> {
        if docs.len() > MAX_PINNED_AT_ONCE {
            return Err(Error::Invalid);
        }

        let mut found = BTreeSet::new();
        let mut query = self.0.prepare(FILES_BELOW)?;

        for doc in docs {
            let anchor = named_params! {
                ":doc": doc.to_string(),
                ":space": space.to_string(),
                ":depth": MAX_DEPTH,
            };

            let below: Vec<Uuid> = query
                .query_map(anchor, |r| uuid_col(r, 0))?
                .collect::<Result<_, _>>()?;

            found.extend(below);
        }

        Ok(found.into_iter().collect())
    }

    pub fn offline_plan(&self, space: Uuid, everything: bool) -> Result<Vec<Wanted>, Error> {
        let pinned: BTreeSet<Uuid> = self.pinned_files(space)?.into_iter().collect();
        let stored: BTreeSet<Uuid> = self.parts_in(space)?.into_keys().collect();
        let files = if everything {
            self.drive_file_ids(space)?
        } else {
            pinned.iter().copied().collect()
        };

        Ok(files
            .into_iter()
            .filter_map(|doc| {
                let revision = self.current_revision(space, doc).ok().flatten()?;
                let missing = revision.parts.iter().any(|part| !stored.contains(part));

                missing.then_some(Wanted {
                    doc,
                    revision: revision.id,
                    priority: if pinned.contains(&doc) {
                        PINNED
                    } else {
                        PREFETCH
                    },
                    size: revision.size,
                })
            })
            .collect())
    }
}
