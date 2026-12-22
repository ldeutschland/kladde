use crate::{
    attachments::{
        encrypted_files::{FILE_PART_BYTES, store_new},
        file_reading::{FileReadError, local_revision_bytes, part_bytes, parts_of},
        search_index, text_and_previews,
    },
    notebook::vault::Vault,
    sync::{
        live_watch,
        stored_account::{confirmed_access, known_remote_spaces},
    },
};

use kladde_store::{AttachmentJob, DRIVE, DerivedBlob, FILE, Store, file_state};
use serde::Serialize;
use std::collections::BTreeSet;
use tauri::{
    AppHandle, Manager, State,
    ipc::{InvokeBody, Request},
};

use uuid::Uuid;
use zeroize::Zeroizing;

const SPACE_HEADER: &str = "kladde-space";
const DOC_HEADER: &str = "kladde-doc";
const NOT_A_FILE: &str = "Not a Drive file";
const INVALID_PART: &str = "Invalid file part";
const UNAVAILABLE: &str = "Drive unavailable";
const MAX_THUMBNAIL_PARTS: usize = 8;

type Thumbnail = Option<(usize, String)>;

#[derive(Serialize)]
pub struct DriveStatus {
    pub(crate) local: Option<Uuid>,
    stray: Vec<Uuid>,
    pub(crate) off: bool,
}

#[derive(Serialize)]
pub struct Adoption {
    drive: Uuid,
    moved: Vec<Uuid>,
}

fn remote_spaces(app: &AppHandle, vault: &Vault) -> BTreeSet<Uuid> {
    let Ok(Some(access)) = confirmed_access(vault, app) else {
        return BTreeSet::new();
    };

    known_remote_spaces(vault, app, &access).unwrap_or_default()
}

pub(super) fn choose(drives: &BTreeSet<Uuid>, remote: &BTreeSet<Uuid>) -> DriveStatus {
    let local = drives
        .iter()
        .find(|id| remote.contains(id))
        .or_else(|| drives.first())
        .copied();
    let stray = drives
        .iter()
        .filter(|id| Some(**id) != local && !remote.contains(id))
        .copied()
        .collect();

    DriveStatus {
        local,
        stray,
        off: false,
    }
}

pub(crate) fn status(app: &AppHandle, vault: &Vault) -> Result<DriveStatus, String> {
    let roots = vault.access(app, |store| store.roots())?;
    let drives = roots
        .into_iter()
        .filter(|(_, _, kind)| kind == DRIVE)
        .map(|(id, _, _)| id)
        .collect();

    let off = vault
        .access(app, |store| switch::switched_off(store))?
        .is_some();

    Ok(DriveStatus {
        off,
        ..choose(&drives, &remote_spaces(app, vault))
    })
}

pub fn local_drive(app: &AppHandle, vault: &Vault) -> Option<Uuid> {
    status(app, vault).ok().filter(|found| !found.off)?.local
}

#[tauri::command(async)]
pub fn drive_status(app: AppHandle, vault: State<Vault>) -> Result<DriveStatus, String> {
    status(&app, &vault)
}

#[tauri::command(async)]
pub fn adopt_drives(app: AppHandle, vault: State<Vault>) -> Result<Option<Adoption>, String> {
    let DriveStatus { local, stray, .. } = status(&app, &vault)?;
    let Some(drive) = local else {
        return Ok(None);
    };

    let mut moved = Vec::new();
    let mut refused = None;

    for from in stray {
        match vault.access(&app, |store| store.adopt_drive(from, drive)) {
            Ok(adopted) => moved.extend(adopted),
            Err(problem) => refused = Some(problem),
        }
    }

    finder::recheck();
    search_index::wake();
    live_watch::wake(&app);
    crate::sync::drive_sync::wake();

    match refused {
        Some(problem) if moved.is_empty() => Err(problem),
        _ => Ok(Some(Adoption { drive, moved })),
    }
}

fn header_id(request: &Request<'_>, name: &str) -> Result<Uuid, String> {
    let id: Uuid = request
        .headers()
        .get(name)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse().ok())
        .ok_or(INVALID_PART)?;

    if id.get_version_num() != 4 {
        return Err(INVALID_PART.into());
    }

    Ok(id)
}

fn part_body(request: &Request<'_>) -> Result<Zeroizing<Vec<u8>>, String> {
    let InvokeBody::Raw(bytes) = request.body() else {
        return Err(INVALID_PART.into());
    };

    if bytes.len() > FILE_PART_BYTES {
        return Err(INVALID_PART.into());
    }

    Ok(Zeroizing::new(bytes.clone()))
}

fn is_drive_file(store: &Store, space: Uuid, doc: Uuid) -> Result<bool, kladde_store::Error> {
    let file = store
        .revision(doc)?
        .is_some_and(|(owner, kind, _)| owner == space && kind == FILE);

    Ok(file && store.root_kind(space)?.as_deref() == Some(DRIVE))
}

