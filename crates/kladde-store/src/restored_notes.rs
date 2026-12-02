use crate::{Error, Store};
use uuid::Uuid;

const FORGET_PENDING_PUSHES: &str = "DELETE FROM private_state WHERE substr(id,1,5)='wire:'";
const MARK_EVERY_NOTE: &str = "INSERT OR IGNORE INTO restored_notes SELECT id FROM notes";
const ANY_RESTORED: &str = "SELECT exists(SELECT 1 FROM restored_notes)";
const RESTORED_IN_SPACE: &str =
    "SELECT exists(SELECT 1 FROM restored_notes r JOIN notes n ON n.id=r.id WHERE n.space=?1)";
const IS_RESTORED: &str = "SELECT exists(SELECT 1 FROM restored_notes WHERE id=?1)";
const SETTLE: &str = "DELETE FROM restored_notes WHERE id=?1";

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
            tx.execute(SETTLE, [id.to_string()])?;
        }

        tx.commit()?;

        Ok(())
    }
}
