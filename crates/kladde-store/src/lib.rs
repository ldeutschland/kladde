mod archive;
mod attachment_files;
mod backup;
mod database_rows;
mod deletions;
mod drive_adoption;
mod drive_current;
mod drive_derived;
mod drive_files;
mod drive_index;
mod drive_pins;
mod drive_pruning;
mod drive_search;
pub mod drive_text;
mod drive_tree;
mod drive_versions;
mod finder_use;
mod history;
mod listing;
mod local_parts;
mod merge;
mod notes;
mod opening;
mod outbox;
mod part_hashes;
mod parts;
mod passages;
mod places;
mod private_state;
mod readable;
mod restored_notes;
mod revert;
mod roots;
mod search;
mod shared_versions;
mod snapshot_check;
mod space_deletion;
mod transfer_jobs;

pub use archive::Archive;
pub use backup::{Bundle, Record};
pub use database_rows::{ROW_PAGE, RowChange, RowRecord};
pub use drive_files::{
    FileState, MAX_LISTED_PARTS, MAX_NAME_CHARS, MAX_REVISION_PARTS, MAX_REVISIONS, PART_BYTES,
    Revision, file_state, heads_of,
};

pub use drive_derived::{Derived, DerivedBlob, DerivedBlobs, DrivePlan, Role};
pub use drive_index::{MAX_LABEL_TEXT_BYTES, Recognized, family_code};
pub use drive_pins::MAX_PINNED_AT_ONCE;
pub use drive_pruning::{PRUNE_GRACE_SECONDS, PruneRun, Pruned, SWEEP_AGE_SECONDS};
pub use drive_search::{DriveFilter, DriveHit};
pub use drive_tree::DriveEntry;
pub use drive_versions::{
    DEFAULT_RETENTION, KEPT, Limits, ListedParts, MAX_KEPT_PARTS, MAX_KEPT_REVISIONS,
    RETENTION_DAYS, RETENTION_MAX, Retention, deletable, drop_orphans, prunable, prune_doc,
    retention_of,
};

pub use history::Version;
pub use local_parts::{CachedPart, PART_KEY_BYTES, PartKey};
pub use merge::{Incoming, wire_form};
pub use opening::use_rollback_journal;
pub use part_hashes::{Hash, Listing};
pub use parts::MAX_FILE_PARTS;
pub use passages::{EmbeddedPassage, PassageProgress, PassageSource, PassageVector};
pub use places::Place;
pub use roots::{DRIVE, FILE, FOLDER, NOTEBOOK, belongs_to_drive, is_root};
pub use search::{Attachment, AttachmentJob, ExtractedText, Passage, SearchHit};
pub use shared_versions::{SharedVersion, Shares};
pub use snapshot_check::{SnapshotContents, snapshot_contents, snapshot_parts, verify_snapshot};
pub use transfer_jobs::{Direction, JobState, PINNED, PREFETCH, TransferJob, Wanted};

#[cfg(feature = "fuzzing")]
pub mod fuzzing {
    pub fn readable(markdown: &str) -> String {
        crate::readable::readable(markdown)
    }

    pub fn excerpt(window: &str, lead: usize, cut_before: bool, cut_after: bool) -> String {
        crate::readable::excerpt(window, lead, cut_before, cut_after)
    }
}

use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use thiserror::Error;
use uuid::Uuid;

pub const MAX_BACKUP_BYTES: usize = 96 * 1024 * 1024;

#[derive(Debug, Error)]
pub enum Error {
    #[error("Invalid notebook data")]
    Invalid,
    #[error("Notebook was modified")]
    Conflict,
    #[error("Encrypted storage is unavailable")]
    Storage(#[from] rusqlite::Error),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Note {
    pub id: Uuid,
    pub space: Uuid,
    pub kind: String,
    pub title: String,
    pub body: String,
    pub parent: Option<Uuid>,
    pub archived: bool,
    pub props: String,
    pub links: Vec<Uuid>,
    pub data: Vec<u8>,
    pub rev: i64,
}

pub struct Store(Connection);

fn uuid_col(row: &rusqlite::Row<'_>, column: usize) -> rusqlite::Result<Uuid> {
    row.get::<_, String>(column)?
        .parse()
        .map_err(|_| rusqlite::Error::InvalidQuery)
}
