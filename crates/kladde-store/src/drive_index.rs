use crate::{
    Error, Note, Store,
    drive_derived::derived_for,
    drive_files::{self, MAX_NAME_CHARS, Revision},
    drive_text::{MAX_LABELS, is_label},
    search::AttachmentJob,
    uuid_col,
};

use rusqlite::{Connection, OptionalExtension, params};
use uuid::Uuid;

pub(crate) const FAMILIES: [&str; 11] = [
    "other",
    "image",
    "pdf",
    "document",
    "spreadsheet",
    "presentation",
    "audio",
    "video",
    "text",
    "archive",
    "folder",
];
pub(crate) const FOLDER_FAMILY: usize = 10;
pub(crate) const LABEL_SEPARATOR: char = '\u{1d}';
pub const MAX_LABEL_TEXT_BYTES: usize = 4096;
const MAX_DRIVE_TEXT_BYTES: usize = 1_048_576;
const BACKFILL_STATE: &str = "drive-backfill";
const DRIVE_STATUSES: [&str; 5] = ["ready", "partial", "unsupported", "unreadable", "remote"];

const EXTENSIONS: [(&str, usize); 58] = [
    ("jpg", 1),
    ("jpeg", 1),
    ("png", 1),
    ("gif", 1),
    ("heic", 1),
    ("heif", 1),
    ("webp", 1),
    ("tif", 1),
    ("tiff", 1),
    ("bmp", 1),
    ("avif", 1),
    ("svg", 1),
    ("pdf", 2),
    ("doc", 3),
    ("docx", 3),
    ("odt", 3),
    ("rtf", 3),
    ("pages", 3),
    ("xls", 4),
    ("xlsx", 4),
    ("ods", 4),
    ("numbers", 4),
    ("csv", 4),
    ("tsv", 4),
    ("ppt", 5),
    ("pptx", 5),
    ("odp", 5),
    ("key", 5),
    ("m4a", 6),
    ("mp3", 6),
    ("wav", 6),
    ("aac", 6),
    ("ogg", 6),
    ("oga", 6),
    ("flac", 6),
    ("caf", 6),
    ("aiff", 6),
    ("opus", 6),
    ("mp4", 7),
    ("m4v", 7),
    ("mov", 7),
    ("webm", 7),
    ("mkv", 7),
    ("avi", 7),
    ("txt", 8),
    ("md", 8),
    ("markdown", 8),
    ("json", 8),
    ("xml", 8),
    ("log", 8),
    ("yaml", 8),
    ("yml", 8),
    ("zip", 9),
    ("gz", 9),
    ("tgz", 9),
    ("tar", 9),
    ("7z", 9),
    ("rar", 9),
];
const TYPE_PREFIXES: [(&str, usize); 5] = [
    ("image/", 1),
    ("application/pdf", 2),
    ("audio/", 6),
    ("video/", 7),
    ("text/", 8),
];

const ROWS_OF: &str = "SELECT rowid,file,name,status FROM page_files WHERE doc=?1";
const ADD_ROW: &str = "INSERT INTO page_files(doc,file,name) VALUES(?1,?2,?3)";
const ADD_WORDS: &str = "INSERT INTO file_words(rowid,name,body) VALUES(?1,?2,'')";
const DROP_WORDS: &str = "DELETE FROM file_words WHERE rowid=?1";
const DROP_ROW: &str = "DELETE FROM page_files WHERE rowid=?1";
const DROP_EMBEDDED: &str = "DELETE FROM embedded WHERE doc=?1 AND file=?2";
const RENAME_ROW: &str = "UPDATE page_files SET name=?2 WHERE rowid=?1";
const RENAME_WORDS: &str = "UPDATE file_words SET name=?2 WHERE rowid=?1";
const WORDS_OF: &str = "SELECT name FROM file_words WHERE rowid=?1";
const REQUEUE: &str =
    "UPDATE page_files SET status='pending',retry_at=0 WHERE doc=?1 AND status='remote'";
const WRITE_META: &str = "INSERT INTO drive_meta(doc,space,family,size,modified) VALUES(?1,?2,?3,?4,?5)
     ON CONFLICT(doc) DO UPDATE SET space=excluded.space,family=excluded.family,size=excluded.size,modified=excluded.modified";
const CLEAR_LABELS: &str = "UPDATE drive_meta SET labels='' WHERE doc=?1";
const DROP_META: &str = "DELETE FROM drive_meta WHERE doc=?1";
const FINISH: &str = "UPDATE page_files SET status=?3 WHERE doc=?1 AND file=?2 AND status='pending' RETURNING rowid,name";
const SET_LABELS: &str = "UPDATE drive_meta SET labels=?2 WHERE doc=?1";
const SET_WORDS: &str = "UPDATE file_words SET name=?2,body=?3 WHERE rowid=?1";
const STALE: &str = "UPDATE embedded SET stale=1 WHERE doc=?1 AND file=?2";
const DEFER: &str =
    "UPDATE page_files SET retry_at=unixepoch()+?3 WHERE doc=?1 AND file=?2 AND status='pending'";
