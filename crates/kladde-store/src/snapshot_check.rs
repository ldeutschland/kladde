use crate::{
    Error,
    opening::{SCHEMA_VERSION, unlock},
};

use rusqlite::{Connection, OpenFlags};
use serde::Serialize;
use std::path::Path;

const INTACT: &str = "ok";
const CONTENTS: &str = "SELECT count(*) FILTER (WHERE kind='workspace'),count(*) FILTER (WHERE kind IN ('page','database')) FROM notes";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct SnapshotContents {
    pub notebooks: i64,
    pub pages: i64,
}

pub fn snapshot_contents(path: &Path, key: &[u8; 32]) -> Result<SnapshotContents, Error> {
    contents(&read_only(path, key)?)
}

pub fn verify_snapshot(path: &Path, key: &[u8; 32]) -> Result<SnapshotContents, Error> {
    let db = read_only(path, key)?;
    let verdict: String = db.query_row("PRAGMA quick_check(1)", [], |r| r.get(0))?;

    if verdict != INTACT {
        return Err(Error::Invalid);
    }

    contents(&db)
}

fn read_only(path: &Path, key: &[u8; 32]) -> Result<Connection, Error> {
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let db = Connection::open_with_flags(path, flags)?;

    unlock(&db, key)?;
    db.execute_batch("PRAGMA trusted_schema=OFF; PRAGMA query_only=ON;")?;
    let version: i64 = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;

    if !(1..=SCHEMA_VERSION).contains(&version) {
        return Err(Error::Invalid);
    }

    Ok(db)
}

fn contents(db: &Connection) -> Result<SnapshotContents, Error> {
    Ok(db.query_row(CONTENTS, [], |r| {
        Ok(SnapshotContents {
            notebooks: r.get(0)?,
            pages: r.get(1)?,
        })
    })?)
}
