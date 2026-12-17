use super::{
    downloads::{fetch_opened, unix_now},
    encrypted_files::{FILE_PART_BYTES, Local, content_hash, decrypt_local, is_stored, read_local},
    ipc_file_data::file_response,
    plain_parts::PartKey,
    relay_blobs::{SmallFetch, fetch_small_blob, keep_fetched},
    transfers::{Direction, Expected},
};

use crate::{
    drive::offline::{Fit, Need, PART_ESTIMATE, make_room},
    notebook::vault::Vault,
    sync::stored_account::for_space,
};

use kladde_store::{DerivedBlob, Listing};
use kladde_sync::account::Access;
use std::collections::BTreeMap;
use tauri::{AppHandle, Manager, State, ipc::Response};
use uuid::Uuid;
use zeroize::Zeroizing;

const JOINED_LIMIT: usize = 256 * 1024 * 1024;
pub const JOINED_PARTS: usize = JOINED_LIMIT / FILE_PART_BYTES;
const PARALLEL_PARTS: usize = 3;
const DEVICE_FULL: &str = "Device full";
const SEALED_OVERHEAD: usize = 64 * 1024;

#[tauri::command]
pub async fn read_file(
    app: AppHandle,
    vault: State<'_, Vault>,
    space: Uuid,
    doc: Uuid,
    id: Uuid,
    binary: Option<bool>,
) -> Result<Response, String> {
    let bytes = file_bytes(&app, &vault, space, doc, id).await;

    file_response(bytes.map_err(FileReadError::reason)?.to_vec(), binary)
}

pub enum FileReadError {
    Invalid,
    Unavailable(String),
}

pub enum DerivedError {
    Missing,
    Unavailable,
    Invalid,
}

impl FileReadError {
    pub fn reason(self) -> String {
        match self {
            Self::Invalid => "Invalid file".into(),
            Self::Unavailable(reason) => reason,
        }
    }
}

impl From<String> for FileReadError {
    fn from(reason: String) -> Self {
        Self::Unavailable(reason)
    }
}

pub async fn file_bytes(
    app: &AppHandle,
    vault: &Vault,
    space: Uuid,
    doc: Uuid,
    id: Uuid,
) -> Result<Zeroizing<Vec<u8>>, FileReadError> {
    let parts = parts_of(app, vault, space, doc, id)?;

    listed_bytes(app, vault, space, doc, &parts).await
}

pub struct Listed {
    pub bytes: Zeroizing<Vec<u8>>,
    pub evenly_split: bool,
}

pub async fn listed_bytes(
    app: &AppHandle,
    vault: &Vault,
    space: Uuid,
    doc: Uuid,
    parts: &[Uuid],
) -> Result<Zeroizing<Vec<u8>>, FileReadError> {
    Ok(listed(app, vault, space, doc, parts).await?.bytes)
}

pub async fn listed(
    app: &AppHandle,
    vault: &Vault,
    space: Uuid,
    doc: Uuid,
    parts: &[Uuid],
) -> Result<Listed, FileReadError> {
    let [only] = parts else {
        return joined(app, vault, space, doc, parts).await;
    };

    let bytes = part_bytes(app, vault, space, doc, *only).await?;

    Ok(Listed {
        evenly_split: fits_split(bytes.len(), true),
        bytes,
    })
}

fn fits_split(length: usize, last: bool) -> bool {
    length == FILE_PART_BYTES || (last && length < FILE_PART_BYTES)
}

pub fn parts_of(
    app: &AppHandle,
    vault: &Vault,
    space: Uuid,
    doc: Uuid,
    id: Uuid,
) -> Result<Vec<Uuid>, FileReadError> {
    if is_stored(app, vault, space, id)? {
        return Ok(vec![id]);
    }

    let listed = vault.read(app, |store| store.file_parts(space, doc, id));
    let parts = listed.map_err(|_| FileReadError::Invalid)?;

    Ok(parts.unwrap_or_else(|| vec![id]))
}

pub async fn write_file(
    app: &AppHandle,
    vault: &Vault,
    space: Uuid,
    doc: Uuid,
    id: Uuid,
    mut out: impl std::io::Write,
) -> Result<(), String> {
    for part in parts_of(app, vault, space, doc, id).map_err(FileReadError::reason)? {
        let bytes = part_bytes(app, vault, space, doc, part).await;

        out.write_all(&bytes.map_err(FileReadError::reason)?)
            .map_err(|_| "File could not be saved")?;
    }

    out.flush().map_err(|_| "File could not be saved".into())
}

fn joined_buffer(parts: usize) -> Zeroizing<Vec<u8>> {
    let expected = parts.saturating_mul(FILE_PART_BYTES).min(JOINED_LIMIT);

    Zeroizing::new(Vec::with_capacity(expected))
}

fn missing_parts(
    app: &AppHandle,
    vault: &Vault,
    space: Uuid,
    parts: &[Uuid],
) -> Result<Vec<Uuid>, FileReadError> {
    let mut missing = Vec::new();

    for part in parts {
        if !is_stored(app, vault, space, *part)? {
            missing.push(*part);
        }
    }

    Ok(missing)
}

