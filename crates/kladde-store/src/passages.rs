use crate::readable::{readable, tidy};
use crate::{Error, SearchHit, Store, uuid_col};
use rusqlite::{Connection, OptionalExtension, params};
use uuid::Uuid;

const PAGE_FILE: &str = "";
const SNIPPET_CHARS: usize = 360;
const MATCHED_CHARS: usize = 120;
const MAX_PASSAGES: usize = 64;
const MAX_PASSAGE_BYTES: usize = 8192;
const MAX_DIGEST_BYTES: usize = 128;
const MAX_MODEL_BYTES: usize = 64;

const NEXT_PAGE: &str = "SELECT n.id,n.title,n.body,e.digest FROM notes n
     LEFT JOIN embedded e ON e.doc=n.id AND e.file=''
     LEFT JOIN save_times s ON s.id=n.id
     WHERE n.space=?1 AND n.archived=0 AND n.kind IN ('page','row','database')
     AND (e.doc IS NULL OR e.stale=1 OR e.model!=?2) AND COALESCE(s.time,0)<=?3
     LIMIT 1";

const FILE_TITLE: &str =
    "replace(COALESCE((SELECT name FROM file_words WHERE rowid=f.rowid),f.name),char(29),' · ')";
const EMBEDDABLE: &str =
    "(f.status IN ('ready','partial') OR (n.kind='file' AND f.status!='pending'))";

const NEXT_FILE: &str = "SELECT f.doc,f.file,{FILE_TITLE},COALESCE((SELECT body FROM file_words WHERE rowid=f.rowid),''),e.digest
     FROM page_files f JOIN notes n ON n.id=f.doc
     LEFT JOIN embedded e ON e.doc=f.doc AND e.file=f.file
     WHERE n.space=?1 AND n.archived=0 AND {EMBEDDABLE}
     AND (e.doc IS NULL OR e.stale=1 OR e.model!=?2)
     LIMIT 1";

const VECTORS: &str = "SELECT p.rowid,p.doc||'/'||p.file,p.vector FROM passages p
     JOIN embedded e ON e.doc=p.doc AND e.file=p.file JOIN notes n ON n.id=p.doc
     WHERE n.space=?1 AND n.archived=0 AND n.kind IN ('page','row','database','file') AND e.model=?2
     AND (?3 IS NULL OR n.parent=?3)
     AND (p.file='' OR EXISTS(SELECT 1 FROM page_files f WHERE f.doc=p.doc AND f.file=p.file AND {EMBEDDABLE}))";

const FOUND: &str = "SELECT p.doc,NULLIF(p.file,''),COALESCE(f.name,''),CASE WHEN p.file='' THEN 0 ELSE p.start END,
     CASE WHEN e.stale=0 THEN p.text ELSE '' END,
     COALESCE(length(substr(w.body,1,p.start))-length(replace(substr(w.body,1,p.start),char(12),'')),0)
     FROM passages p JOIN embedded e ON e.doc=p.doc AND e.file=p.file
     LEFT JOIN page_files f ON f.doc=p.doc AND f.file=p.file
     LEFT JOIN file_words w ON w.rowid=f.rowid WHERE p.rowid=?1";

const PAGE_NOW: &str = "SELECT title,body FROM notes WHERE id=?1";

const FILE_NOW: &str =
    "SELECT {FILE_TITLE},COALESCE((SELECT body FROM file_words WHERE rowid=f.rowid),'')
     FROM page_files f WHERE f.doc=?1 AND f.file=?2";

const SOURCES: &str = "SELECT
     (SELECT count(*) FROM notes n WHERE n.space=?1 AND n.archived=0 AND n.kind IN ('page','row','database'))
     + (SELECT count(*) FROM page_files f JOIN notes n ON n.id=f.doc
        WHERE n.space=?1 AND n.archived=0 AND {EMBEDDABLE})";

