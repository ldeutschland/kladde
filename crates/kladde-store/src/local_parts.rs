use crate::{Error, Store, attachment_files::claim_file, uuid_col};
use rusqlite::{OptionalExtension, params};
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;
use zeroize::Zeroizing;

pub const PART_KEY_BYTES: usize = 32;

const KEEP_PART: &str = "INSERT INTO local_parts VALUES(?1,?2,?3,?4) ON CONFLICT(id) DO UPDATE SET key=excluded.key WHERE local_parts.doc=excluded.doc AND local_parts.space=excluded.space";
const PART_KEY: &str = "SELECT doc,key FROM local_parts WHERE id=?1 AND space=?2";
const HAS_PART: &str = "SELECT exists(SELECT 1 FROM local_parts WHERE id=?1 AND space=?2)";
const PARTS_IN_SPACE: &str = "SELECT id,doc FROM local_parts WHERE space=?1";
const ALL_PARTS: &str = "SELECT id FROM local_parts";
const FORGET_PART: &str = "DELETE FROM local_parts WHERE id=?1 AND space=?2";
const FORGET_ASSET: &str = "DELETE FROM private_state WHERE id=?1";

pub struct PartKey {
    pub doc: Uuid,
    pub key: Zeroizing<[u8; PART_KEY_BYTES]>,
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
}
