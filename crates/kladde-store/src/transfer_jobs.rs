use crate::{Error, Store, uuid_col};
use rusqlite::{Connection, Row, params};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

pub const PINNED: u8 = 1;
pub const PREFETCH: u8 = 2;
const MAX_ERROR_CHARS: usize = 200;

const PLAN_DOWNLOAD: &str = "INSERT INTO transfer_jobs(doc,direction,revision,priority,size,state,error,attempts,retry_at,created)
 VALUES(?1,'down',?2,?3,?4,'queued',NULL,0,0,unixepoch())
 ON CONFLICT(doc,direction) DO UPDATE SET
  priority=excluded.priority,
  size=excluded.size,
  state=CASE WHEN transfer_jobs.revision IS excluded.revision OR transfer_jobs.state='paused' THEN transfer_jobs.state ELSE 'queued' END,
  error=CASE WHEN transfer_jobs.revision IS excluded.revision THEN transfer_jobs.error ELSE NULL END,
  attempts=CASE WHEN transfer_jobs.revision IS excluded.revision THEN transfer_jobs.attempts ELSE 0 END,
  retry_at=CASE WHEN transfer_jobs.revision IS excluded.revision THEN transfer_jobs.retry_at ELSE 0 END,
  revision=excluded.revision";
const DRIVE_FILES: &str = "SELECT n.id FROM notes n CROSS JOIN notes r ON r.id=n.space WHERE n.space=?1 AND n.kind='file' AND r.kind='drive'";
const PLANNED_DOWNLOADS: &str = "SELECT j.doc,j.revision,j.priority,j.size FROM transfer_jobs j JOIN notes n ON n.id=j.doc WHERE j.direction='down' AND n.space=?1";
const DROP_DOWNLOAD: &str = "DELETE FROM transfer_jobs WHERE doc=?1 AND direction='down'";
const NEXT_DOWNLOADS: &str = "SELECT j.doc,n.space,j.direction,j.revision,j.priority,j.state,j.error,j.attempts,j.retry_at,j.size
 FROM transfer_jobs j JOIN notes n ON n.id=j.doc
 WHERE j.direction='down' AND j.state='queued' AND j.retry_at<=?1 AND j.size<=?3
 ORDER BY j.priority,j.created,j.rowid LIMIT ?2";
const ALL_JOBS: &str = "SELECT j.doc,n.space,j.direction,j.revision,j.priority,j.state,j.error,j.attempts,j.retry_at,j.size
 FROM transfer_jobs j JOIN notes n ON n.id=j.doc
 WHERE j.state!='cancelled' ORDER BY j.direction,j.priority,j.created,j.rowid";
const PAUSE_DOWNLOAD: &str = "UPDATE transfer_jobs SET state='paused' WHERE doc=?1 AND direction='down' AND state IN ('queued','failed')";
const RESUME_DOWNLOAD: &str = "UPDATE transfer_jobs SET state='queued',retry_at=0 WHERE doc=?1 AND direction='down' AND state='paused'";
const RETRY_DOWNLOAD: &str = "UPDATE transfer_jobs SET state='queued',error=NULL,attempts=0,retry_at=0 WHERE doc=?1 AND direction='down' AND state='failed'";
const RETRY_DEFERRED: &str = "UPDATE transfer_jobs SET attempts=0,retry_at=0 WHERE direction='down' AND state='queued' AND retry_at>0";
const CANCEL_DOWNLOAD: &str =
    "UPDATE transfer_jobs SET state='cancelled' WHERE doc=?1 AND direction='down'";
const CANCEL_DOWNLOADS: &str = "UPDATE transfer_jobs SET state='cancelled' WHERE direction='down' AND state!='cancelled' RETURNING doc";
const DEFER_DOWNLOAD: &str = "UPDATE transfer_jobs SET attempts=attempts+1,retry_at=?2 WHERE doc=?1 AND direction='down' AND state='queued'";
const FAIL_DOWNLOAD: &str = "UPDATE transfer_jobs SET state='failed',error=?2,attempts=attempts+1 WHERE doc=?1 AND direction='down' AND state='queued'";
const FINISH_DOWNLOAD: &str =
    "DELETE FROM transfer_jobs WHERE doc=?1 AND direction='down' AND revision IS ?2";
