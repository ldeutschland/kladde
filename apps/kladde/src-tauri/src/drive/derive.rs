use super::quick_look::thumbnail_of_bytes;
use crate::{
    attachments::{
        encrypted_files::{content_hash, store_new, stored_in},
        file_reading::{DerivedError, derived_bytes, local_revision_bytes, parts_of},
        part_files, search_index,
        text_and_previews::{self, Extraction},
        uploads::start_upload_soon,
    },
    notebook::vault::Vault,
    sync::stored_account::for_space,
};

use base64::{Engine, engine::general_purpose::STANDARD};
use kladde_files::jpeg::small_thumbnail;
use kladde_store::{
    AttachmentJob, Derived, DerivedBlob, DerivedBlobs, DrivePlan, Role, Store,
    drive_text::{
        CARD_VERSION, DriveCard, DriveText, MAX_CARD_BYTES, MAX_CARD_TEXT_BYTES,
        MAX_TEXT_BLOB_BYTES, TEXT_VERSION, open_card, open_text, seal_card, seal_text,
    },
};

use serde::Serialize;
use std::{collections::BTreeSet, path::Path, sync::Mutex};
use tauri::{AppHandle, Emitter};
use uuid::Uuid;
use zeroize::Zeroizing;

pub const MAX_TEXT_PARTS: usize = 16;
pub const MAX_IMAGE_PARTS: usize = 8;
const THUMB_EDGES: [usize; 3] = [384, 288, 192];
const STATUSES: [&str; 4] = ["ready", "partial", "unsupported", "unreadable"];
const MAX_TRIED_THUMBNAILS: usize = 4096;

static TRIED_THUMBNAILS: Mutex<BTreeSet<(Uuid, Uuid)>> = Mutex::new(BTreeSet::new());
static COMPLETING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
const REMOTE: &str = "remote";
const CARD_CHANGED: &str = "drive-card";

#[derive(Clone, Serialize)]
struct ChangedCard {
    space: Uuid,
    id: Uuid,
}

pub struct Found {
    pub extraction: Extraction,
    pub labels: Vec<String>,
}

impl Found {
    pub fn empty(status: &'static str) -> Self {
        Self {
            extraction: Extraction::new(status, String::new()),
            labels: Vec::new(),
        }
    }
}

pub(super) struct Made {
    pub(super) found: Found,
    pub(super) thumb: Vec<u8>,
}

type Sealed = Zeroizing<Vec<u8>>;

pub fn plan(store: &Store, dir: &Path, job: &AttachmentJob) -> Result<DrivePlan, String> {
    let is_local = |part| stored_in(store, dir, job.space, part).unwrap_or(false);

    store
        .drive_plan(job.space, job.doc, job.file, is_local)
        .map_err(|e| e.to_string())
}

fn known_status(status: &str) -> Option<&'static str> {
    STATUSES.into_iter().find(|known| *known == status)
}

async fn long_text(
    app: &AppHandle,
    vault: &Vault,
    job: &AttachmentJob,
    blob: DerivedBlob,
) -> Result<String, DerivedError> {
    let bytes = derived_bytes(app, vault, job.space, job.doc, blob, MAX_TEXT_BLOB_BYTES).await?;
    let mut opened = open_text(&bytes).map_err(|_| DerivedError::Invalid)?;

    Ok(std::mem::take(&mut opened.text))
}

pub async fn read(
    app: &AppHandle,
    vault: &Vault,
    job: &AttachmentJob,
    blobs: DerivedBlobs,
) -> Result<Found, DerivedError> {
    let blob = blobs.card.ok_or(DerivedError::Invalid)?;
    let bytes = derived_bytes(app, vault, job.space, job.doc, blob, MAX_CARD_BYTES).await?;
    let mut card = open_card(&bytes).map_err(|_| DerivedError::Invalid)?;
    let status = known_status(&card.status).ok_or(DerivedError::Invalid)?;
    let text = match blobs.text {
        Some(blob) => long_text(app, vault, job, blob).await?,
        None => std::mem::take(&mut card.text),
    };

    Ok(Found {
        extraction: Extraction::new(status, text),
        labels: std::mem::take(&mut card.labels),
    })
}

pub async fn derived_thumbnail(
    app: &AppHandle,
    vault: &Vault,
    space: Uuid,
    doc: Uuid,
    card: DerivedBlob,
) -> Option<Vec<u8>> {
    let bytes = derived_bytes(app, vault, space, doc, card, MAX_CARD_BYTES)
        .await
        .ok()?;
    let mut opened = open_card(&bytes).ok()?;
    let thumb = std::mem::take(&mut opened.thumb);

    small_thumbnail(&thumb).then_some(thumb)
}

