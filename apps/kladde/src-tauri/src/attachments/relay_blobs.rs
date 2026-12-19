use super::{
    cloud_parts::{get_sealed, get_watched},
    encrypted_files::{
        Blob, Local, content_hash, decrypt_local, store_locally, stored_in, unwrap_file_key,
    },
    part_files, search_index, transfer_gate,
    transfers::{Direction, Watched},
    uploads::upload_marker,
};

use crate::{
    notebook::vault::Vault,
    sync::{
        icloud::{AppBackend, backend},
        stored_account::for_space,
    },
};

use kladde_protocol::{MAX_ENCODED_ATTACHMENT, decode_attachment, encode};
use kladde_store::Listing;
use kladde_sync::{Backend, account::Access};
use std::time::Duration;
use tauri::AppHandle;
use uuid::Uuid;

const TRANSFER_START: Duration = Duration::from_secs(30);
const SLOWEST_BYTES_PER_SECOND: usize = 32 * 1024;
const STALL_LIMIT: Duration = Duration::from_secs(30);
const DOWNLOAD_FAILED: &str = "Download failed";
const DOWNLOAD_DENIED: &str = "Download denied";
const INVALID_BLOB: &str = "Invalid blob";
const BLOB_TOO_LARGE: &str = "Blob too large";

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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    Unreachable,
    Missing,
    Busy,
    Expired,
    Denied,
    Invalid,
}

impl Refusal {
    pub fn reason(self) -> &'static str {
        match self {
            Self::Unreachable | Self::Busy | Self::Expired => DOWNLOAD_FAILED,
            Self::Missing | Self::Denied => DOWNLOAD_DENIED,
            Self::Invalid => INVALID_BLOB,
        }
    }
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

fn refusal_of(status: reqwest::StatusCode) -> Refusal {
    use reqwest::StatusCode;

    match status {
        StatusCode::NOT_FOUND => Refusal::Missing,
        StatusCode::UNAUTHORIZED => Refusal::Expired,
        StatusCode::TOO_MANY_REQUESTS => Refusal::Busy,
        status if status.is_server_error() => Refusal::Busy,
        _ => Refusal::Denied,
    }
}

async fn send_get(
    client: &reqwest::Client,
    access: &Access,
    url: url::Url,
) -> Result<reqwest::Response, Refusal> {
    transfer_gate::pass().await;
    let response = client
        .get(url)
        .bearer_auth(&access.token)
        .timeout(transfer_time(MAX_ENCODED_ATTACHMENT))
        .send()
        .await
        .map_err(|_| Refusal::Unreachable)?;

    transfer_gate::note(response.status());

    if response.status().is_success() {
        return Ok(response);
    }

    Err(refusal_of(response.status()))
}

async fn request(
    client: &reqwest::Client,
    access: &Access,
    id: Uuid,
) -> Result<reqwest::Response, String> {
    let url = endpoint(access, id)?;

    send_get(client, access, url)
        .await
        .map_err(|refusal| refusal.reason().into())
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
        .map_err(|_| DOWNLOAD_FAILED)?
    {
        let c = c.map_err(|_| DOWNLOAD_FAILED)?;

        if c.len() > limit - bytes.len() {
            return Err(BLOB_TOO_LARGE.into());
        }

        received(c.len());

        bytes.extend(c)
    }

    Ok(bytes)
}

pub async fn fetch_bytes(
    backend: &AppBackend,
    access: &Access,
    id: Uuid,
) -> Result<Vec<u8>, String> {
    match backend {
        Backend::Relay(client) => receive(request(client, access, id).await?, |_| {}).await,
        Backend::Cloud(remote) => get_sealed(remote, access, id, MAX_ENCODED_ATTACHMENT)
            .await
            .map_err(|refusal| refusal.reason().into()),
    }
}

async fn receive_watched(
    response: reqwest::Response,
    space: Uuid,
    doc: Uuid,
    id: Uuid,
) -> Result<Vec<u8>, String> {
    let size = response
        .content_length()
        .unwrap_or_default()
        .min(MAX_ENCODED_ATTACHMENT as u64);
    let watched = Watched::new(Direction::Down, space, doc, id, size);
    let bytes = receive(response, |received| watched.advance(received)).await?;

    watched.finish();

    Ok(bytes)
}

