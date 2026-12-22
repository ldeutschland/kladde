use crate::{
    Error, Store,
    drive_index::{FAMILIES, FOLDER_FAMILY, LABEL_SEPARATOR, family_code},
    readable::excerpt,
    search::{EXCERPT_LEAD, EXCERPT_WINDOW, MAX_QUERY_BYTES, search_terms},
    uuid_col,
};

use rusqlite::{Row, named_params};
use serde::Serialize;
use uuid::Uuid;

const PAGE_SIZE: u32 = 50;
const MAX_OFFSET: u32 = 10_000;
const MAX_DEPTH: u32 = 64;
const MAX_MATCHED_CHARS: usize = 160;
const MAX_TIME_MS: i64 = 32_503_680_000_000;
const MARK_START: char = '\u{1e}';
const MARK_END: char = '\u{1f}';

const SCOPE: &str = "WITH RECURSIVE tree(id,depth) AS (
        SELECT id,0 FROM notes
         WHERE space=:space AND archived=0 AND kind='folder' AND parent=:folder
        UNION ALL
        SELECT n.id,t.depth+1 FROM tree t CROSS JOIN notes n ON n.parent=t.id
         WHERE n.space=:space AND n.archived=0 AND n.kind='folder' AND t.depth<:depth-1
     )";

const SHOWN: &str = "v.space=:space AND v.archived=0 AND v.kind IN ('folder','file')
     AND (:folder IS NULL OR v.parent=:folder OR v.parent IN (SELECT id FROM tree))";

const FITS: &str = "(:mask=0 OR (:mask>>m.family)&1) AND (:since IS NULL OR m.modified>=:since)
     AND (:min IS NULL OR m.size>=:min) AND (:max IS NULL OR m.size<:max)";

#[derive(Debug, Default, Clone)]
pub struct DriveFilter {
    pub folder: Option<Uuid>,
    pub families: Vec<String>,
    pub since: Option<i64>,
    pub min: Option<u64>,
    pub max: Option<u64>,
}

#[derive(Debug, Serialize)]
pub struct DriveHit {
    pub doc: Uuid,
    pub file: Option<String>,
    pub name: String,
    pub snippet: String,
    pub offset: u32,
    pub page: u32,
    pub matched: String,
    pub label: bool,
}

struct Checked {
    folder: Option<String>,
    mask: i64,
    since: Option<i64>,
    min: Option<i64>,
    max: Option<i64>,
    folders: bool,
}

fn checked(filter: &DriveFilter, offset: u32) -> Result<Checked, Error> {
    let codes = filter
        .families
        .iter()
        .map(|family| family_code(family).ok_or(Error::Invalid))
        .collect::<Result<Vec<_>, _>>()?;
    let mask = codes.iter().fold(0i64, |mask, code| mask | 1 << code);
    let size = |value: Option<u64>| {
        value
            .map(i64::try_from)
            .transpose()
            .map_err(|_| Error::Invalid)
    };

    let (min, max) = (size(filter.min)?, size(filter.max)?);

    if offset > MAX_OFFSET
        || filter.families.len() > FAMILIES.len()
        || filter.folder.is_some_and(|id| id.get_version_num() != 4)
        || filter
            .since
            .is_some_and(|since| !(0..=MAX_TIME_MS).contains(&since))
        || min.zip(max).is_some_and(|(min, max)| min > max)
    {
        return Err(Error::Invalid);
    }

    let unbounded = filter.since.is_none() && min.is_none() && max.is_none();

    Ok(Checked {
        folder: filter.folder.map(|id| id.to_string()),
        mask,
        since: filter.since,
        min,
        max,
        folders: unbounded && (mask == 0 || mask & 1 << FOLDER_FAMILY != 0),
    })
}

fn search_sql() -> String {
    format!(
        "{SCOPE}, hits AS MATERIALIZED (
            SELECT f.doc AS doc,f.file AS file,f.name AS name,f.rowid AS file_row,file_words.rank AS score
            FROM file_words JOIN page_files f ON f.rowid=file_words.rowid JOIN drive_meta m ON m.doc=f.doc
            JOIN notes v ON v.id=f.doc
            WHERE file_words MATCH :query AND m.space=:space AND {SHOWN} AND {FITS}
            UNION ALL
            SELECT v.id,NULL,v.title,0,words.rank FROM words JOIN notes v ON v.id=words.id
            WHERE words MATCH :query AND words.space=:space AND v.kind='folder' AND {SHOWN} AND :folders
            ORDER BY score LIMIT :limit OFFSET :offset
         ), positions AS MATERIALIZED (
            SELECT h.*,highlight(file_words,0,char(30),char(31)) AS marked,
                   instr(highlight(file_words,1,char(30),char(31)),char(30)) AS first,
                   instr(highlight(file_words,1,char(30),char(31)),char(31)) AS last
            FROM hits h JOIN file_words ON file_words.rowid=h.file_row WHERE file_words MATCH :query
         )
         SELECT p.doc,p.file,p.name,p.marked,
                CASE WHEN p.first>0 THEN substr(w.body,max(1,p.first-:lead),:window) ELSE '' END,
                max(0,p.first-1),
                length(substr(w.body,1,max(0,p.first-1)))-length(replace(substr(w.body,1,max(0,p.first-1)),char(12),'')),
                CASE WHEN p.first>0 THEN substr(w.body,p.first,min(160,max(0,p.last-p.first-1))) ELSE '' END,
                p.score,length(w.body)
         FROM positions p JOIN file_words w ON w.rowid=p.file_row
         UNION ALL
         SELECT doc,NULL,name,'','',0,0,'',score,0 FROM hits WHERE file IS NULL
         ORDER BY 9"
    )
}

