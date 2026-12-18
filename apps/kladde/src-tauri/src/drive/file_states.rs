use super::storage::drive_access;
use crate::{
    attachments::{part_files, uploads::upload_marker},
    notebook::vault::Vault,
};

use kladde_store::{DRIVE, Store};
use kladde_sync::account::Access;
use serde::{Deserialize, Serialize};
use std::path::Path;
use tauri::{AppHandle, Manager};
use uuid::Uuid;

const MAX_SHOWN: usize = 5_000;
const NOT_A_DRIVE: &str = "Not a Drive";
const UNAVAILABLE: &str = "Drive unavailable";

#[derive(Deserialize)]
pub struct Shown {
    doc: Uuid,
    revision: Uuid,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum FileState {
    Cloud,
    Waiting,
    Synced,
    Local,
}

pub(super) fn state_of(local: &[bool], uploaded: Option<&[bool]>) -> FileState {
    if !local.iter().all(|stored| *stored) {
        return FileState::Cloud;
    }

    match uploaded {
        None => FileState::Local,
        Some(sent) if sent.iter().all(|done| *done) => FileState::Synced,
        Some(_) => FileState::Waiting,
    }
}

fn file_state(
    store: &Store,
    dir: &Path,
    space: Uuid,
    shown: &Shown,
    access: Option<&Access>,
) -> Result<FileState, kladde_store::Error> {
    let parts = store
        .file_parts(space, shown.doc, shown.revision)?
        .unwrap_or_default();
    let mut local = Vec::with_capacity(parts.len());

    for id in &parts {
        local.push(store.has_part(space, *id)? && part_files::exists(dir, *id));
    }

    let Some(access) = access else {
        return Ok(state_of(&local, None));
    };

    let sent = upload_marker(access, "");
    let mut uploaded = Vec::with_capacity(parts.len() + 1);

    for id in &parts {
        uploaded.push(store.state(&format!("{sent}{id}"))?.is_some());
    }

    uploaded.push(!store.has_unsent_derived(shown.doc, &sent)?);

    Ok(state_of(&local, Some(&uploaded)))
}

fn states(app: &AppHandle, space: Uuid, files: &[Shown]) -> Result<Vec<(Uuid, FileState)>, String> {
    let vault = app.state::<Vault>();
    let dir = part_files::folder(app)?;
    let access = drive_access(app, &vault, space);

    vault.access(app, |store| {
        if store.root_kind(space)?.as_deref() != Some(DRIVE) {
            return Err(kladde_store::Error::Invalid);
        }

        Ok(files
            .iter()
            .filter_map(|shown| {
                let state = file_state(store, &dir, space, shown, access.as_ref()).ok()?;

                Some((shown.doc, state))
            })
            .collect())
    })
}

#[tauri::command]
pub async fn drive_file_states(
    app: AppHandle,
    space: Uuid,
    files: Vec<Shown>,
) -> Result<Vec<(Uuid, FileState)>, String> {
    if files.len() > MAX_SHOWN {
        return Err(NOT_A_DRIVE.into());
    }

    tauri::async_runtime::spawn_blocking(move || states(&app, space, &files))
        .await
        .map_err(|_| UNAVAILABLE)?
}
