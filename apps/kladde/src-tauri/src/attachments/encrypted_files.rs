use super::{file_reading::FileReadError, ipc_file_data::FileInput, part_files};
use crate::notebook::vault::Vault;
use kladde_crypto::{self as c, Purpose, Wrapped, files::File};
use kladde_protocol::{MAX_ATTACHMENT_BYTES, decode_attachment, encode};
use kladde_store::{Hash, Store};
use kladde_sync::account::Access;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::Path;
use tauri::{AppHandle, State};
use uuid::Uuid;
use zeroize::Zeroizing;

#[derive(Serialize, Deserialize)]
pub struct Local {
    pub(super) version: u8,
    pub(super) id: Uuid,
    pub(super) doc: Uuid,
    pub(super) key: [u8; 32],
    pub(super) file: File,
    pub(super) uploaded: bool,
}

impl Local {
    pub fn belongs_to(&self, doc: Uuid, id: Uuid) -> bool {
        self.doc == doc && self.id == id
    }
}

impl Drop for Local {
    fn drop(&mut self) {
        use zeroize::Zeroize;

        self.key.zeroize()
    }
}

#[derive(Serialize, Deserialize)]
pub struct Blob {
    pub(super) version: u8,
    pub(super) id: Uuid,
    pub(super) doc: Uuid,
    pub(super) key: Wrapped,
    pub(super) file: File,
}

pub const FILE_PART_BYTES: usize = 8 * 1024 * 1024;

pub fn asset_key(space: Uuid, id: Uuid) -> String {
    format!("asset:{space}:{id}")
}

pub fn content_hash(data: &[u8]) -> Hash {
    Sha256::digest(data).into()
}

pub fn store_locally(
    app: &AppHandle,
    vault: &Vault,
    space: Uuid,
    item: &Local,
) -> Result<(), String> {
    let dir = part_files::folder(app)?;
    let staged = part_files::stage(&dir, &item.file)?;

    vault.with(app, |store| keep_staged(store, &dir, space, item, staged))
}

pub(super) fn claim_part(store: &Store, space: Uuid, item: &Local) -> Result<(), String> {
    if !store
        .may_keep_part(space, item.doc, item.id)
        .map_err(text)?
    {
        return Err(text(kladde_store::Error::Invalid));
    }

    Ok(())
}

#[cfg(test)]
pub(super) fn keep_on_disk(
    store: &mut Store,
    dir: &Path,
    space: Uuid,
    item: &Local,
) -> Result<(), String> {
    claim_part(store, space, item)?;
    let staged = part_files::stage(dir, &item.file)?;

    keep_staged(store, dir, space, item, staged)
}

fn keep_staged(
    store: &mut Store,
    dir: &Path,
    space: Uuid,
    item: &Local,
    staged: part_files::Staged,
) -> Result<(), String> {
    claim_part(store, space, item)?;
    staged.place(dir, item.id)?;

    store
        .keep_part(space, item.doc, item.id, &item.key)
        .map_err(text)
}

fn text(error: kladde_store::Error) -> String {
    error.to_string()
}

fn stored_part(store: &Store, dir: &Path, space: Uuid, id: Uuid) -> Result<Option<Local>, String> {
    let Some(part) = store.part_key(space, id).map_err(text)? else {
        return Ok(None);
    };

    let Some(file) = part_files::read(dir, id)? else {
        store.forget_part(space, id).map_err(text)?;

        return Ok(None);
    };

    Ok(Some(Local {
        version: 1,
        id,
        doc: part.doc,
        key: *part.key,
        file,
        uploaded: false,
    }))
}

fn legacy_asset(store: &Store, space: Uuid, id: Uuid) -> Result<Option<Local>, String> {
    let Some(bytes) = store.state(&asset_key(space, id)).map_err(text)? else {
        return Ok(None);
    };

    decode_attachment(&Zeroizing::new(bytes))
        .map(Some)
        .map_err(|_| "Invalid local file".into())
}

