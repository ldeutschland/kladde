use crate::notebook::vault::Vault;
use kladde_store::{DRIVE, DriveFilter, DriveHit};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, State};
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SearchFilter {
    #[serde(default)]
    folder: Option<Uuid>,
    #[serde(default)]
    families: Vec<String>,
    #[serde(default)]
    since: Option<i64>,
    #[serde(default)]
    min: Option<u64>,
    #[serde(default)]
    max: Option<u64>,
}

#[derive(Serialize)]
pub struct DriveResults {
    hits: Vec<DriveHit>,
    pending: u32,
}

impl From<SearchFilter> for DriveFilter {
    fn from(filter: SearchFilter) -> Self {
        Self {
            folder: filter.folder,
            families: filter.families,
            since: filter.since,
            min: filter.min,
            max: filter.max,
        }
    }
}

#[tauri::command(async)]
pub fn drive_search(
    app: AppHandle,
    vault: State<Vault>,
    space: Uuid,
    query: String,
    filter: SearchFilter,
    offset: u32,
) -> Result<DriveResults, String> {
    let filter = DriveFilter::from(filter);

    vault.access(&app, |store| {
        if store.root_kind(space)?.as_deref() != Some(DRIVE) {
            return Err(kladde_store::Error::Invalid);
        }

        Ok(DriveResults {
            hits: store.search_drive(space, &query, &filter, offset)?,
            pending: store.pending_attachments(space)?,
        })
    })
}