pub async fn prefetch_parts(
    app: &AppHandle,
    vault: &Vault,
    space: Uuid,
    doc: Uuid,
    parts: &[Uuid],
) -> Result<(), FileReadError> {
    use futures_util::{StreamExt, TryStreamExt};

    let missing = missing_parts(app, vault, space, parts)?;
    let _expected = Expected::new(Direction::Down, space, doc, missing.clone(), PART_ESTIMATE);

    futures_util::stream::iter(missing)
        .map(|part| downloaded_part(app, vault, space, doc, part))
        .buffer_unordered(PARALLEL_PARTS)
        .try_take_while(|(_, kept)| std::future::ready(Ok(*kept)))
        .try_for_each(|_| std::future::ready(Ok(())))
        .await
}

async fn unkept_downloads(
    app: &AppHandle,
    vault: &Vault,
    space: Uuid,
    doc: Uuid,
    parts: &[Uuid],
) -> Result<BTreeMap<Uuid, Local>, FileReadError> {
    use futures_util::{StreamExt, TryStreamExt};

    let missing = missing_parts(app, vault, space, parts)?;
    let _expected = Expected::new(Direction::Down, space, doc, missing.clone(), PART_ESTIMATE);

    futures_util::stream::iter(missing)
        .map(|part| async move {
            let (local, kept) = downloaded_part(app, vault, space, doc, part).await?;

            Ok::<_, FileReadError>((!kept).then_some((part, local)))
        })
        .buffer_unordered(PARALLEL_PARTS)
        .try_filter_map(|unkept| async move { Ok(unkept) })
        .try_collect()
        .await
}

async fn plain_part(
    app: &AppHandle,
    vault: &Vault,
    owner: PartKey,
    unkept: Option<Local>,
) -> Result<Zeroizing<Vec<u8>>, FileReadError> {
    let PartKey { space, doc, id } = owner;
    let reader = app.clone();
    let decrypted = tokio::task::spawn_blocking(move || {
        let vault = reader.state::<Vault>();
        let local = match unkept {
            Some(local) => Some(local),
            None => stored_local(&reader, &vault, space, id)?,
        };

        local
            .map(|local| decrypt_local(&local, doc, id))
            .transpose()
    });

    match decrypted.await.map_err(|_| FileReadError::Invalid)?? {
        Some(bytes) => Ok(bytes),
        None => part_bytes(app, vault, space, doc, id).await,
    }
}

fn stored_local(
    app: &AppHandle,
    vault: &Vault,
    space: Uuid,
    id: Uuid,
) -> Result<Option<Local>, FileReadError> {
    let local = read_local(app, vault, space, id)?;

    if local.is_some() {
        touch(app, vault, id);
    }

    Ok(local)
}

async fn joined(
    app: &AppHandle,
    vault: &Vault,
    space: Uuid,
    doc: Uuid,
    parts: &[Uuid],
) -> Result<Listed, FileReadError> {
    use futures_util::StreamExt;

    let mut unkept = unkept_downloads(app, vault, space, doc, parts).await?;
    let mut whole = joined_buffer(parts.len());
    let mut evenly_split = true;
    let sources: Vec<(PartKey, Option<Local>)> = parts
        .iter()
        .map(|&id| (PartKey { space, doc, id }, unkept.remove(&id)))
        .collect();
    let mut plain = futures_util::stream::iter(sources)
        .map(|(owner, unkept)| plain_part(app, vault, owner, unkept))
        .buffered(PARALLEL_PARTS);
    let mut joined = 0;

    while let Some(bytes) = plain.next().await {
        let bytes = bytes?;

        if bytes.len() > JOINED_LIMIT - whole.len() {
            return Err(FileReadError::Invalid);
        }

        joined += 1;
        evenly_split &= fits_split(bytes.len(), joined == parts.len());
        whole.extend_from_slice(&bytes);
    }

    Ok(Listed {
        bytes: whole,
        evenly_split,
    })
}

async fn fetched(
    app: &AppHandle,
    vault: &Vault,
    space: Uuid,
    doc: Uuid,
    id: Uuid,
) -> Result<(Access, Local), FileReadError> {
    let access = for_space(vault, app, space)?;

    if access.space != space {
        return Err(FileReadError::Invalid);
    }

    let listing = vault.access(app, |store| store.blob_listing(space, doc, id))?;

    if listing == Listing::Unlisted {
        return Err(FileReadError::Invalid);
    }

    let http = kladde_sync::http().map_err(|e| e.to_string())?;
    let item = fetch_opened(app, vault, &http, &access, id, doc, listing).await?;

    Ok((access, item))
}