pub(crate) fn local_in(
    store: &Store,
    dir: &Path,
    space: Uuid,
    id: Uuid,
) -> Result<Option<Local>, String> {
    match stored_part(store, dir, space, id)? {
        Some(local) => Ok(Some(local)),
        None => legacy_asset(store, space, id),
    }
}

pub fn read_local(
    app: &AppHandle,
    vault: &Vault,
    space: Uuid,
    id: Uuid,
) -> Result<Option<Local>, String> {
    let dir = part_files::folder(app)?;
    let Some(part) = vault.access(app, |store| store.part_key(space, id))? else {
        return vault.with(app, |store| legacy_asset(store, space, id));
    };

    if let Some(file) = part_files::read(&dir, id)? {
        return Ok(Some(Local {
            version: 1,
            id,
            doc: part.doc,
            key: *part.key,
            file,
            uploaded: false,
        }));
    }

    vault.with(app, |store| local_in(store, &dir, space, id))
}

pub(crate) fn stored_in(store: &Store, dir: &Path, space: Uuid, id: Uuid) -> Result<bool, String> {
    if store.has_part(space, id).map_err(text)? && part_files::exists(dir, id) {
        return Ok(true);
    }

    store.has_state(&asset_key(space, id)).map_err(text)
}

pub fn is_stored(app: &AppHandle, vault: &Vault, space: Uuid, id: Uuid) -> Result<bool, String> {
    let dir = part_files::folder(app)?;

    vault.read_with(app, |store| stored_in(store, &dir, space, id))
}

fn doc_key(access: &Access, doc: Uuid, epoch: u32) -> Result<c::Key, String> {
    let (workspace, _) = access.epoch_keys(epoch).map_err(|e| e.to_string())?;

    c::derive(workspace.as_ref(), doc.as_bytes(), b"kladde/v1/doc").map_err(|e| e.to_string())
}

pub fn wrap_file_key(access: &Access, doc: Uuid, id: Uuid, key: &[u8]) -> Result<Wrapped, String> {
    let doc_key = doc_key(access, doc, access.epoch())?;

    c::wrap(doc_key.as_ref(), id, Purpose::File, key).map_err(|e| e.to_string())
}

pub fn unwrap_epoch_key(
    access: &Access,
    doc: Uuid,
    id: Uuid,
    epoch: u32,
    wrapped: &Wrapped,
) -> Result<c::Key, String> {
    let doc_key = doc_key(access, doc, epoch)?;
    let key = c::unwrap(doc_key.as_ref(), id, Purpose::File, wrapped).map_err(|e| e.to_string())?;

    Ok(Zeroizing::new(
        key.as_slice().try_into().map_err(|_| "Invalid file key")?,
    ))
}

pub fn unwrap_file_key(
    access: &Access,
    doc: Uuid,
    id: Uuid,
    wrapped: &Wrapped,
) -> Result<c::Key, String> {
    (1..=access.epoch())
        .rev()
        .find_map(|epoch| unwrap_epoch_key(access, doc, id, epoch, wrapped).ok())
        .ok_or_else(|| "Invalid file key".into())
}

#[tauri::command(async)]
pub fn add_file(
    app: AppHandle,
    vault: State<Vault>,
    space: Uuid,
    doc: Uuid,
    data: FileInput,
) -> Result<Uuid, String> {
    let data = data.bytes(MAX_ATTACHMENT_BYTES)?;

    store_new(&app, &vault, space, doc, &data)
}

#[derive(Default, Serialize)]
pub struct Saved {
    pub parts: Vec<Uuid>,
    pub sha256: Vec<String>,
    pub size: u64,
}

fn forget_parts(app: &AppHandle, vault: &Vault, space: Uuid, parts: &[Uuid]) {
    let Ok(dir) = part_files::folder(app) else {
        return;
    };

    for id in parts {
        let _ = vault.access(app, |store| store.forget_part(space, *id));

        part_files::remove(&dir, *id);
    }
}

pub type Reuse<'a> = &'a dyn Fn(usize, &str) -> Option<Uuid>;

