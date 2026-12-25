use super::storage::drive_access;
use crate::{
    attachments::{part_files, uploads::upload_marker},
    notebook::vault::Vault,
};

use kladde_store::{DRIVE, Store, file_state};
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

fn shown_state(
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

fn is_unsent_new_file(
    store: &Store,
    doc: Uuid,
    access: Option<&Access>,
) -> Result<bool, kladde_store::Error> {
    let (Some(access), Some(note)) = (access, store.get(doc)?) else {
        return Ok(false);
    };

    let revisions = file_state(&note.data)?.revisions;
    let [only] = revisions.as_slice() else {
        return Ok(false);
    };

    let sent = upload_marker(access, "");

    for id in &only.parts {
        if store.state(&format!("{sent}{id}"))?.is_none() {
            return Ok(true);
        }
    }

    Ok(false)
}

fn states(
    app: &AppHandle,
    space: Uuid,
    files: &[Shown],
    only_new: bool,
) -> Result<Vec<(Uuid, FileState)>, String> {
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
                let state = shown_state(store, &dir, space, shown, access.as_ref()).ok()?;
                let wanted = !only_new
                    || state == FileState::Waiting
                        && is_unsent_new_file(store, shown.doc, access.as_ref()).ok()?;

                wanted.then_some((shown.doc, state))
            })
            .collect())
    })
}

#[tauri::command]
pub async fn drive_file_states(
    app: AppHandle,
    space: Uuid,
    files: Vec<Shown>,
    only_new: Option<bool>,
) -> Result<Vec<(Uuid, FileState)>, String> {
    if files.len() > MAX_SHOWN {
        return Err(NOT_A_DRIVE.into());
    }

    tauri::async_runtime::spawn_blocking(move || {
        states(&app, space, &files, only_new == Some(true))
    })
    .await
    .map_err(|_| UNAVAILABLE)?
}