async fn downloaded_part(
    app: &AppHandle,
    vault: &Vault,
    space: Uuid,
    doc: Uuid,
    id: Uuid,
) -> Result<(Local, bool), FileReadError> {
    let (access, item) = fetched(app, vault, space, doc, id).await?;
    let kept = make_room(app, vault, space, doc, Need::Open) == Fit::Keep;

    if kept {
        keep_fetched(app, vault, &access, &item)?;
    }

    Ok((item, kept))
}

async fn fetch_part(
    app: &AppHandle,
    vault: &Vault,
    space: Uuid,
    doc: Uuid,
    id: Uuid,
) -> Result<Local, FileReadError> {
    Ok(downloaded_part(app, vault, space, doc, id).await?.0)
}

pub async fn hold_revision(
    app: &AppHandle,
    vault: &Vault,
    space: Uuid,
    doc: Uuid,
    revision: Uuid,
) -> Result<(), FileReadError> {
    for part in parts_of(app, vault, space, doc, revision)? {
        if is_stored(app, vault, space, part)? {
            touch(app, vault, part);
            continue;
        }

        let (access, item) = fetched(app, vault, space, doc, part).await?;

        if make_room(app, vault, space, doc, Need::Hold) != Fit::Keep {
            return Err(FileReadError::Unavailable(DEVICE_FULL.into()));
        }

        keep_fetched(app, vault, &access, &item)?;
    }

    Ok(())
}

pub(super) fn touch(app: &AppHandle, vault: &Vault, id: Uuid) {
    let _ = vault.access(app, |store| store.touch_parts(&[id], unix_now()));
}

pub async fn part_bytes(
    app: &AppHandle,
    vault: &Vault,
    space: Uuid,
    doc: Uuid,
    id: Uuid,
) -> Result<Zeroizing<Vec<u8>>, FileReadError> {
    let local = match read_local(app, vault, space, id)? {
        Some(local) => {
            touch(app, vault, id);

            local
        }
        None => fetch_part(app, vault, space, doc, id).await?,
    };

    decrypt_local(&local, doc, id)
}

pub fn is_offline(
    app: &AppHandle,
    vault: &Vault,
    space: Uuid,
    doc: Uuid,
    id: Uuid,
) -> Result<bool, FileReadError> {
    for part in parts_of(app, vault, space, doc, id)? {
        if !is_stored(app, vault, space, part)? {
            return Ok(false);
        }
    }

    Ok(true)
}

pub async fn keep_offline(
    app: &AppHandle,
    vault: &Vault,
    space: Uuid,
    doc: Uuid,
    id: Uuid,
) -> Result<(), FileReadError> {
    for part in parts_of(app, vault, space, doc, id)? {
        if !is_stored(app, vault, space, part)? {
            fetch_part(app, vault, space, doc, part).await?;
        }
    }

    Ok(())
}

pub fn local_revision_bytes(
    app: &AppHandle,
    vault: &Vault,
    space: Uuid,
    doc: Uuid,
    parts: &[Uuid],
) -> Result<Option<Zeroizing<Vec<u8>>>, FileReadError> {
    let mut whole = Zeroizing::new(Vec::new());

    for part in parts {
        let Some(local) = read_local(app, vault, space, *part)? else {
            return Ok(None);
        };

        let bytes = decrypt_local(&local, doc, *part)?;

        if whole.capacity() == 0 {
            whole = joined_buffer(parts.len());
        }

        if bytes.len() > JOINED_LIMIT - whole.len() {
            return Err(FileReadError::Invalid);
        }

        whole.extend_from_slice(&bytes);
    }

    Ok(Some(whole))
}

async fn fetch_derived(
    app: &AppHandle,
    vault: &Vault,
    space: Uuid,
    doc: Uuid,
    id: Uuid,
    limit: usize,
) -> Result<Local, DerivedError> {
    let access = for_space(vault, app, space).map_err(|_| DerivedError::Unavailable)?;

    if access.space != space {
        return Err(DerivedError::Invalid);
    }

    let http = kladde_sync::http().map_err(|_| DerivedError::Unavailable)?;

    fetch_small_blob(&http, &access, id, doc, limit + SEALED_OVERHEAD)
        .await
        .map_err(|problem| match problem {
            SmallFetch::Missing => DerivedError::Missing,
            SmallFetch::Failed => DerivedError::Unavailable,
            SmallFetch::Invalid => DerivedError::Invalid,
        })
}

pub async fn derived_bytes(
    app: &AppHandle,
    vault: &Vault,
    space: Uuid,
    doc: Uuid,
    blob: DerivedBlob,
    limit: usize,
) -> Result<Zeroizing<Vec<u8>>, DerivedError> {
    let stored = read_local(app, vault, space, blob.id).map_err(|_| DerivedError::Unavailable)?;
    let local = match stored {
        Some(local) => local,
        None => fetch_derived(app, vault, space, doc, blob.id, limit).await?,
    };

    let plain = decrypt_local(&local, doc, blob.id).map_err(|_| DerivedError::Invalid)?;

    if plain.len() > limit || content_hash(&plain) != blob.hash {
        return Err(DerivedError::Invalid);
    }

    Ok(plain)
}