const DOWNLOAD_QUEUED: &str = "SELECT exists(SELECT 1 FROM transfer_jobs WHERE doc=?1 AND direction='down' AND state='queued')";
const NEXT_RETRY: &str = "SELECT min(retry_at) FROM transfer_jobs WHERE direction='down' AND state='queued' AND retry_at>?1";
const CLEAR_CANCELLED: &str =
    "DELETE FROM transfer_jobs WHERE doc=?1 AND direction='down' AND state='cancelled'";
const MARK_UPLOAD: &str = "INSERT INTO transfer_jobs(doc,direction,revision,priority,size,state,error,attempts,retry_at,created)
 SELECT ?1,'up',NULL,1,COALESCE((SELECT size FROM drive_meta WHERE doc=?1),0),?2,?3,0,0,unixepoch() WHERE exists(SELECT 1 FROM notes n JOIN notes r ON r.id=n.space AND r.kind='drive' WHERE n.id=?1 AND n.kind='file')
 ON CONFLICT(doc,direction) DO UPDATE SET
  state=CASE WHEN transfer_jobs.state='paused' THEN 'paused' ELSE excluded.state END,
  error=excluded.error";
const CLEAR_UPLOAD: &str = "DELETE FROM transfer_jobs WHERE doc=?1 AND direction='up' AND state=?2";
const STOPPED_UPLOADS: &str = "SELECT j.doc FROM transfer_jobs j JOIN notes n ON n.id=j.doc WHERE j.direction='up' AND j.state IN ('paused','failed') AND n.space=?1";
const UPLOAD_STOPPED: &str = "SELECT exists(SELECT 1 FROM transfer_jobs WHERE doc=?1 AND direction='up' AND state IN ('paused','failed'))";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Direction {
    Up,
    Down,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum JobState {
    Queued,
    Paused,
    Failed,
    Cancelled,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Wanted {
    pub doc: Uuid,
    pub revision: Uuid,
    pub priority: u8,
    pub size: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct TransferJob {
    pub doc: Uuid,
    pub space: Uuid,
    pub direction: Direction,
    pub revision: Option<Uuid>,
    pub priority: u8,
    pub state: JobState,
    pub error: Option<String>,
    pub attempts: u32,
    pub retry_at: i64,
    pub size: u64,
}

fn direction_of(text: &str) -> rusqlite::Result<Direction> {
    match text {
        "up" => Ok(Direction::Up),
        "down" => Ok(Direction::Down),
        _ => Err(rusqlite::Error::InvalidQuery),
    }
}

fn state_of(text: &str) -> rusqlite::Result<JobState> {
    match text {
        "queued" => Ok(JobState::Queued),
        "paused" => Ok(JobState::Paused),
        "failed" => Ok(JobState::Failed),
        "cancelled" => Ok(JobState::Cancelled),
        _ => Err(rusqlite::Error::InvalidQuery),
    }
}

fn job_of(r: &Row<'_>) -> rusqlite::Result<TransferJob> {
    let revision: Option<String> = r.get(3)?;

    Ok(TransferJob {
        doc: uuid_col(r, 0)?,
        space: uuid_col(r, 1)?,
        direction: direction_of(&r.get::<_, String>(2)?)?,
        revision: revision
            .map(|id| id.parse().map_err(|_| rusqlite::Error::InvalidQuery))
            .transpose()?,
        priority: r.get(4)?,
        state: state_of(&r.get::<_, String>(5)?)?,
        error: r.get(6)?,
        attempts: r.get(7)?,
        retry_at: r.get(8)?,
        size: u64::try_from(r.get::<_, i64>(9)?).unwrap_or(0),
    })
}

fn state_name(state: JobState) -> &'static str {
    match state {
        JobState::Queued => "queued",
        JobState::Paused => "paused",
        JobState::Failed => "failed",
        JobState::Cancelled => "cancelled",
    }
}

fn short(error: &str) -> String {
    error.chars().take(MAX_ERROR_CHARS).collect()
}

fn stored_size(size: u64) -> i64 {
    i64::try_from(size).unwrap_or(i64::MAX)
}

fn valid_priority(priority: u8) -> bool {
    priority == PINNED || priority == PREFETCH
}

type Planned = BTreeMap<String, (Option<String>, i64, i64)>;

fn planned_downloads(tx: &Connection, space: Uuid) -> Result<Planned, Error> {
    let mut statement = tx.prepare(PLANNED_DOWNLOADS)?;
    let rows = statement.query_map([space.to_string()], |r| {
        Ok((r.get(0)?, (r.get(1)?, r.get(2)?, r.get(3)?)))
    })?;

    Ok(rows.collect::<Result<_, _>>()?)
}

fn drive_files(tx: &Connection, space: Uuid) -> Result<BTreeSet<String>, Error> {
    Ok(tx
        .prepare(DRIVE_FILES)?
        .query_map([space.to_string()], |r| r.get(0))?
        .collect::<Result<_, _>>()?)
}

fn already_planned(planned: &Planned, wanted: &Wanted) -> bool {
    let same = |(revision, priority, size): &(Option<String>, i64, i64)| {
        revision.as_deref() == Some(wanted.revision.to_string().as_str())
            && *priority == i64::from(wanted.priority)
            && *size == stored_size(wanted.size)
    };

    planned.get(&wanted.doc.to_string()).is_some_and(same)
}

impl Store {
    pub fn plan_downloads(&mut self, space: Uuid, wanted: &[Wanted]) -> Result<(), Error> {
        if !wanted.iter().all(|w| valid_priority(w.priority)) {
            return Err(Error::Invalid);
        }

        let tx = self.0.transaction()?;
        let keep: BTreeSet<String> = wanted.iter().map(|w| w.doc.to_string()).collect();
        let planned = planned_downloads(&tx, space)?;
        let files = drive_files(&tx, space)?;

        for doc in planned.keys().filter(|doc| !keep.contains(*doc)) {
            tx.prepare_cached(DROP_DOWNLOAD)?.execute([doc])?;
        }

        let fresh = wanted
            .iter()
            .filter(|w| files.contains(&w.doc.to_string()) && !already_planned(&planned, w));

        for w in fresh {
            let ids = params![
                w.doc.to_string(),
                w.revision.to_string(),
                w.priority,
                stored_size(w.size)
            ];

            tx.prepare_cached(PLAN_DOWNLOAD)?.execute(ids)?;
        }

        tx.commit()?;

        Ok(())
    }

    pub fn next_download_retry(&self, now: i64) -> Result<Option<i64>, Error> {
        Ok(self.0.query_row(NEXT_RETRY, [now], |r| r.get(0))?)
    }

    pub fn next_downloads(
        &self,
        now: i64,
        limit: usize,
        busy: &BTreeSet<Uuid>,
        max_size: u64,
    ) -> Result<Vec<TransferJob>, Error> {
        let fetched = (limit + busy.len()) as i64;
        let largest = stored_size(max_size);
        let jobs: Vec<TransferJob> = self
            .0
            .prepare(NEXT_DOWNLOADS)?
            .query_map(params![now, fetched, largest], job_of)?
            .collect::<Result<_, _>>()?;

        Ok(jobs
            .into_iter()
            .filter(|job| !busy.contains(&job.doc))
            .take(limit)
            .collect())
    }

    pub fn transfer_jobs(&self) -> Result<Vec<TransferJob>, Error> {
        Ok(self
            .0
            .prepare(ALL_JOBS)?
            .query_map([], job_of)?
            .collect::<Result<_, _>>()?)
    }

    pub fn pause_transfer(&self, doc: Uuid, direction: Direction) -> Result<bool, Error> {
        let changed = match direction {
            Direction::Down => self.0.execute(PAUSE_DOWNLOAD, [doc.to_string()])?,
            Direction::Up => self.mark_upload(doc, JobState::Paused, None)?,
        };

        Ok(changed == 1)
    }

    pub fn resume_transfer(&self, doc: Uuid, direction: Direction) -> Result<bool, Error> {
        let changed = match direction {
            Direction::Down => self.0.execute(RESUME_DOWNLOAD, [doc.to_string()])?,
            Direction::Up => self.clear_upload(doc, JobState::Paused)?,
        };

        Ok(changed == 1)
    }

    pub fn retry_transfer(&self, doc: Uuid, direction: Direction) -> Result<bool, Error> {
        let changed = match direction {
            Direction::Down => self.0.execute(RETRY_DOWNLOAD, [doc.to_string()])?,
            Direction::Up => self.clear_upload(doc, JobState::Failed)?,
        };

        Ok(changed == 1)
    }

    pub fn retry_deferred_downloads(&self) -> Result<(), Error> {
        self.0.execute(RETRY_DEFERRED, [])?;

        Ok(())
    }

    pub fn download_queued(&self, doc: Uuid) -> Result<bool, Error> {
        Ok(self
            .0
            .query_row(DOWNLOAD_QUEUED, [doc.to_string()], |r| r.get(0))?)
    }

    pub fn cancel_download(&self, doc: Uuid) -> Result<bool, Error> {
        Ok(self.0.execute(CANCEL_DOWNLOAD, [doc.to_string()])? == 1)
    }

    pub fn cancel_downloads(&self) -> Result<Vec<Uuid>, Error> {
        Ok(self
            .0
            .prepare(CANCEL_DOWNLOADS)?
            .query_map([], |r| uuid_col(r, 0))?
            .collect::<Result<_, _>>()?)
    }

    pub fn defer_download(&self, doc: Uuid, retry_at: i64) -> Result<(), Error> {
        self.0
            .execute(DEFER_DOWNLOAD, params![doc.to_string(), retry_at])?;

        Ok(())
    }

    pub fn fail_transfer(&self, doc: Uuid, direction: Direction, error: &str) -> Result<(), Error> {
        match direction {
            Direction::Down => {
                self.0
                    .execute(FAIL_DOWNLOAD, params![doc.to_string(), short(error)])?;
            }
            Direction::Up => {
                self.mark_upload(doc, JobState::Failed, Some(error))?;
            }
        }

        Ok(())
    }

    pub fn finish_download(&self, doc: Uuid, revision: Uuid) -> Result<(), Error> {
        self.0.execute(
            FINISH_DOWNLOAD,
            params![doc.to_string(), revision.to_string()],
        )?;

        Ok(())
    }

    pub fn finish_upload(&self, doc: Uuid) -> Result<(), Error> {
        self.clear_upload(doc, JobState::Failed)?;

        Ok(())
    }

    pub fn clear_cancelled(&self, docs: &[Uuid]) -> Result<(), Error> {
        for doc in docs {
            self.0.execute(CLEAR_CANCELLED, [doc.to_string()])?;
        }

        Ok(())
    }

    pub fn upload_stopped(&self, doc: Uuid) -> Result<bool, Error> {
        Ok(self
            .0
            .query_row(UPLOAD_STOPPED, [doc.to_string()], |r| r.get(0))?)
    }

    pub fn stopped_uploads(&self, space: Uuid) -> Result<BTreeSet<Uuid>, Error> {
        Ok(self
            .0
            .prepare(STOPPED_UPLOADS)?
            .query_map([space.to_string()], |r| uuid_col(r, 0))?
            .collect::<Result<_, _>>()?)
    }

    fn mark_upload(&self, doc: Uuid, state: JobState, error: Option<&str>) -> Result<usize, Error> {
        let marked = params![doc.to_string(), state_name(state), error.map(short)];

        Ok(self.0.execute(MARK_UPLOAD, marked)?)
    }

    fn clear_upload(&self, doc: Uuid, state: JobState) -> Result<usize, Error> {
        let cleared = params![doc.to_string(), state_name(state)];

        Ok(self.0.execute(CLEAR_UPLOAD, cleared)?)
    }
}