fn thumbnail(app: &AppHandle, bytes: &[u8], name: &str) -> Vec<u8> {
    for edge in THUMB_EDGES {
        let previewed = text_and_previews::preview(bytes, 0, edge)
            .and_then(|(_, jpeg)| STANDARD.decode(jpeg).ok())
            .or_else(|| thumbnail_of_bytes(app, name, bytes, edge));

        match previewed {
            Some(jpeg) if small_thumbnail(&jpeg) => return jpeg,
            Some(_) => continue,
            None => return Vec::new(),
        }
    }

    Vec::new()
}

fn made_from(
    app: &AppHandle,
    bytes: &[u8],
    name: &str,
    parts: usize,
    carried: Option<Extraction>,
) -> Made {
    let labels = if parts <= MAX_IMAGE_PARTS {
        text_and_previews::image_labels(bytes)
    } else {
        Vec::new()
    };

    Made {
        found: Found {
            extraction: carried.unwrap_or_else(|| text_and_previews::extract(bytes, name)),
            labels,
        },
        thumb: thumbnail(app, bytes, name),
    }
}

fn text_only(extraction: Extraction) -> Made {
    Made {
        found: Found {
            extraction,
            labels: Vec::new(),
        },
        thumb: Vec::new(),
    }
}

fn unmade(status: &'static str) -> Made {
    text_only(Extraction::new(status, String::new()))
}

async fn made_from_parts(
    app: &AppHandle,
    vault: &Vault,
    job: &AttachmentJob,
    parts: &[Uuid],
) -> Made {
    if parts.len() > MAX_TEXT_PARTS {
        return unmade("unsupported");
    }

    let carried = search_index::carried(job.doc, parts);
    let bytes = match local_revision_bytes(app, vault, job.space, job.doc, parts) {
        Ok(Some(bytes)) => bytes,
        Ok(None) => return unmade(REMOTE),
        Err(_) => return unmade("unreadable"),
    };

    let (handle, name, count) = (app.clone(), job.name.clone(), parts.len());

    tauri::async_runtime::spawn_blocking(move || made_from(&handle, &bytes, &name, count, carried))
        .await
        .unwrap_or_else(|_| unmade("unreadable"))
}

fn padding_for(len: usize) -> usize {
    kladde_crypto::padded(len).map_or(0, |size| size - len)
}

fn padded_card(mut card: DriveCard) -> Result<Sealed, String> {
    card.pad = Vec::new();
    let plain = Zeroizing::new(seal_card(&card).map_err(|e| e.to_string())?);

    card.pad = vec![0; padding_for(plain.len())];

    Ok(Zeroizing::new(seal_card(&card).map_err(|e| e.to_string())?))
}

fn sealed_card(made: &Made, text: &str) -> Result<Sealed, String> {
    padded_card(DriveCard {
        version: CARD_VERSION,
        status: made.found.extraction.status.to_string(),
        labels: made.found.labels.clone(),
        thumb: made.thumb.clone(),
        text: text.to_string(),
        pad: Vec::new(),
    })
}

fn sealed_text(text: &str) -> Result<Sealed, String> {
    let mut long = DriveText {
        version: TEXT_VERSION,
        text: text.to_string(),
        pad: Vec::new(),
    };

    let plain = Zeroizing::new(seal_text(&long).map_err(|e| e.to_string())?);

    long.pad = vec![0; padding_for(plain.len())];

    Ok(Zeroizing::new(seal_text(&long).map_err(|e| e.to_string())?))
}

pub(super) fn sealed(made: &Made) -> Result<(Sealed, Option<Sealed>), String> {
    let text = made.found.extraction.text.as_str();

    if text.len() <= MAX_CARD_TEXT_BYTES {
        return Ok((sealed_card(made, text)?, None));
    }

    Ok((sealed_card(made, "")?, Some(sealed_text(text)?)))
}

fn stored(
    app: &AppHandle,
    vault: &Vault,
    job: &AttachmentJob,
    role: Role,
    sealed: &[u8],
) -> Result<Derived, String> {
    let id = store_new(app, vault, job.space, job.doc, sealed)?;

    Ok(Derived {
        of: job.file,
        role,
        blob: DerivedBlob {
            id,
            hash: content_hash(sealed),
        },
    })
}