const CURRENT: &str = "SELECT count(*) FROM embedded e JOIN notes n ON n.id=e.doc
     WHERE n.space=?1 AND n.archived=0 AND e.stale=0 AND e.model=?2
     AND ((e.file='' AND n.kind IN ('page','row','database'))
       OR (e.file!='' AND EXISTS(SELECT 1 FROM page_files f WHERE f.doc=e.doc AND f.file=e.file AND {EMBEDDABLE})))";

fn sql(template: &str) -> String {
    template
        .replace("{FILE_TITLE}", FILE_TITLE)
        .replace("{EMBEDDABLE}", EMBEDDABLE)
}

const STORED: &str = "SELECT count(*) FROM passages p JOIN notes n ON n.id=p.doc
     WHERE n.space=?1 AND n.archived=0";

const ORPHANS: &str = "DELETE FROM embedded WHERE file!=''
     AND NOT EXISTS(SELECT 1 FROM page_files f WHERE f.doc=embedded.doc AND f.file=embedded.file)";

pub struct PassageSource {
    pub doc: Uuid,
    pub file: Option<Uuid>,
    pub title: String,
    pub text: String,
    pub digest: Option<String>,
}

pub struct EmbeddedPassage {
    pub start: u32,
    pub text: String,
    pub vector: Vec<u8>,
}

pub struct PassageProgress {
    pub done: u32,
    pub total: u32,
    pub passages: u32,
}

pub struct PassageVector {
    pub id: i64,
    pub source: String,
    pub vector: Vec<u8>,
}

fn file_key(source: &PassageSource) -> String {
    source
        .file
        .map_or(PAGE_FILE.into(), |file| file.to_string())
}

fn snippet(text: &str) -> String {
    tidy(&text.chars().take(SNIPPET_CHARS).collect::<String>())
}

fn lead(text: &str) -> String {
    let line = text.lines().next().unwrap_or_default();

    line.trim().chars().take(MATCHED_CHARS).collect()
}

fn current_text(
    db: &Connection,
    source: &PassageSource,
) -> Result<Option<(String, String)>, Error> {
    let doc = source.doc.to_string();
    let found: rusqlite::Result<(String, String)> = match source.file {
        None => db.query_row(PAGE_NOW, [&doc], |r| {
            Ok((r.get(0)?, readable(&r.get::<_, String>(1)?)))
        }),
        Some(file) => db.query_row(&sql(FILE_NOW), params![doc, file.to_string()], |r| {
            Ok((r.get(0)?, r.get(1)?))
        }),
    };

    Ok(found.optional()?)
}

fn changed_since_read(db: &Connection, source: &PassageSource) -> Result<bool, Error> {
    let current = current_text(db, source)?;

    Ok(current.is_none_or(|(title, text)| title != source.title || text != source.text))
}

fn valid_record(model: &str, digest: &str, passages: &[EmbeddedPassage]) -> bool {
    !model.is_empty()
        && model.len() <= MAX_MODEL_BYTES
        && !digest.is_empty()
        && digest.len() <= MAX_DIGEST_BYTES
        && passages.len() <= MAX_PASSAGES
        && passages
            .iter()
            .all(|passage| passage.text.len() <= MAX_PASSAGE_BYTES && !passage.vector.is_empty())
}

impl Store {
    pub fn next_passage_source(
        &self,
        space: Uuid,
        model: &str,
        settled_before: i64,
    ) -> Result<Option<PassageSource>, Error> {
        let page = self
            .0
            .query_row(
                NEXT_PAGE,
                params![space.to_string(), model, settled_before],
                |r| {
                    Ok(PassageSource {
                        doc: uuid_col(r, 0)?,
                        file: None,
                        title: r.get(1)?,
                        text: readable(&r.get::<_, String>(2)?),
                        digest: r.get(3)?,
                    })
                },
            )
            .optional()?;

        if page.is_some() {
            return Ok(page);
        }

        Ok(self
            .0
            .query_row(&sql(NEXT_FILE), params![space.to_string(), model], |r| {
                Ok(PassageSource {
                    doc: uuid_col(r, 0)?,
                    file: Some(uuid_col(r, 1)?),
                    title: r.get(2)?,
                    text: r.get(3)?,
                    digest: r.get(4)?,
                })
            })
            .optional()?)
    }