fn next_part(source: &mut impl std::io::Read) -> Result<Zeroizing<Vec<u8>>, String> {
    use std::io::Read;

    let mut part = Zeroizing::new(Vec::new());

    source
        .by_ref()
        .take(FILE_PART_BYTES as u64)
        .read_to_end(&mut part)
        .map_err(|_| "File could not be read")?;

    Ok(part)
}

#[derive(Default)]
struct Storing {
    saved: Saved,
    fresh: Vec<Uuid>,
}

fn store_all_parts(
    app: &AppHandle,
    vault: &Vault,
    space: Uuid,
    doc: Uuid,
    source: &mut impl std::io::Read,
    storing: &mut Storing,
    reuse: Reuse,
) -> Result<(), String> {
    loop {
        let part = next_part(source)?;

        if part.is_empty() {
            return Ok(());
        }

        let saved = &mut storing.saved;

        if saved.parts.len() == kladde_store::MAX_FILE_PARTS {
            return Err("File has too many parts".into());
        }

        let hash = hex::encode(content_hash(&part));
        let id = match reuse(saved.parts.len(), &hash) {
            Some(reused) => reused,
            None => {
                let stored = store_new(app, vault, space, doc, &part)?;

                storing.fresh.push(stored);

                stored
            }
        };

        saved.size += part.len() as u64;
        saved.sha256.push(hash);
        saved.parts.push(id);
    }
}

pub fn store_parts_reusing(
    app: &AppHandle,
    vault: &Vault,
    space: Uuid,
    doc: Uuid,
    source: &mut impl std::io::Read,
    reuse: Reuse,
) -> Result<Saved, String> {
    let mut storing = Storing::default();

    match store_all_parts(app, vault, space, doc, source, &mut storing, reuse) {
        Ok(()) => Ok(storing.saved),
        Err(problem) => {
            forget_parts(app, vault, space, &storing.fresh);

            Err(problem)
        }
    }
}

pub fn store_parts(
    app: &AppHandle,
    vault: &Vault,
    space: Uuid,
    doc: Uuid,
    source: &mut impl std::io::Read,
) -> Result<Saved, String> {
    store_parts_reusing(app, vault, space, doc, source, &|_, _| None)
}

pub fn store_new(
    app: &AppHandle,
    vault: &Vault,
    space: Uuid,
    doc: Uuid,
    data: &[u8],
) -> Result<Uuid, String> {
    part_files::ensure_room(app, data.len() as u64)?;
    let id = Uuid::new_v4();
    let key = c::key();
    let file = c::files::encrypt(&key, data).map_err(|e| e.to_string())?;

    store_locally(
        app,
        vault,
        space,
        &Local {
            version: 1,
            id,
            doc,
            key: *key,
            file,
            uploaded: false,
        },
    )?;

    Ok(id)
}

pub fn seal_for_upload(access: &Access, local: &Local) -> Result<Vec<u8>, String> {
    let blob = Blob {
        version: 1,
        id: local.id,
        doc: local.doc,
        key: wrap_file_key(access, local.doc, local.id, &local.key)?,
        file: local.file.clone(),
    };

    encode(&blob).map_err(|e| e.to_string())
}

pub fn decrypt_local(
    local: &Local,
    doc: Uuid,
    id: Uuid,
) -> Result<Zeroizing<Vec<u8>>, FileReadError> {
    if local.id != id || local.doc != doc || local.version != 1 {
        return Err(FileReadError::Invalid);
    }

    let bytes = c::files::decrypt(&Zeroizing::new(local.key), &local.file)
        .map_err(|_| FileReadError::Invalid)?;
    if bytes.len() > MAX_ATTACHMENT_BYTES {
        return Err(FileReadError::Invalid);
    }

    Ok(bytes)
}

pub fn is_intact(bytes: &[u8], doc: Uuid, id: Uuid) -> bool {
    decode_attachment(bytes).is_ok_and(|local: Local| decrypt_local(&local, doc, id).is_ok())
}

pub fn decoded_local(bytes: Vec<u8>, doc: Uuid, id: Uuid) -> Option<Local> {
    let bytes = Zeroizing::new(bytes);
    let local: Local = decode_attachment(&bytes).ok()?;

    decrypt_local(&local, doc, id).is_ok().then_some(local)
}
