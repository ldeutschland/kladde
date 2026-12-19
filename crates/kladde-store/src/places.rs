use crate::{Error, Store, uuid_col};
use uuid::Uuid;

const PLACES: &str = "SELECT n.id,n.space,n.kind,n.title,n.parent,coalesce(s.time,0) FROM notes n
     LEFT JOIN save_times s ON s.id=n.id
     WHERE n.archived=0 AND n.kind IN ('page','database','row','folder')
     ORDER BY n.kind='row',coalesce(s.time,0) DESC,n.rowid DESC LIMIT ?1";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub id: Uuid,
    pub space: Uuid,
    pub kind: String,
    pub title: String,
    pub parent: Option<Uuid>,
    pub edited: i64,
}

fn place_of(row: &rusqlite::Row<'_>) -> rusqlite::Result<Place> {
    let parent: Option<String> = row.get(4)?;

    Ok(Place {
        id: uuid_col(row, 0)?,
        space: uuid_col(row, 1)?,
        kind: row.get(2)?,
        title: row.get(3)?,
        parent: parent.and_then(|id| id.parse().ok()),
        edited: row.get(5)?,
    })
}

impl Store {
    pub fn places(&self, limit: u32) -> Result<Vec<Place>, Error> {
        Ok(self
            .0
            .prepare(PLACES)?
            .query_map([limit], place_of)?
            .collect::<Result<_, _>>()?)
    }
}