pub(super) fn may_copy(
    store: &Store,
    space: Uuid,
    from: Uuid,
    to: Uuid,
) -> Result<bool, kladde_store::Error> {
    Ok(from != to && is_drive_file(store, space, from)? && is_drive_file(store, space, to)?)
}

fn add_part(app: &AppHandle, space: Uuid, doc: Uuid, bytes: &[u8]) -> Result<Uuid, String> {
    let vault = app.state::<Vault>();

    if !vault.access(app, |store| is_drive_file(store, space, doc))? {
        return Err(NOT_A_FILE.into());
    }

    store_new(app, &vault, space, doc, bytes)
}

#[tauri::command]
pub async fn drive_add_part(app: AppHandle, request: Request<'_>) -> Result<Uuid, String> {
    let space = header_id(&request, SPACE_HEADER)?;
    let doc = header_id(&request, DOC_HEADER)?;
    let bytes = part_body(&request)?;

    tauri::async_runtime::spawn_blocking(move || add_part(&app, space, doc, &bytes))
        .await
        .map_err(|_| UNAVAILABLE)?
}

fn checked_file(app: &AppHandle, vault: &Vault, space: Uuid, doc: Uuid) -> Result<(), String> {
    if vault.read(app, |store| is_drive_file(store, space, doc))? {
        return Ok(());
    }

    Err(NOT_A_FILE.into())
}

pub(super) fn small_enough_for_thumbnail(parts: usize) -> bool {
    parts <= MAX_THUMBNAIL_PARTS
}

fn revision_name(store: &Store, doc: Uuid, file: Uuid) -> Result<String, kladde_store::Error> {
    let Some(note) = store.get(doc)? else {
        return Ok(String::new());
    };

    let mut revisions = file_state(&note.data)?.revisions.into_iter();

    Ok(revisions
        .find(|revision| revision.id == file)
        .map(|revision| revision.name)
        .unwrap_or_default())
}

fn complete_later(app: &AppHandle, space: Uuid, doc: Uuid, file: Uuid, card: DerivedBlob) {
    let app = app.clone();

    tauri::async_runtime::spawn(async move {
        let vault = app.state::<Vault>();
        let named = vault.read(&app, |store| revision_name(store, doc, file));
        let job = AttachmentJob {
            space,
            doc,
            file,
            name: named.unwrap_or_default(),
        };

        derive::complete_thumbnail(&app, &vault, job, card).await;
    });
}

#[tauri::command]
pub async fn drive_thumbnail(
    app: AppHandle,
    vault: State<'_, Vault>,
    space: Uuid,
    doc: Uuid,
    file: Uuid,
) -> Result<Thumbnail, String> {
    use base64::{Engine, engine::general_purpose::STANDARD};

    checked_file(&app, &vault, space, doc)?;
    let derived = vault.read(&app, |store| store.derived_of(space, doc, file))?;

    if let Some(card) = derived.card {
        let thumb = derive::derived_thumbnail(&app, &vault, space, doc, card).await;

        if thumb.is_none() {
            complete_later(&app, space, doc, file, card);
        }

        return Ok(thumb.map(|jpeg| (1, STANDARD.encode(jpeg))));
    }

    let parts = parts_of(&app, &vault, space, doc, file).map_err(FileReadError::reason)?;

    if !small_enough_for_thumbnail(parts.len()) {
        return Ok(None);
    }

    let local = local_revision_bytes(&app, &vault, space, doc, &parts);
    let Some(bytes) = local.map_err(FileReadError::reason)? else {
        return Ok(None);
    };

    tauri::async_runtime::spawn_blocking(move || {
        text_and_previews::preview(&bytes, 0, text_and_previews::THUMBNAIL_EDGE)
    })
    .await
    .map_err(|_| UNAVAILABLE.into())
}

#[tauri::command]
pub async fn drive_copy_part(
    app: AppHandle,
    vault: State<'_, Vault>,
    space: Uuid,
    from: Uuid,
    to: Uuid,
    part: Uuid,
) -> Result<Uuid, String> {
    if !vault.access(&app, |store| may_copy(store, space, from, to))? {
        return Err(NOT_A_FILE.into());
    }

    let bytes = part_bytes(&app, &vault, space, from, part)
        .await
        .map_err(FileReadError::reason)?;

    if bytes.len() > FILE_PART_BYTES {
        return Err(INVALID_PART.into());
    }

    tauri::async_runtime::spawn_blocking(move || {
        let vault = app.state::<Vault>();

        store_new(&app, &vault, space, to, &bytes)
    })
    .await
    .map_err(|_| UNAVAILABLE)?
}

pub mod derive;
pub mod file_states;
pub mod finder;
pub mod folder_export;
pub mod import;
pub mod links;
pub mod offline;
pub mod quick_look;
pub mod reuse;
pub mod search;
pub mod shared_files;
pub mod storage;
pub mod switch;
pub mod versions;

#[cfg(test)]
mod tests;