    pub fn keep_passages(&self, source: &PassageSource, model: &str) -> Result<(), Error> {
        let stale = changed_since_read(&self.0, source)?;

        self.0.execute(
            "UPDATE embedded SET stale=?4,model=?3 WHERE doc=?1 AND file=?2",
            params![source.doc.to_string(), file_key(source), model, stale],
        )?;

        Ok(())
    }

    pub fn replace_passages(
        &mut self,
        source: &PassageSource,
        model: &str,
        digest: &str,
        passages: &[EmbeddedPassage],
    ) -> Result<(), Error> {
        if !valid_record(model, digest, passages) {
            return Err(Error::Invalid);
        }

        let doc = source.doc.to_string();
        let file = file_key(source);
        let tx = self.0.savepoint()?;
        let stale = changed_since_read(&tx, source)?;

        tx.execute(
            "DELETE FROM embedded WHERE doc=?1 AND file=?2",
            params![doc, file],
        )?;
        tx.execute(
            "INSERT INTO embedded(doc,file,model,digest,stale) SELECT ?1,?2,?3,?4,?5 WHERE EXISTS(SELECT 1 FROM notes WHERE id=?1)",
            params![doc, file, model, digest, stale],
        )?;

        if tx.changes() > 0 {
            for passage in passages {
                tx.execute(
                    "INSERT INTO passages VALUES(?1,?2,?3,?4,?5)",
                    params![doc, file, passage.start, passage.text, passage.vector],
                )?;
            }
        }

        tx.commit()?;

        Ok(())
    }

    pub fn drop_orphan_passages(&self) -> Result<(), Error> {
        self.0.execute(ORPHANS, [])?;

        Ok(())
    }

    pub fn clear_passages(&self) -> Result<(), Error> {
        self.0.execute("DELETE FROM embedded", [])?;

        Ok(())
    }

    pub fn clear_space_passages(&self, space: Uuid) -> Result<(), Error> {
        self.0.execute(
            "DELETE FROM embedded WHERE doc IN (SELECT id FROM notes WHERE space=?1)",
            [space.to_string()],
        )?;

        Ok(())
    }

    pub fn passage_progress(&self, space: Uuid, model: &str) -> Result<PassageProgress, Error> {
        let space = space.to_string();
        let total: u32 = self.0.query_row(&sql(SOURCES), [&space], |r| r.get(0))?;
        let done: u32 = self
            .0
            .query_row(&sql(CURRENT), params![space, model], |r| r.get(0))?;
        let passages: u32 = self.0.query_row(STORED, [&space], |r| r.get(0))?;

        Ok(PassageProgress {
            done: done.min(total),
            total,
            passages,
        })
    }

    pub fn passage_vectors(
        &self,
        space: Uuid,
        model: &str,
        parent: Option<Uuid>,
    ) -> Result<Vec<PassageVector>, Error> {
        Ok(self
            .0
            .prepare(&sql(VECTORS))?
            .query_map(
                params![space.to_string(), model, parent.map(|id| id.to_string())],
                |r| {
                    Ok(PassageVector {
                        id: r.get(0)?,
                        source: r.get(1)?,
                        vector: r.get(2)?,
                    })
                },
            )?
            .collect::<Result<_, _>>()?)
    }

    pub fn found_passage(&self, id: i64) -> Result<Option<SearchHit>, Error> {
        Ok(self
            .0
            .query_row(FOUND, [id], |r| {
                let text: String = r.get(4)?;

                Ok(SearchHit {
                    doc: uuid_col(r, 0)?,
                    file: r.get(1)?,
                    name: r.get(2)?,
                    offset: r.get(3)?,
                    snippet: snippet(&text),
                    page: r.get(5)?,
                    matched: lead(&text),
                })
            })
            .optional()?)
    }
}
