use crate::{Error, Store, attachment_files::claim_file, uuid_col};
use rusqlite::{OptionalExtension, params};
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;
use zeroize::Zeroizing;

pub const PART_KEY_BYTES: usize = 32;
const TOUCH_AFTER_SECONDS: i64 = 60;

const KEEP_PART: &str = "INSERT INTO local_parts(id,space,doc,key,used_at) VALUES(?1,?2,?3,?4,unixepoch()) ON CONFLICT(id) DO UPDATE SET key=excluded.key,used_at=excluded.used_at WHERE local_parts.doc=excluded.doc AND local_parts.space=excluded.space";
const PART_KEY: &str = "SELECT doc,key FROM local_parts WHERE id=?1 AND space=?2";
const HAS_PART: &str = "SELECT exists(SELECT 1 FROM local_parts WHERE id=?1 AND space=?2)";
const PARTS_IN_SPACE: &str = "SELECT id,doc FROM local_parts WHERE space=?1";
const UNSENT_PARTS: &str = "SELECT p.id,p.doc FROM local_parts p WHERE p.space=?1 AND NOT exists(SELECT 1 FROM private_state s WHERE s.id=?2||p.id)";
const UNSENT_FILES: &str = "SELECT DISTINCT p.doc FROM local_parts p WHERE p.space=?1 AND NOT exists(SELECT 1 FROM private_state s WHERE s.id=?2||p.id)";
const UNSENT_DERIVED: &str = "SELECT exists(SELECT 1 FROM local_parts p WHERE p.doc=?1 AND p.derived=1 AND NOT exists(SELECT 1 FROM private_state s WHERE s.id=?2||p.id))";
const OUTBOX_UNSENT: &str = "SELECT exists(SELECT 1 FROM local_parts p JOIN outbox o ON o.id=p.doc WHERE p.space=?1 AND p.derived=0 AND NOT exists(SELECT 1 FROM private_state s WHERE s.id=?2||p.id))";
const ALL_PARTS: &str = "SELECT id FROM local_parts";
const FORGET_PART: &str = "DELETE FROM local_parts WHERE id=?1 AND space=?2";
const FORGET_ASSET: &str = "DELETE FROM private_state WHERE id=?1";
const TOUCH_PART: &str = "UPDATE local_parts SET used_at=?2 WHERE id=?1 AND used_at<?2-?3";
const CACHED_PARTS: &str = "SELECT p.id,p.doc,p.used_at FROM local_parts p JOIN notes r ON r.id=p.space AND r.kind='drive' WHERE p.space=?1 AND p.derived=0 ORDER BY p.used_at,p.rowid";
const MAY_KEEP: &str = "SELECT exists(SELECT 1 FROM notes WHERE id=?3 AND space=?2) AND NOT exists(SELECT 1 FROM local_parts WHERE id=?1 AND (doc!=?3 OR space!=?2)) AND NOT exists(SELECT 1 FROM file_owners WHERE id=?1 AND (doc!=?3 OR space!=?2))";

pub struct PartKey {
    pub doc: Uuid,
    pub key: Zeroizing<[u8; PART_KEY_BYTES]>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CachedPart {
    pub id: Uuid,
    pub doc: Uuid,
    pub used_at: i64,
}

fn asset_key(space: Uuid, id: Uuid) -> String {
    format!("asset:{space}:{id}")
}

fn part_key_of(doc: Uuid, raw: &[u8]) -> Result<PartKey, Error> {
    let key: [u8; PART_KEY_BYTES] = raw.try_into().map_err(|_| Error::Invalid)?;

    Ok(PartKey {
        doc,
        key: Zeroizing::new(key),
    })
}

impl Store {
    pub fn keep_part(
        &mut self,
        space: Uuid,
        doc: Uuid,
        id: Uuid,
        key: &[u8; PART_KEY_BYTES],
    ) -> Result<(), Error> {
        let tx = self.0.savepoint()?;
        let (id_text, space_text) = (id.to_string(), space.to_string());

        claim_file(&tx, space, doc, id)?;

        if tx.execute(
            KEEP_PART,
            params![id_text, space_text, doc.to_string(), &key[..]],
        )? != 1
        {
            return Err(Error::Conflict);
        }

        tx.execute(FORGET_ASSET, [asset_key(space, id)])?;
        tx.commit()?;

        Ok(())
    }