const REMOTE_REVISION: &str = "SELECT file FROM page_files WHERE doc=?1 AND status='remote'";
const NEXT_FILES: &str =
    "SELECT rowid,id FROM notes WHERE kind='file' AND rowid>?1 ORDER BY rowid LIMIT ?2";

pub struct Recognized<'a> {
    pub status: &'a str,
    pub text: &'a str,
    pub labels: &'a [String],
    pub words: &'a str,
}

struct Row {
    rowid: i64,
    file: Uuid,
    name: String,
    status: String,
}

pub(crate) fn family_of(name: &str, media: &str) -> usize {
    let extension = name
        .rsplit_once('.')
        .map(|(_, extension)| extension.to_ascii_lowercase())
        .unwrap_or_default();

    EXTENSIONS
        .iter()
        .find(|(known, _)| *known == extension)
        .or_else(|| {
            TYPE_PREFIXES
                .iter()
                .find(|(prefix, _)| media.starts_with(prefix))
        })
        .map_or(0, |(_, family)| *family)
}

pub fn family_code(name: &str) -> Option<usize> {
    FAMILIES.iter().position(|family| *family == name)
}

fn shown_name(title: &str, revision: &Revision) -> String {
    let cleaned: String = title
        .chars()
        .filter(|c| {
            !c.is_control() && !matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
        })
        .take(MAX_NAME_CHARS)
        .collect();

    if cleaned.trim().is_empty() {
        return revision.name.clone();
    }

    cleaned
}

pub(crate) fn searchable_name(name: &str, labels: &str) -> String {
    if labels.is_empty() {
        return name.to_string();
    }

    format!("{name}{LABEL_SEPARATOR}{labels}")
}

fn stored_rows(db: &Connection, doc: Uuid) -> Result<Vec<Row>, Error> {
    Ok(db
        .prepare(ROWS_OF)?
        .query_map([doc.to_string()], |r| {
            Ok(Row {
                rowid: r.get(0)?,
                file: uuid_col(r, 1)?,
                name: r.get(2)?,
                status: r.get(3)?,
            })
        })?
        .collect::<Result<_, _>>()?)
}

fn drop_row(db: &Connection, doc: Uuid, row: &Row) -> Result<(), Error> {
    db.execute(DROP_WORDS, [row.rowid])?;
    db.execute(DROP_ROW, [row.rowid])?;
    db.execute(
        DROP_EMBEDDED,
        params![doc.to_string(), row.file.to_string()],
    )?;

    Ok(())
}

fn forget(db: &Connection, doc: Uuid) -> Result<(), Error> {
    for row in stored_rows(db, doc)? {
        drop_row(db, doc, &row)?;
    }

    db.execute(DROP_META, [doc.to_string()])?;

    Ok(())
}

fn add_row(db: &Connection, doc: Uuid, revision: Uuid, name: &str) -> Result<(), Error> {
    db.execute(
        ADD_ROW,
        params![doc.to_string(), revision.to_string(), name],
    )?;
    db.execute(ADD_WORDS, params![db.last_insert_rowid(), name])?;
    db.execute(CLEAR_LABELS, [doc.to_string()])?;

    Ok(())
}

fn stored_words(db: &Connection, rowid: i64) -> Result<String, Error> {
    let searchable: String = db
        .query_row(WORDS_OF, [rowid], |r| r.get(0))
        .optional()?
        .unwrap_or_default();

    Ok(searchable
        .split_once(LABEL_SEPARATOR)
        .map(|(_, words)| words.to_string())
        .unwrap_or_default())
}

fn keep_row(db: &Connection, doc: Uuid, row: &Row, name: &str, carded: bool) -> Result<(), Error> {
    if row.name != name {
        let words = stored_words(db, row.rowid)?;

        db.execute(RENAME_ROW, params![row.rowid, name])?;
        db.execute(
            RENAME_WORDS,
            params![row.rowid, searchable_name(name, &words)],
        )?;
        db.execute(STALE, params![doc.to_string(), row.file.to_string()])?;
    }

    if carded && row.status == "remote" {
        db.execute(REQUEUE, [doc.to_string()])?;
    }

    Ok(())
}

fn write_meta(db: &Connection, note: &Note, revision: &Revision, name: &str) -> Result<(), Error> {
    db.execute(
        WRITE_META,
        params![
            note.id.to_string(),
            note.space.to_string(),
            family_of(name, &revision.media) as i64,
            revision.size as i64,
            revision.modified
        ],
    )?;

    Ok(())
}

