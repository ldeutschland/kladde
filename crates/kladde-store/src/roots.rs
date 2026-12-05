use crate::{Error, Note, Store};
use rusqlite::{Connection, OptionalExtension};
use uuid::Uuid;

pub const NOTEBOOK: &str = "workspace";
pub const DRIVE: &str = "drive";
pub(crate) const LISTING: &str = "index";
pub const FOLDER: &str = "folder";
pub const FILE: &str = "file";

const NOTEBOOK_ITEMS: [&str; 4] = ["page", "row", "database", "chat"];
const DRIVE_ITEMS: [&str; 2] = [FOLDER, FILE];
const ROOT_KIND: &str =
    "SELECT kind FROM notes WHERE id=?1 AND space=?1 AND kind IN ('workspace','drive')";
const KINDS_IN_SPACE: &str = "SELECT DISTINCT kind FROM notes WHERE space=?1 AND id!=?1";
const ROOTS: &str =
    "SELECT id,title,kind FROM notes WHERE kind IN ('workspace','drive') ORDER BY rowid";

pub fn is_root(kind: &str) -> bool {
    matches!(kind, NOTEBOOK | DRIVE)
}

pub(crate) fn is_known(kind: &str) -> bool {
    is_root(kind)
        || kind == LISTING
        || NOTEBOOK_ITEMS.contains(&kind)
        || DRIVE_ITEMS.contains(&kind)
}

pub fn belongs_to_drive(kind: &str) -> bool {
    kind == DRIVE || DRIVE_ITEMS.contains(&kind)
}

fn fits(kind: &str, root: &str) -> bool {
    kind == LISTING || items_of(root).contains(&kind)
}

fn items_of(root: &str) -> &'static [&'static str] {
    match root {
        DRIVE => &DRIVE_ITEMS,
        _ => &NOTEBOOK_ITEMS,
    }
}

pub(crate) fn root_kind(db: &Connection, space: Uuid) -> Result<Option<String>, Error> {
    Ok(db
        .query_row(ROOT_KIND, [space.to_string()], |r| r.get(0))
        .optional()?)
}

pub(crate) fn check_fit(db: &Connection, note: &Note) -> Result<(), Error> {
    if is_root(&note.kind) {
        return check_root_fit(db, note);
    }

    let root = root_kind(db, note.space)?;

    if !fits(&note.kind, root.as_deref().unwrap_or(NOTEBOOK)) {
        return Err(Error::Invalid);
    }

    Ok(())
}

fn check_root_fit(db: &Connection, root: &Note) -> Result<(), Error> {
    if root_kind(db, root.space)?.is_some() {
        return Ok(());
    }

    let kinds = db
        .prepare(KINDS_IN_SPACE)?
        .query_map([root.space.to_string()], |r| r.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;

    if kinds.iter().any(|kind| !fits(kind, &root.kind)) {
        return Err(Error::Invalid);
    }

    Ok(())
}

impl Store {
    pub fn roots(&self) -> Result<Vec<(Uuid, String, String)>, Error> {
        Ok(self
            .0
            .prepare(ROOTS)?
            .query_map([], |r| Ok((crate::uuid_col(r, 0)?, r.get(1)?, r.get(2)?)))?
            .collect::<Result<_, _>>()?)
    }

    pub fn root_kind(&self, space: Uuid) -> Result<Option<String>, Error> {
        root_kind(&self.0, space)
    }
}
