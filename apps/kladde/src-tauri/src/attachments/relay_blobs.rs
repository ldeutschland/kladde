use super::{
    encrypted_files::{
        Blob, Local, content_hash, decrypt_local, store_locally, stored_in, unwrap_file_key,
    },
    part_files, search_index,
    transfers::{Direction, Watched},
    uploads::upload_marker,
};

use crate::{notebook::vault::Vault, sync::stored_account::for_space};
use kladde_protocol::{MAX_ENCODED_ATTACHMENT, decode_attachment, encode};
use kladde_store::Listing;
use kladde_sync::account::Access;
use std::time::Duration;
use tauri::AppHandle;
use uuid::Uuid;

const TRANSFER_START: Duration = Duration::from_secs(30);
const SLOWEST_BYTES_PER_SECOND: usize = 32 * 1024;
const STALL_LIMIT: Duration = Duration::from_secs(30);

pub fn transfer_time(bytes: usize) -> Duration {
    TRANSFER_START + Duration::from_secs((bytes / SLOWEST_BYTES_PER_SECOND) as u64)
}

pub fn endpoint(access: &Access, id: Uuid) -> Result<url::Url, String> {
    kladde_sync::Origin::parse(&access.origin)
        .map_err(|e| e.to_string())?
        .0
        .join(&format!("v1/spaces/{}/blobs/{id}", access.space))
        .map_err(|_| "Invalid sync address".into())
}

pub enum SmallFetch {
    Missing,
    Failed,
    Invalid,
}

pub fn keep_fetched(
    app: &AppHandle,
    vault: &Vault,
    access: &Access,
    item: &Local,
) -> Result<(), String> {
    store_locally(app, vault, access.space, item)?;

    vault.access(app, |store| {
        store.set_state(&upload_marker(access, &item.id.to_string()), &[1])
    })?;
    wake_complete_file(app, vault, access.space, item.doc);

    Ok(())
}

fn complete_remote_file(
    store: &kladde_store::Store,
    dir: &std::path::Path,
    space: Uuid,
    doc: Uuid,
) -> Result<bool, String> {
    let Some(revision) = store.remote_revision(doc).map_err(|e| e.to_string())? else {
        return Ok(false);
    };

    let parts = store
        .file_parts(space, doc, revision)
        .map_err(|e| e.to_string())?
        .unwrap_or_default();

    for part in &parts {
        if !stored_in(store, dir, space, *part)? {
            return Ok(false);
        }
    }

    Ok(!parts.is_empty() && store.requeue_remote(doc).map_err(|e| e.to_string())?)
}

fn wake_complete_file(app: &AppHandle, vault: &Vault, space: Uuid, doc: Uuid) {
    let Ok(dir) = part_files::folder(app) else {
        return;
    };

    if vault
        .with(app, |store| complete_remote_file(store, &dir, space, doc))
        .unwrap_or(false)
    {
        search_index::wake();
    }
}

async fn request(
    client: &reqwest::Client,
    access: &Access,
    id: Uuid,
) -> Result<reqwest::Response, String> {
    client
        .get(endpoint(access, id)?)
        .bearer_auth(&access.token)
        .timeout(transfer_time(MAX_ENCODED_ATTACHMENT))
        .send()
        .await
        .map_err(|_| "Download failed")?
        .error_for_status()
        .map_err(|_| "Download denied".into())
}

async fn receive(response: reqwest::Response, received: impl Fn(usize)) -> Result<Vec<u8>, String> {
    receive_up_to(response, MAX_ENCODED_ATTACHMENT, received).await
}

async fn receive_up_to(
    response: reqwest::Response,
    limit: usize,
    received: impl Fn(usize),
) -> Result<Vec<u8>, String> {
    use futures_util::StreamExt;

    let mut stream = response.bytes_stream();
    let mut bytes = vec![];

    while let Some(c) = tokio::time::timeout(STALL_LIMIT, stream.next())
        .await
        .map_err(|_| "Download failed")?
    {
        let c = c.map_err(|_| "Download failed")?;

        if c.len() > limit - bytes.len() {
            return Err("Blob too large".into());
        }

        received(c.len());

        bytes.extend(c)
    }

    Ok(bytes)
}