    pub fn may_keep_part(&self, space: Uuid, doc: Uuid, id: Uuid) -> Result<bool, Error> {
        let ids = params![id.to_string(), space.to_string(), doc.to_string()];

        Ok(self.0.query_row(MAY_KEEP, ids, |r| r.get(0))?)
    }

    pub fn part_key(&self, space: Uuid, id: Uuid) -> Result<Option<PartKey>, Error> {
        let found = self
            .0
            .query_row(PART_KEY, params![id.to_string(), space.to_string()], |r| {
                Ok((uuid_col(r, 0)?, Zeroizing::new(r.get::<_, Vec<u8>>(1)?)))
            })
            .optional()?;

        found.map(|(doc, raw)| part_key_of(doc, &raw)).transpose()
    }

    pub fn has_part(&self, space: Uuid, id: Uuid) -> Result<bool, Error> {
        Ok(self
            .0
            .query_row(HAS_PART, params![id.to_string(), space.to_string()], |r| {
                r.get(0)
            })?)
    }

    pub fn parts_in(&self, space: Uuid) -> Result<BTreeMap<Uuid, Uuid>, Error> {
        Ok(self
            .0
            .prepare(PARTS_IN_SPACE)?
            .query_map([space.to_string()], |r| {
                Ok((uuid_col(r, 0)?, uuid_col(r, 1)?))
            })?
            .collect::<Result<_, _>>()?)
    }

    pub fn unsent_parts(
        &self,
        space: Uuid,
        sent_prefix: &str,
    ) -> Result<BTreeMap<Uuid, Uuid>, Error> {
        Ok(self
            .0
            .prepare(UNSENT_PARTS)?
            .query_map(params![space.to_string(), sent_prefix], |r| {
                Ok((uuid_col(r, 0)?, uuid_col(r, 1)?))
            })?
            .collect::<Result<_, _>>()?)
    }

    pub fn unsent_files(&self, space: Uuid, sent_prefix: &str) -> Result<BTreeSet<Uuid>, Error> {
        Ok(self
            .0
            .prepare(UNSENT_FILES)?
            .query_map(params![space.to_string(), sent_prefix], |r| uuid_col(r, 0))?
            .collect::<Result<_, _>>()?)
    }

    pub fn has_unsent_derived(&self, doc: Uuid, sent_prefix: &str) -> Result<bool, Error> {
        Ok(self
            .0
            .query_row(UNSENT_DERIVED, params![doc.to_string(), sent_prefix], |r| {
                r.get(0)
            })?)
    }

    pub fn outbox_waits_for_parts(&self, space: Uuid, sent_prefix: &str) -> Result<bool, Error> {
        Ok(self.0.query_row(
            OUTBOX_UNSENT,
            params![space.to_string(), sent_prefix],
            |r| r.get(0),
        )?)
    }

    pub fn all_parts(&self) -> Result<BTreeSet<Uuid>, Error> {
        Ok(self
            .0
            .prepare(ALL_PARTS)?
            .query_map([], |r| uuid_col(r, 0))?
            .collect::<Result<_, _>>()?)
    }

    pub fn forget_part(&self, space: Uuid, id: Uuid) -> Result<(), Error> {
        self.0
            .execute(FORGET_PART, params![id.to_string(), space.to_string()])?;

        Ok(())
    }

    pub fn touch_parts(&self, ids: &[Uuid], now: i64) -> Result<(), Error> {
        for id in ids {
            self.0.execute(
                TOUCH_PART,
                params![id.to_string(), now, TOUCH_AFTER_SECONDS],
            )?;
        }

        Ok(())
    }

    pub fn cached_parts(&self, space: Uuid) -> Result<Vec<CachedPart>, Error> {
        Ok(self
            .0
            .prepare(CACHED_PARTS)?
            .query_map([space.to_string()], |r| {
                Ok(CachedPart {
                    id: uuid_col(r, 0)?,
                    doc: uuid_col(r, 1)?,
                    used_at: r.get(2)?,
                })
            })?
            .collect::<Result<_, _>>()?)
    }
}
