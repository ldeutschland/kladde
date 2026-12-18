use crate::{attachments::search_index, notebook::vault::Vault, sync::drive_sync};
use kladde_store::{Note, Store};
use std::collections::BTreeSet;
use tauri::{AppHandle, State};
use uuid::Uuid;

const MAX_ERASED_LOOKUP: usize = 16;
const MAX_FORGOTTEN: usize = 256;
const TOO_MANY_NOTES: &str = "Too many notes to check";

#[tauri::command(async)]
pub fn spaces(app: AppHandle, vault: State<Vault>) -> Result<Vec<(Uuid, String)>, String> {
    vault.read(&app, |store| store.spaces())
}

#[tauri::command(async)]
pub fn load(app: AppHandle, vault: State<Vault>, id: Uuid) -> Result<Option<Note>, String> {
    vault.read(&app, |store| store.get(id))
}

#[tauri::command(async)]
pub fn load_manifest(
    app: AppHandle,
    vault: State<Vault>,
    id: Uuid,
    kind: Option<String>,
) -> Result<tauri::ipc::Response, String> {
    let kind = kind.as_deref().unwrap_or(kladde_store::NOTEBOOK);
    let note = root_note(&app, &vault, id, kind)?;

    search_index::wake();
    crate::local_ai::semantic::wake();

    Ok(with_revision_prefix(note.rev, &note.data))
}

fn root_note(app: &AppHandle, vault: &Vault, id: Uuid, kind: &str) -> Result<Note, String> {
    let note = vault
        .read(app, |store| store.get(id))?
        .ok_or("Unknown notebook")?;

    if !kladde_store::is_root(kind) || note.kind != kind || note.space != id {
        return Err("Invalid notebook".into());
    }

    Ok(note)
}

const OPENED_SPACE: &str = "opened";

#[tauri::command(async)]
pub fn opened_space(app: AppHandle, vault: State<Vault>) -> Result<Option<Uuid>, String> {
    let stored = vault.read(&app, |store| store.state(OPENED_SPACE))?;

    Ok(stored.and_then(|bytes| Uuid::from_slice(&bytes).ok()))
}

#[tauri::command(async)]
pub fn remember_space(app: AppHandle, vault: State<Vault>, id: Uuid) -> Result<(), String> {
    root_note(&app, &vault, id, kladde_store::NOTEBOOK)?;

    vault.access(&app, |store| store.set_state(OPENED_SPACE, id.as_bytes()))
}

fn with_revision_prefix(rev: i64, data: &[u8]) -> tauri::ipc::Response {
    let mut bytes = Vec::with_capacity(data.len() + 8);

    bytes.extend_from_slice(&rev.to_le_bytes());
    bytes.extend_from_slice(data);

    tauri::ipc::Response::new(bytes)
}

#[tauri::command(async)]
pub fn load_state(
    app: AppHandle,
    vault: State<Vault>,
    id: Uuid,
    space: Uuid,
    kind: String,
    after: i64,
) -> Result<tauri::ipc::Response, String> {
    let found = vault.read(&app, |store| {
        let Some((owner, stored, rev)) = store.revision(id)? else {
            return Ok(None);
        };

        if owner != space || stored != kind {
            return Ok(None);
        }

        if rev <= after {
            return Ok(Some((rev, None)));
        }

        Ok(store.get(id)?.map(|note| (note.rev, Some(note.data))))
    })?;

    Ok(match found {
        None => tauri::ipc::Response::new(Vec::new()),
        Some((rev, data)) => with_revision_prefix(rev, data.as_deref().unwrap_or_default()),
    })
}

#[tauri::command(async)]
pub fn save(app: AppHandle, vault: State<Vault>, notes: Vec<Note>) -> Result<(), String> {
    vault.access(&app, |store| store.save(&notes, false))?;
    search_index::wake();

    for note in &notes {
        drive_sync::changed_locally(note.space);
        crate::drive::finder::changed(note.space);
    }

    Ok(())
}

#[tauri::command(async)]
pub fn search(
    app: AppHandle,
    vault: State<Vault>,
    space: Uuid,
    query: String,
) -> Result<Vec<Uuid>, String> {
    vault.read(&app, |store| store.search(space, &query))
}

#[tauri::command(async)]
pub fn backlinks(app: AppHandle, vault: State<Vault>, id: Uuid) -> Result<Vec<Uuid>, String> {
    vault.read(&app, |store| store.backlinks(id))
}

#[tauri::command(async)]
pub fn forget(app: AppHandle, vault: State<Vault>, id: Uuid) -> Result<(), String> {
    let space = vault.access(&app, |store| {
        let space = space_of(store, id)?;

        store.forget(id)?;
        store.checkpoint()?;

        Ok(space)
    })?;

    announce_forgotten(space);

    Ok(())
}

fn space_of(store: &Store, id: Uuid) -> Result<Option<Uuid>, kladde_store::Error> {
    Ok(store.revision(id)?.map(|(space, _, _)| space))
}

fn announce_forgotten(spaces: impl IntoIterator<Item = Uuid>) {
    for space in spaces {
        drive_sync::changed_locally(space);
        crate::drive::finder::changed(space);
    }
}

fn forget_in_order(
    store: &mut Store,
    ids: &[Uuid],
) -> Result<(Vec<Uuid>, BTreeSet<Uuid>), kladde_store::Error> {
    let mut forgotten = Vec::new();
    let mut spaces = BTreeSet::new();

    for id in ids {
        let space = space_of(store, *id)?;

        if store.forget(*id).is_err() {
            break;
        }

        forgotten.push(*id);
        spaces.extend(space);
    }

    store.checkpoint()?;

    Ok((forgotten, spaces))
}

#[tauri::command(async)]
pub fn forget_notes(
    app: AppHandle,
    vault: State<Vault>,
    ids: Vec<Uuid>,
) -> Result<Vec<Uuid>, String> {
    if ids.len() > MAX_FORGOTTEN {
        return Err(TOO_MANY_NOTES.into());
    }

    let (forgotten, spaces) = vault.access(&app, |store| forget_in_order(store, &ids))?;

    announce_forgotten(spaces);

    Ok(forgotten)
}

#[tauri::command(async)]
pub fn erased_notes(
    app: AppHandle,
    vault: State<Vault>,
    ids: Vec<Uuid>,
) -> Result<Vec<Uuid>, String> {
    if ids.len() > MAX_ERASED_LOOKUP {
        return Err(TOO_MANY_NOTES.into());
    }

    vault.read(&app, |store| store.erased(&ids))
}
