use super::is_drive_file;
use crate::notebook::vault::Vault;

use kladde_store::{DRIVE, Store};
use serde::Serialize;
use tauri::{AppHandle, State};
use uuid::Uuid;

const MAX_LINKED: usize = 50;
const NOT_A_FILE: &str = "Not a Drive file";

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct LinkedPage {
    id: Uuid,
    space: Uuid,
    title: String,
}

fn linked_page(store: &Store, source: Uuid) -> Option<LinkedPage> {
    let note = store.get(source).ok()??;
    let root = store.root_kind(note.space).ok()??;

    (root != DRIVE).then_some(LinkedPage {
        id: note.id,
        space: note.space,
        title: note.title,
    })
}

pub(super) fn linked_in(
    store: &Store,
    space: Uuid,
    doc: Uuid,
) -> Result<Vec<LinkedPage>, kladde_store::Error> {
    if !is_drive_file(store, space, doc)? {
        return Err(kladde_store::Error::Invalid);
    }

    Ok(store
        .backlinks(doc)?
        .into_iter()
        .filter_map(|source| linked_page(store, source))
        .take(MAX_LINKED)
        .collect())
}

#[tauri::command(async)]
pub fn drive_linked_in(
    app: AppHandle,
    vault: State<Vault>,
    space: Uuid,
    doc: Uuid,
) -> Result<Vec<LinkedPage>, String> {
    vault
        .access(&app, |store| linked_in(store, space, doc))
        .map_err(|_| NOT_A_FILE.into())
}

#[cfg(test)]
mod tests;
