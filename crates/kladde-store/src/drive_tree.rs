use crate::{Error, Store, uuid_col};
use rusqlite::{Row, params};
use uuid::Uuid;

const TREE: &str = "SELECT n.id,n.kind='folder',n.title,n.parent,coalesce(m.size,0),
            coalesce(m.modified,(SELECT max(l.stamp) FROM listing l WHERE l.id=n.id AND l.space=n.space),0),f.file,f.name
     FROM notes n LEFT JOIN drive_meta m ON m.doc=n.id LEFT JOIN page_files f ON f.doc=n.id
     WHERE n.space=?1 AND n.archived=?2 AND n.kind IN ('folder','file')
       AND (n.kind='folder' OR (f.file IS NOT NULL AND m.doc IS NOT NULL))
     ORDER BY n.id";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DriveEntry {
    pub id: Uuid,
    pub folder: bool,
    pub name: String,
    pub parent: Option<Uuid>,
    pub size: u64,
    pub modified: i64,
    pub revision: Option<Uuid>,
}

fn optional_id(row: &Row<'_>, column: usize) -> rusqlite::Result<Option<Uuid>> {
    let text: Option<String> = row.get(column)?;

    Ok(text.and_then(|id| id.parse().ok()))
}

fn entry_of(row: &Row<'_>) -> rusqlite::Result<DriveEntry> {
    let folder: bool = row.get(1)?;
    let title: String = row.get(2)?;
    let listed: Option<String> = row.get(7)?;
    let size: i64 = row.get(4)?;

    Ok(DriveEntry {
        id: uuid_col(row, 0)?,
        folder,
        name: listed.filter(|_| !folder).unwrap_or(title),
        parent: optional_id(row, 3)?,
        size: u64::try_from(size).unwrap_or_default(),
        modified: row.get(5)?,
        revision: optional_id(row, 6)?.filter(|_| !folder),
    })
}

impl Store {
    pub fn drive_tree(&self, space: Uuid) -> Result<Vec<DriveEntry>, Error> {
        self.tree_of(space, false)
    }

    pub fn drive_trash(&self, space: Uuid) -> Result<Vec<DriveEntry>, Error> {
        self.tree_of(space, true)
    }

    fn tree_of(&self, space: Uuid, trashed: bool) -> Result<Vec<DriveEntry>, Error> {
        let mut entries: Vec<DriveEntry> = self
            .0
            .prepare(TREE)?
            .query_map(params![space.to_string(), trashed], entry_of)?
            .collect::<Result<_, _>>()?;

        entries.dedup_by_key(|entry| entry.id);

        Ok(entries)
    }
}