async fn fetch_part_bytes(
    backend: &AppBackend,
    access: &Access,
    id: Uuid,
    doc: Uuid,
) -> Result<Vec<u8>, String> {
    let client = match backend {
        Backend::Relay(client) => client,
        Backend::Cloud(remote) => {
            return get_watched(remote, access, doc, id)
                .await
                .map_err(|refusal| refusal.reason().into());
        }
    };

    let response = request(client, access, id).await?;

    receive_watched(response, access.space, doc, id).await
}

pub async fn fetch_blob(
    backend: &AppBackend,
    access: &Access,
    id: Uuid,
    doc: Uuid,
) -> Result<Local, String> {
    let bytes = fetch_part_bytes(backend, access, id, doc).await?;

    opened_blob(access, id, doc, &bytes)
}

pub async fn fetch_small_blob(
    backend: &AppBackend,
    access: &Access,
    id: Uuid,
    doc: Uuid,
    limit: usize,
) -> Result<Local, SmallFetch> {
    let client = match backend {
        Backend::Relay(client) => client,
        Backend::Cloud(remote) => {
            let bytes =
                get_sealed(remote, access, id, limit)
                    .await
                    .map_err(|refusal| match refusal {
                        Refusal::Missing => SmallFetch::Missing,
                        _ => SmallFetch::Failed,
                    })?;

            return opened_blob(access, id, doc, &bytes).map_err(|_| SmallFetch::Invalid);
        }
    };

    transfer_gate::pass().await;
    let response = client
        .get(endpoint(access, id).map_err(|_| SmallFetch::Failed)?)
        .bearer_auth(&access.token)
        .timeout(transfer_time(limit))
        .send()
        .await
        .map_err(|_| SmallFetch::Failed)?;

    transfer_gate::note(response.status());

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
    let blob: Blob = decode_attachment(bytes).map_err(|_| INVALID_BLOB)?;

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

fn verified(local: Local, doc: Uuid, id: Uuid, listing: Listing) -> Result<Local, String> {
    let plain = decrypt_local(&local, doc, id).map_err(|_| INVALID_BLOB)?;

    if !matches(listing, &plain) {
        return Err(INVALID_BLOB.into());
    }

    Ok(local)
}

pub async fn download_blob(
    backend: &AppBackend,
    access: &Access,
    id: Uuid,
    doc: Uuid,
    listing: Listing,
) -> Result<Local, String> {
    let local = fetch_blob(backend, access, id, doc).await?;

    verified(local, doc, id, listing)
}

async fn relay_checked_bytes(
    client: &reqwest::Client,
    access: &Access,
    id: Uuid,
    doc: Uuid,
) -> Result<Vec<u8>, Refusal> {
    let url = endpoint(access, id).map_err(|_| Refusal::Invalid)?;
    let response = send_get(client, access, url).await?;

    receive_watched(response, access.space, doc, id)
        .await
        .map_err(|reason| match reason.as_str() {
            BLOB_TOO_LARGE => Refusal::Invalid,
            _ => Refusal::Unreachable,
        })
}

pub async fn download_checked(
    backend: &AppBackend,
    access: &Access,
    id: Uuid,
    doc: Uuid,
    listing: Listing,
) -> Result<Local, Refusal> {
    let bytes = match backend {
        Backend::Relay(client) => relay_checked_bytes(client, access, id, doc).await?,
        Backend::Cloud(remote) => get_watched(remote, access, doc, id).await?,
    };

    let local = opened_blob(access, id, doc, &bytes).map_err(|_| Refusal::Invalid)?;

    verified(local, doc, id, listing).map_err(|_| Refusal::Invalid)
}

pub async fn fetch_for_backup(
    app: &AppHandle,
    vault: &Vault,
    space: Uuid,
    (doc, id): (Uuid, Uuid),
    keep: bool,
) -> Result<kladde_store::Record, String> {
    let account = for_space(vault, app, space)
        .map_err(|_| "Backup needs the sync connection to retrieve missing attachments")?;
    let listing = vault.access(app, |store| store.blob_listing(space, doc, id))?;
    let backend = backend(vault, app)?;
    let local = download_blob(&backend, &account, id, doc, listing).await?;
    let bytes = encode(&local).map_err(|_| "Invalid attachment")?;

    if keep {
        keep_fetched(app, vault, &account, &local)?;
    }

    Ok(kladde_store::Record::File { id, doc, bytes })
}

#[cfg(test)]
mod tests;