pub async fn fetch_bytes(
    client: &reqwest::Client,
    access: &Access,
    id: Uuid,
) -> Result<Vec<u8>, String> {
    receive(request(client, access, id).await?, |_| {}).await
}

async fn fetch_part_bytes(
    client: &reqwest::Client,
    access: &Access,
    id: Uuid,
    doc: Uuid,
) -> Result<Vec<u8>, String> {
    let response = request(client, access, id).await?;
    let size = response
        .content_length()
        .unwrap_or_default()
        .min(MAX_ENCODED_ATTACHMENT as u64);
    let watched = Watched::new(Direction::Down, access.space, doc, id, size);
    let bytes = receive(response, |received| watched.advance(received)).await?;

    watched.finish();

    Ok(bytes)
}

pub async fn fetch_blob(
    client: &reqwest::Client,
    access: &Access,
    id: Uuid,
    doc: Uuid,
) -> Result<Local, String> {
    let bytes = fetch_part_bytes(client, access, id, doc).await?;

    opened_blob(access, id, doc, &bytes)
}

pub async fn fetch_small_blob(
    client: &reqwest::Client,
    access: &Access,
    id: Uuid,
    doc: Uuid,
    limit: usize,
) -> Result<Local, SmallFetch> {
    let response = client
        .get(endpoint(access, id).map_err(|_| SmallFetch::Failed)?)
        .bearer_auth(&access.token)
        .timeout(transfer_time(limit))
        .send()
        .await
        .map_err(|_| SmallFetch::Failed)?;

    if response.status() == reqwest::StatusCode::NOT_FOUND {
        return Err(SmallFetch::Missing);
    }

    if !response.status().is_success() {
        return Err(SmallFetch::Failed);
    }

    let bytes = receive_up_to(response, limit, |_| {})
        .await
        .map_err(|_| SmallFetch::Failed)?;

    opened_blob(access, id, doc, &bytes).map_err(|_| SmallFetch::Invalid)
}

fn opened_blob(access: &Access, id: Uuid, doc: Uuid, bytes: &[u8]) -> Result<Local, String> {
    let blob: Blob = decode_attachment(bytes).map_err(|_| "Invalid blob")?;

    if blob.id != id || blob.doc != doc || blob.version != 1 {
        return Err("Invalid blob context".into());
    }

    let key = unwrap_file_key(access, doc, id, &blob.key)?;

    Ok(Local {
        version: 1,
        id,
        doc,
        key: *key,
        file: blob.file,
        uploaded: true,
    })
}

fn matches(listing: Listing, plain: &[u8]) -> bool {
    match listing {
        Listing::Hashed(hash) => content_hash(plain) == hash,
        Listing::Unhashed => true,
        Listing::Unlisted => false,
    }
}

pub async fn download_blob(
    client: &reqwest::Client,
    access: &Access,
    id: Uuid,
    doc: Uuid,
    listing: Listing,
) -> Result<Local, String> {
    let local = fetch_blob(client, access, id, doc).await?;
    let plain = decrypt_local(&local, doc, id).map_err(|_| "Invalid blob")?;

    if !matches(listing, &plain) {
        return Err("Invalid blob".into());
    }

    Ok(local)
}

pub async fn fetch_for_backup(
    app: &AppHandle,
    vault: &Vault,
    space: Uuid,
    doc: Uuid,
    id: Uuid,
) -> Result<kladde_store::Record, String> {
    let account = for_space(vault, app, space)
        .map_err(|_| "Backup needs the sync connection to retrieve missing attachments")?;
    let listing = vault.access(app, |store| store.blob_listing(space, doc, id))?;
    let client = kladde_sync::http().map_err(|e| e.to_string())?;
    let local = download_blob(&client, &account, id, doc, listing).await?;
    let bytes = encode(&local).map_err(|_| "Invalid attachment")?;

    keep_fetched(app, vault, &account, &local)?;

    Ok(kladde_store::Record::File { id, doc, bytes })
}
