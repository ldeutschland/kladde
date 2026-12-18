use crate::{Error, Store, merge::restored, revert::revert, uuid_col};
use rusqlite::{OptionalExtension, params};
use uuid::Uuid;
use yrs::{ReadTxn, Transact};

const FORGET_PENDING_PUSHES: &str = "DELETE FROM private_state WHERE substr(id,1,5)='wire:'";
const MARK_EVERY_NOTE: &str = "INSERT OR IGNORE INTO restored_notes SELECT id FROM notes";
const ANY_RESTORED: &str = "SELECT exists(SELECT 1 FROM restored_notes)";
const RESTORED_IN_SPACE: &str =
    "SELECT exists(SELECT 1 FROM restored_notes r JOIN notes n ON n.id=r.id WHERE n.space=?1)";
const IS_RESTORED: &str = "SELECT exists(SELECT 1 FROM restored_notes WHERE id=?1)";
const SETTLE: [&str; 2] = [
    "DELETE FROM restored_notes WHERE id=?1",
    "DELETE FROM restored_undo WHERE id=?1",
];
const SETTLE_SPACE: [&str; 2] = [
    "DELETE FROM restored_notes WHERE id IN (SELECT id FROM notes WHERE space=?1)",
    "DELETE FROM restored_undo WHERE id IN (SELECT id FROM notes WHERE space=?1)",
];
const NOTE_STATES: &str = "SELECT id,data FROM notes";
const NOTE_STATE: &str = "SELECT data FROM notes WHERE id=?1";
const REMEMBER_UNDO: &str = "INSERT OR REPLACE INTO restored_undo(id,undo) VALUES(?1,?2)";
const RESTORED_UNDO: &str = "SELECT undo FROM restored_undo WHERE id=?1";

impl Store {
    pub fn is_idle(&self) -> bool {
        self.0.is_autocommit()
    }

    pub fn mark_restored(&mut self) -> Result<(), Error> {
        let tx = self.0.transaction()?;

        tx.execute(FORGET_PENDING_PUSHES, [])?;
        tx.execute(MARK_EVERY_NOTE, [])?;
        tx.commit()?;

        Ok(())
    }

    pub fn remember_undo(&mut self, live: &Store) -> Result<(), Error> {
        let mut known = live.0.prepare(NOTE_STATES)?;
        let rows = known.query_map([], |r| Ok((uuid_col(r, 0)?, r.get::<_, Vec<u8>>(1)?)))?;
        let tx = self.0.transaction()?;

        for row in rows {
            let (id, live_state) = row?;
            let restored_state: Option<Vec<u8>> = tx
                .query_row(NOTE_STATE, [id.to_string()], |r| r.get(0))
                .optional()?;
            let undo = restored_state.and_then(|state| undo_since(&state, &live_state));

            if let Some(undo) = undo {
                tx.execute(REMEMBER_UNDO, params![id.to_string(), undo])?;
            }
        }

        tx.commit()?;

        Ok(())
    }

    pub(crate) fn restored_undo(&self, id: Uuid) -> Result<Option<Vec<u8>>, Error> {
        Ok(self
            .0
            .query_row(RESTORED_UNDO, [id.to_string()], |r| r.get(0))
            .optional()?)
    }

    pub fn is_restored(&self, id: Uuid) -> Result<bool, Error> {
        Ok(self
            .0
            .query_row(IS_RESTORED, [id.to_string()], |r| r.get(0))?)
    }

    pub fn has_restored(&self, space: Uuid) -> Result<bool, Error> {
        Ok(self
            .0
            .query_row(RESTORED_IN_SPACE, [space.to_string()], |r| r.get(0))?)
    }

    pub fn settle_restored(&mut self, ids: &[Uuid]) -> Result<(), Error> {
        let any: bool = self.0.query_row(ANY_RESTORED, [], |r| r.get(0))?;

        if !any || ids.is_empty() {
            return Ok(());
        }

        let tx = self.0.transaction()?;

        for id in ids {
            for statement in SETTLE {
                tx.execute(statement, [id.to_string()])?;
            }
        }

        tx.commit()?;

        Ok(())
    }

    pub fn settle_restored_space(&mut self, space: Uuid) -> Result<(), Error> {
        let tx = self.0.transaction()?;

        for statement in SETTLE_SPACE {
            tx.execute(statement, [space.to_string()])?;
        }

        tx.commit()?;

        Ok(())
    }
}

fn undo_since(restored_state: &[u8], live_state: &[u8]) -> Option<Vec<u8>> {
    if restored_state == live_state {
        return None;
    }

    let live = restored(live_state).ok()?;
    let seen = live.transact().state_vector();

    revert(&live, &restored(restored_state).ok()?)
        .then(|| live.transact().encode_state_as_update_v1(&seen))
}
