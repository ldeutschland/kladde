use crate::{Error, Store, backup, drive_index, history, listing, search};
use rusqlite::{Connection, OpenFlags};
use std::{path::Path, time::Duration};
use zeroize::Zeroizing;

pub(crate) const SCHEMA_VERSION: i64 = 10;
const WAL: &str = "wal";
const LOCK_WAIT: Duration = Duration::from_secs(2);
const SAFE_SETTINGS: &str =
    "PRAGMA cipher_memory_security=ON; PRAGMA temp_store=MEMORY; PRAGMA trusted_schema=OFF;";
const WAL_SETTINGS: &str = "PRAGMA wal_autocheckpoint=1; PRAGMA journal_size_limit=0;";
const FULL_AUTO_VACUUM: i64 = 1;
const MAX_REBUILT_BYTES: i64 = 256 * 1024 * 1024;
const USED_BYTES: &str = "SELECT (c.page_count-f.freelist_count)*s.page_size FROM pragma_page_count() c,pragma_freelist_count() f,pragma_page_size() s";

fn release_free_pages(db: &Connection) -> Result<(), Error> {
    let mode: i64 = db.query_row("PRAGMA auto_vacuum", [], |r| r.get(0))?;

    if mode == FULL_AUTO_VACUUM {
        return Ok(());
    }

    db.execute_batch("PRAGMA auto_vacuum=FULL")?;
    let used: i64 = db.query_row(USED_BYTES, [], |r| r.get(0))?;

    if used > MAX_REBUILT_BYTES {
        return Ok(());
    }

    let _ = db.execute_batch("VACUUM");

    Ok(())
}

fn add_part_column(db: &Connection, name: &str, added: &str) -> Result<(), Error> {
    let present: bool = db.query_row(
        "SELECT exists(SELECT 1 FROM pragma_table_info('local_parts') WHERE name=?1)",
        [name],
        |r| r.get(0),
    )?;

    if !present {
        db.execute_batch(added)?;
    }

    Ok(())
}

fn add_part_columns(db: &Connection) -> Result<(), Error> {
    add_part_column(
        db,
        "derived",
        "ALTER TABLE local_parts ADD COLUMN derived INTEGER NOT NULL DEFAULT 0",
    )?;

    add_part_column(
        db,
        "used_at",
        "ALTER TABLE local_parts ADD COLUMN used_at INTEGER NOT NULL DEFAULT 0",
    )
}

pub(crate) fn unlock(conn: &Connection, key: &[u8; 32]) -> Result<(), Error> {
    let raw = Zeroizing::new(format!("PRAGMA key=\"x'{}'\"", hex::encode(key)));

    conn.execute_batch(&raw)?;
    let cipher: String = conn.query_row("PRAGMA cipher_version", [], |r| r.get(0))?;

    if cipher.is_empty() {
        return Err(Error::Invalid);
    }

    Ok(())
}

fn journal_mode(conn: &Connection, wanted: &str) -> Result<String, Error> {
    let sql = format!("PRAGMA journal_mode={wanted}");

    Ok(conn.query_row(&sql, [], |r| r.get(0))?)
}

impl Store {
    pub fn open(path: &Path, key: &[u8; 32]) -> Result<Self, Error> {
        let conn = Connection::open(path)?;

        unlock(&conn, key)?;
        conn.execute_batch(SAFE_SETTINGS)?;
        conn.execute_batch("PRAGMA foreign_keys=ON; PRAGMA secure_delete=ON;")?;
        conn.busy_timeout(LOCK_WAIT)?;
        let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;

        if version > SCHEMA_VERSION {
            return Err(Error::Invalid);
        }

        release_free_pages(&conn)?;
        journal_mode(&conn, WAL)?;
        conn.execute_batch(WAL_SETTINGS)?;
        conn.execute_batch("BEGIN IMMEDIATE")?;
        conn.execute_batch(include_str!("schema.sql"))?;
        history::add_columns(&conn)?;
        add_part_columns(&conn)?;

        if version == 1 {
            search::backfill(&conn)?;
        }

        if version == 2 {
            conn.execute("UPDATE page_files SET status='pending',retry_at=0 WHERE status IN ('ready','partial')", [])?;
        }

        if version < 4 {
            listing::rebuild(&conn)?;
        }

        if version < 10 {
            search::reindex(&conn)?;
        }

        if version < 7 {
            conn.execute(
                "UPDATE page_files SET status='pending',retry_at=0 WHERE status='unsupported'",
                [],
            )?;
        }

        if version < 9 {
            drive_index::start_backfill(&conn)?;
        }

        backup::abandon_all(&conn)?;
        conn.execute_batch("COMMIT")?;

        Ok(Self(conn))
    }

    pub fn open_reader(path: &Path, key: &[u8; 32]) -> Result<Self, Error> {
        let flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX;
        let conn = Connection::open_with_flags(path, flags)?;

        unlock(&conn, key)?;
        conn.execute_batch(SAFE_SETTINGS)?;
        conn.execute_batch("PRAGMA query_only=ON;")?;
        conn.busy_timeout(LOCK_WAIT)?;
        let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        let mode: String = conn.query_row("PRAGMA journal_mode", [], |r| r.get(0))?;

        if version != SCHEMA_VERSION || mode != WAL {
            return Err(Error::Invalid);
        }

        Ok(Self(conn))
    }

    pub fn checkpoint(&self) -> Result<bool, Error> {
        let busy: i64 = self
            .0
            .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| r.get(0))?;

        Ok(busy == 0)
    }
}

pub fn use_rollback_journal(path: &Path, key: &[u8; 32]) -> Result<(), Error> {
    let flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let conn = Connection::open_with_flags(path, flags)?;

    unlock(&conn, key)?;
    conn.execute_batch(SAFE_SETTINGS)?;

    match journal_mode(&conn, "DELETE")?.as_str() {
        "delete" => Ok(()),
        _ => Err(Error::Invalid),
    }
}