fn forget_unrecorded(app: &AppHandle, vault: &Vault, space: Uuid, found: &[Derived]) {
    let Ok(dir) = part_files::folder(app) else {
        return;
    };

    for entry in found {
        let _ = vault.access(app, |store| store.forget_part(space, entry.blob.id));

        part_files::remove(&dir, entry.blob.id);
    }
}

fn record(app: &AppHandle, vault: &Vault, job: &AttachmentJob, made: &Made) -> Result<(), String> {
    let (card, text) = sealed(made)?;
    let mut found = vec![stored(app, vault, job, Role::Card, &card)?];

    if let Some(text) = text {
        match stored(app, vault, job, Role::Text, &text) {
            Ok(blob) => found.push(blob),
            Err(problem) => {
                forget_unrecorded(app, vault, job.space, &found);

                return Err(problem);
            }
        }
    }

    let recorded = vault.access(app, |store| {
        store.record_derived(job.space, job.doc, &found)
    });

    settled(app, vault, job, &found, recorded)
}

fn settled(
    app: &AppHandle,
    vault: &Vault,
    job: &AttachmentJob,
    found: &[Derived],
    recorded: Result<bool, String>,
) -> Result<(), String> {
    let (space, id) = (job.space, job.doc);

    if !matches!(recorded, Ok(true)) {
        forget_unrecorded(app, vault, space, found);

        return recorded.map(drop);
    }

    let _ = app.emit(CARD_CHANGED, ChangedCard { space, id });

    if for_space(vault, app, space).is_ok() {
        start_upload_soon(app, space);
        crate::sync::drive_sync::changed_locally(space);
    }

    Ok(())
}

fn was_tried(job: &AttachmentJob) -> bool {
    TRIED_THUMBNAILS
        .lock()
        .map_or(true, |tried| tried.contains(&(job.doc, job.file)))
}

fn mark_tried(job: &AttachmentJob) {
    let Ok(mut tried) = TRIED_THUMBNAILS.lock() else {
        return;
    };

    if tried.len() >= MAX_TRIED_THUMBNAILS {
        tried.clear();
    }

    tried.insert((job.doc, job.file));
}

async fn local_thumbnail(app: &AppHandle, vault: &Vault, job: &AttachmentJob) -> Option<Vec<u8>> {
    let parts = parts_of(app, vault, job.space, job.doc, job.file).ok()?;

    if parts.len() > MAX_TEXT_PARTS {
        mark_tried(job);

        return None;
    }

    let plain = local_revision_bytes(app, vault, job.space, job.doc, &parts).ok()??;
    let (handle, name) = (app.clone(), job.name.clone());

    mark_tried(job);
    let made = tauri::async_runtime::spawn_blocking(move || thumbnail(&handle, &plain, &name));

    made.await.ok().filter(|thumb| !thumb.is_empty())
}

async fn thumbed_card(
    app: &AppHandle,
    vault: &Vault,
    job: &AttachmentJob,
    card: DerivedBlob,
) -> Option<Sealed> {
    let sealed = derived_bytes(app, vault, job.space, job.doc, card, MAX_CARD_BYTES).await;
    let mut opened = open_card(&sealed.ok()?).ok()?;

    if !opened.thumb.is_empty() {
        return None;
    }

    opened.thumb = local_thumbnail(app, vault, job).await?;

    padded_card(opened).ok()
}

pub async fn complete_thumbnail(
    app: &AppHandle,
    vault: &Vault,
    job: AttachmentJob,
    card: DerivedBlob,
) {
    let _one = COMPLETING.lock().await;

    if !crate::platform::app_lifecycle::may_derive() || was_tried(&job) {
        return;
    }

    let Some(sealed) = thumbed_card(app, vault, &job, card).await else {
        return;
    };

    let Ok(fresh) = stored(app, vault, &job, Role::Card, &sealed) else {
        return;
    };

    let replaced = vault.access(app, |store| {
        store.replace_card(job.space, job.doc, card.id, &fresh)
    });
    let _ = settled(app, vault, &job, &[fresh], replaced);
}

pub async fn derive_locally(
    app: &AppHandle,
    vault: &Vault,
    job: &AttachmentJob,
    parts: &[Uuid],
) -> Found {
    let made = made_from_parts(app, vault, job, parts).await;

    if made.found.extraction.status != REMOTE {
        let _ = record(app, vault, job, &made);
    }

    made.found
}

#[cfg(test)]
mod tests;
