use super::is_drive_file;
use crate::{
    attachments::{
        downloads::unix_now,
        encrypted_files::{Reuse, content_hash, decrypt_local, local_in},
        part_files,
        uploads::{start_upload, verify_again},
    },
    notebook::vault::Vault,
};

use kladde_store::{ListedParts, Store};
use std::{cell::Cell, path::Path};
use tauri::{AppHandle, Manager};
use uuid::Uuid;

const HASH_CHARS: usize = 64;
const INVALID_HASH: &str = "Invalid hash";
const UNKNOWN_VERSION: &str = "Unknown version";
const UNAVAILABLE: &str = "Drive unavailable";

pub(super) fn valid_hash(hash: &str) -> bool {
    hash.len() == HASH_CHARS
        && hash
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

pub(super) fn holds_in(
    store: &Store,
    dir: &Path,
    (space, doc): (Uuid, Uuid),
    part: Uuid,
    hash: &str,
) -> bool {
    let Ok(Some(local)) = local_in(store, dir, space, part) else {
        return false;
    };

    decrypt_local(&local, doc, part).is_ok_and(|bytes| hex::encode(content_hash(&bytes)) == hash)
}

pub(super) fn reusable_in(
    store: &Store,
    dir: &Path,
    (space, doc): (Uuid, Uuid),
    part: Uuid,
    hash: &str,
) -> Result<bool, String> {
    if !valid_hash(hash) {
        return Err(INVALID_HASH.into());
    }

    let file = is_drive_file(store, space, doc).map_err(|e| e.to_string())?;

    Ok(file && holds_in(store, dir, (space, doc), part, hash))
}

fn holds(app: &AppHandle, vault: &Vault, space: Uuid, doc: Uuid, part: Uuid, hash: &str) -> bool {
    let Ok(dir) = part_files::folder(app) else {
        return false;
    };

    vault
        .with(app, |store| {
            Ok(holds_in(store, &dir, (space, doc), part, hash))
        })
        .unwrap_or(false)
}

pub(super) fn after_reuse(app: &AppHandle, vault: &Vault, space: Uuid, parts: &[Uuid]) {
    let _ = vault.access(app, |store| store.touch_parts(parts, unix_now()));

    verify_again(app, space);
    start_upload(app, space);
}

fn reuse_one(
    app: &AppHandle,
    space: Uuid,
    doc: Uuid,
    part: Uuid,
    hash: &str,
) -> Result<bool, String> {
    let vault = app.state::<Vault>();
    let dir = part_files::folder(app)?;
    let reusable = vault.with(app, |store| {
        reusable_in(store, &dir, (space, doc), part, hash)
    })?;

    if reusable {
        after_reuse(app, &vault, space, &[part]);
    }

    Ok(reusable)
}

#[tauri::command]
pub async fn drive_reuse_part(
    app: AppHandle,
    space: Uuid,
    doc: Uuid,
    part: Uuid,
    sha256: String,
) -> Result<bool, String> {
    tauri::async_runtime::spawn_blocking(move || reuse_one(&app, space, doc, part, &sha256))
        .await
        .map_err(|_| UNAVAILABLE)?
}

pub(super) fn base_parts(
    app: &AppHandle,
    vault: &Vault,
    space: Uuid,
    doc: Uuid,
    base: Uuid,
) -> Result<ListedParts, String> {
    vault
        .access(app, |store| store.revision_hashes(space, doc, base))?
        .ok_or_else(|| UNKNOWN_VERSION.into())
}

pub(super) struct Reuser<'a> {
    pub(super) app: &'a AppHandle,
    pub(super) vault: &'a Vault,
    pub(super) space: Uuid,
    pub(super) doc: Uuid,
    pub(super) base: &'a ListedParts,
    pub(super) reused: Cell<Vec<Uuid>>,
}

impl Reuser<'_> {
    fn pick(&self, index: usize, hash: &str) -> Option<Uuid> {
        let part = *self.base.parts.get(index)?;
        let listed = self.base.sha256.get(index)?;

        if listed != hash || !holds(self.app, self.vault, self.space, self.doc, part, hash) {
            return None;
        }

        let mut reused = self.reused.take();

        reused.push(part);
        self.reused.set(reused);

        Some(part)
    }

    pub(super) fn with<T>(&self, store: impl FnOnce(Reuse) -> T) -> T {
        store(&|index, hash| self.pick(index, hash))
    }
}

#[cfg(test)]
mod tests;