fn browse_sql() -> String {
    format!(
        "{SCOPE}
         SELECT f.doc AS doc,f.file,f.name,'','',0,0,'',0,0,m.modified AS modified
         FROM drive_meta m CROSS JOIN page_files f ON f.doc=m.doc CROSS JOIN notes v ON v.id=m.doc
         WHERE m.space=:space AND {SHOWN} AND {FITS}
         UNION ALL
         SELECT v.id,NULL,v.title,'','',0,0,'',0,0,
                coalesce((SELECT max(l.stamp) FROM listing l WHERE l.id=v.id AND l.space=v.space),0)
         FROM notes v WHERE v.kind='folder' AND {SHOWN} AND :folders
         ORDER BY modified DESC,doc DESC LIMIT :limit OFFSET :offset"
    )
}

fn marked_name(marked: &str) -> (String, bool) {
    let Some((before, rest)) = marked.split_once(MARK_START) else {
        return (String::new(), false);
    };

    let token: String = rest
        .split(MARK_END)
        .next()
        .unwrap_or_default()
        .chars()
        .take(MAX_MATCHED_CHARS)
        .collect();

    (token, before.contains(LABEL_SEPARATOR))
}

fn drive_hit(row: &Row<'_>) -> rusqlite::Result<DriveHit> {
    let marked: String = row.get(3)?;
    let window: String = row.get(4)?;
    let offset: u32 = row.get(5)?;
    let body_match: String = row.get(7)?;
    let total: u32 = row.get(9)?;
    let (name_match, label) = marked_name(&marked);
    let from_body = !body_match.is_empty();
    let start = offset.saturating_sub(EXCERPT_LEAD);
    let snippet = if from_body {
        let shown = window.chars().count() as u32;

        excerpt(
            &window,
            (offset - start) as usize,
            start > 0,
            start + shown < total,
        )
    } else {
        String::new()
    };

    Ok(DriveHit {
        doc: uuid_col(row, 0)?,
        file: row.get(1)?,
        name: row.get(2)?,
        snippet,
        offset,
        page: row.get(6)?,
        matched: if from_body { body_match } else { name_match },
        label: !from_body && label,
    })
}

impl Store {
    pub fn search_drive(
        &self,
        space: Uuid,
        query: &str,
        filter: &DriveFilter,
        offset: u32,
    ) -> Result<Vec<DriveHit>, Error> {
        if query.len() > MAX_QUERY_BYTES {
            return Err(Error::Invalid);
        }

        let checked = checked(filter, offset)?;
        let terms = search_terms(query);
        let browsing = terms.is_empty();

        if browsing
            && checked.mask == 0
            && checked.since.is_none()
            && checked.min.is_none()
            && checked.max.is_none()
        {
            return Ok(vec![]);
        }

        let space = space.to_string();
        let shared = named_params! {
            ":space": space,
            ":folder": checked.folder,
            ":depth": MAX_DEPTH,
            ":mask": checked.mask,
            ":since": checked.since,
            ":min": checked.min,
            ":max": checked.max,
            ":folders": checked.folders,
            ":limit": PAGE_SIZE,
            ":offset": offset,
        };

        if browsing {
            let mut stmt = self.0.prepare(&browse_sql())?;

            return Ok(stmt
                .query_map(shared, drive_hit)?
                .collect::<Result<_, _>>()?);
        }

        let query = terms.join(" ");
        let mut all = shared.to_vec();
        let extra = named_params! {
            ":query": query,
            ":lead": EXCERPT_LEAD,
            ":window": EXCERPT_WINDOW,
        };

        all.extend_from_slice(extra);
        let mut stmt = self.0.prepare(&search_sql())?;

        Ok(stmt
            .query_map(all.as_slice(), drive_hit)?
            .collect::<Result<_, _>>()?)
    }
}