pub(crate) fn refresh(db: &Connection, note: &Note) -> Result<(), Error> {
    let Ok(state) = drive_files::file_state(&note.data) else {
        return forget(db, note.id);
    };

    let current = state
        .current
        .and_then(|id| state.revisions.iter().find(|revision| revision.id == id));
    let Some(revision) = current else {
        return forget(db, note.id);
    };

    let name = shown_name(&note.title, revision);
    let carded = derived_for(&note.data, revision.id)?.card.is_some();
    let mut kept = false;

    write_meta(db, note, revision, &name)?;

    for row in stored_rows(db, note.id)? {
        if row.file == revision.id && !kept {
            keep_row(db, note.id, &row, &name, carded)?;
            kept = true;
        } else {
            drop_row(db, note.id, &row)?;
        }
    }

    if !kept {
        add_row(db, note.id, revision.id, &name)?;
    }

    Ok(())
}

fn recognized_fits(found: &Recognized) -> bool {
    DRIVE_STATUSES.contains(&found.status)
        && found.text.len() <= MAX_DRIVE_TEXT_BYTES
        && found.labels.len() <= MAX_LABELS
        && found.labels.iter().all(|label| is_label(label))
        && found.words.len() <= MAX_LABEL_TEXT_BYTES
        && !found.words.chars().any(char::is_control)
}

fn backfill_cursor(db: &Connection) -> Result<Option<i64>, Error> {
    let stored: Option<Vec<u8>> = db
        .query_row(
            "SELECT value FROM private_state WHERE id=?1",
            [BACKFILL_STATE],
            |r| r.get(0),
        )
        .optional()?;

    Ok(stored.map(|raw| <[u8; 8]>::try_from(raw.as_slice()).map_or(0, i64::from_le_bytes)))
}

pub(crate) fn start_backfill(db: &Connection) -> Result<(), Error> {
    db.execute(
        crate::private_state::SET_STATE,
        params![BACKFILL_STATE, 0i64.to_le_bytes().to_vec()],
    )?;

    Ok(())
}

fn refresh_by_id(db: &Connection, id: Uuid) -> Result<(), Error> {
    let Some(note) = Store::read_note(db, id)? else {
        return Ok(());
    };

    match refresh(db, &note) {
        Ok(()) | Err(Error::Invalid) => Ok(()),
        Err(error) => Err(error),
    }
}

impl Store {
    pub fn finish_drive_file(
        &mut self,
        job: &AttachmentJob,
        found: &Recognized,
    ) -> Result<(), Error> {
        if !recognized_fits(found) {
            return Err(Error::Invalid);
        }

        let tx = self.0.savepoint()?;
        let (doc, file) = (job.doc.to_string(), job.file.to_string());
        let row: Option<(i64, String)> = tx
            .query_row(FINISH, params![doc, file, found.status], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .optional()?;

        if let Some((rowid, name)) = row {
            tx.execute(SET_LABELS, params![doc, found.labels.join(" ")])?;
            tx.execute(
                SET_WORDS,
                params![rowid, searchable_name(&name, found.words), found.text],
            )?;
            tx.execute(STALE, params![doc, file])?;
        }

        tx.commit()?;

        Ok(())
    }

    pub fn defer_drive_file(&self, job: &AttachmentJob, seconds: u32) -> Result<(), Error> {
        self.0.execute(
            DEFER,
            params![job.doc.to_string(), job.file.to_string(), seconds],
        )?;

        Ok(())
    }

    pub fn remote_revision(&self, doc: Uuid) -> Result<Option<Uuid>, Error> {
        Ok(self
            .0
            .query_row(REMOTE_REVISION, [doc.to_string()], |r| uuid_col(r, 0))
            .optional()?)
    }

    pub fn requeue_remote(&self, doc: Uuid) -> Result<bool, Error> {
        Ok(self.0.execute(REQUEUE, [doc.to_string()])? > 0)
    }

    pub fn backfill_drive(&mut self, limit: u32) -> Result<bool, Error> {
        let tx = self.0.transaction()?;
        let Some(cursor) = backfill_cursor(&tx)? else {
            return Ok(false);
        };

        let batch: Vec<(i64, Uuid)> = tx
            .prepare(NEXT_FILES)?
            .query_map(params![cursor, limit], |r| Ok((r.get(0)?, uuid_col(r, 1)?)))?
            .collect::<Result<_, _>>()?;

        for (_, id) in &batch {
            refresh_by_id(&tx, *id)?;
        }

        let more = batch.len() as u32 == limit;

        match batch.last() {
            Some((last, _)) if more => {
                tx.execute(
                    crate::private_state::SET_STATE,
                    params![BACKFILL_STATE, last.to_le_bytes().to_vec()],
                )?;
            }
            _ => {
                tx.execute(crate::private_state::CLEAR_STATE, [BACKFILL_STATE])?;
            }
        }

        tx.commit()?;

        Ok(more)
    }
}
