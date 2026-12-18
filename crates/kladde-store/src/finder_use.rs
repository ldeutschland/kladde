use crate::{Error, Store, uuid_col};
use rusqlite::params;
use uuid::Uuid;

const NOTE_USE: &str = "INSERT INTO finder_use(doc,used)
     SELECT n.id,?3 FROM notes n JOIN notes r ON r.id=n.space AND r.kind='drive'
      WHERE n.id=?1 AND n.space=?2 AND n.kind='file'
     ON CONFLICT(doc) DO UPDATE SET used=max(used,excluded.used)";
const IDLE: &str = "SELECT u.doc FROM finder_use u JOIN notes n ON n.id=u.doc
     WHERE n.space=?1 AND u.used<?2 ORDER BY u.used,u.doc LIMIT ?3";
const FORGET: &str = "DELETE FROM finder_use WHERE doc=?1";

impl Store {
    pub fn note_finder_use(&self, space: Uuid, doc: Uuid, at: i64) -> Result<(), Error> {
        self.0
            .execute(NOTE_USE, params![doc.to_string(), space.to_string(), at])?;

        Ok(())
    }

    pub fn finder_idle(&self, space: Uuid, before: i64, limit: u32) -> Result<Vec<Uuid>, Error> {
        Ok(self
            .0
            .prepare(IDLE)?
            .query_map(params![space.to_string(), before, limit], |r| {
                uuid_col(r, 0)
            })?
            .collect::<Result<_, _>>()?)
    }

    pub fn forget_finder_use(&self, doc: Uuid) -> Result<(), Error> {
        self.0.execute(FORGET, [doc.to_string()])?;

        Ok(())
    }
}
