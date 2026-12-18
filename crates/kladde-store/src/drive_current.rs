use crate::{Error, Store, drive_files::file_state, roots::FILE, uuid_col};
use rusqlite::{Connection, params};
use std::collections::BTreeSet;
use uuid::Uuid;

const STALE: &str = "SELECT n.id FROM notes n WHERE n.space=?1 AND n.kind='file' AND n.archived=0 AND NOT EXISTS(SELECT 1 FROM drive_current c WHERE c.doc=n.id)";
const INCOMPLETE: &str = "SELECT c.doc,c.revision,c.size,c.parts FROM drive_current c CROSS JOIN notes n ON n.id=c.doc WHERE c.complete=0 AND n.space=?1 AND n.archived=0";
const REMEMBER: &str = "INSERT INTO drive_current(doc,revision,size,parts,complete) VALUES(?1,?2,?3,?4,0) ON CONFLICT(doc) DO UPDATE SET revision=excluded.revision,size=excluded.size,parts=excluded.parts,complete=0";
const COMPLETE: &str = "UPDATE drive_current SET complete=1 WHERE doc=?1 AND revision=?2";
const SEPARATOR: &str = " ";

pub(crate) struct Current {
    pub(crate) revision: Uuid,
    pub(crate) size: u64,
    pub(crate) parts: Vec<Uuid>,
}

type Scope<'a> = Option<&'a BTreeSet<Uuid>>;

fn in_scope(scope: Scope<'_>, doc: &Uuid) -> bool {
    scope.is_none_or(|docs| docs.contains(doc))
}

fn parts_of(listed: &str) -> Option<Vec<Uuid>> {
    listed
        .split(SEPARATOR)
        .map(|part| part.parse().ok())
        .collect()
}

fn listed(parts: &[Uuid]) -> String {
    parts
        .iter()
        .map(Uuid::to_string)
        .collect::<Vec<_>>()
        .join(SEPARATOR)
}

impl Store {
    pub(crate) fn unfinished(
        &self,
        space: Uuid,
        scope: Scope<'_>,
    ) -> Result<Vec<(Uuid, Current)>, Error> {
        let tx = self.0.unchecked_transaction()?;

        for doc in self
            .stale_files(space)?
            .iter()
            .filter(|doc| in_scope(scope, doc))
        {
            let _ = self.remember_current(&tx, space, *doc);
        }

        let candidates: Vec<(Uuid, Current)> = self
            .incomplete_files(space)?
            .into_iter()
            .filter(|(doc, _)| in_scope(scope, doc))
            .collect();
        let missing = self.still_missing(&tx, space, candidates)?;

        tx.commit()?;

        Ok(missing)
    }

    fn still_missing(
        &self,
        tx: &Connection,
        space: Uuid,
        candidates: Vec<(Uuid, Current)>,
    ) -> Result<Vec<(Uuid, Current)>, Error> {
        if candidates.is_empty() {
            return Ok(candidates);
        }

        let stored: BTreeSet<Uuid> = self.parts_in(space)?.into_keys().collect();
        let mut missing = Vec::new();

        for (doc, current) in candidates {
            if current.parts.iter().all(|part| stored.contains(part)) {
                tx.prepare_cached(COMPLETE)?
                    .execute(params![doc.to_string(), current.revision.to_string()])?;
            } else {
                missing.push((doc, current));
            }
        }

        Ok(missing)
    }

    fn stale_files(&self, space: Uuid) -> Result<Vec<Uuid>, Error> {
        Ok(self
            .0
            .prepare(STALE)?
            .query_map([space.to_string()], |r| uuid_col(r, 0))?
            .collect::<Result<_, _>>()?)
    }

    fn incomplete_files(&self, space: Uuid) -> Result<Vec<(Uuid, Current)>, Error> {
        let mut statement = self.0.prepare(INCOMPLETE)?;
        let rows = statement.query_map([space.to_string()], |r| {
            Ok((
                uuid_col(r, 0)?,
                uuid_col(r, 1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, String>(3)?,
            ))
        })?;
        let mut found = Vec::new();

        for row in rows {
            let (doc, revision, size, parts) = row?;

            if let (Ok(size), Some(parts)) = (u64::try_from(size), parts_of(&parts)) {
                found.push((
                    doc,
                    Current {
                        revision,
                        size,
                        parts,
                    },
                ));
            }
        }

        Ok(found)
    }

    fn remember_current(&self, tx: &Connection, space: Uuid, doc: Uuid) -> Result<(), Error> {
        let Some(note) = self
            .get(doc)?
            .filter(|note| note.space == space && note.kind == FILE)
        else {
            return Ok(());
        };

        let state = file_state(&note.data)?;
        let current = state.current;
        let Some(revision) = state
            .revisions
            .into_iter()
            .find(|found| Some(found.id) == current)
        else {
            return Ok(());
        };

        let size = i64::try_from(revision.size).map_err(|_| Error::Invalid)?;
        let row = params![
            doc.to_string(),
            revision.id.to_string(),
            size,
            listed(&revision.parts)
        ];

        tx.prepare_cached(REMEMBER)?.execute(row)?;

        Ok(())
    }
}
