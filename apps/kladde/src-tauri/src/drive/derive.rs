use super::quick_look::thumbnail_of_bytes;
use crate::{
    attachments::{
        encrypted_files::{content_hash, store_new, stored_in},
        file_reading::{DerivedError, derived_bytes, local_revision_bytes},
        part_files, search_index,
        text_and_previews::{self, Extraction},
        uploads::start_upload,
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

use std::path::Path;
use tauri::AppHandle;
use uuid::Uuid;
use zeroize::Zeroizing;

pub const MAX_TEXT_PARTS: usize = 16;
pub const MAX_IMAGE_PARTS: usize = 8;
const THUMB_EDGES: [usize; 3] = [384, 288, 192];
const STATUSES: [&str; 4] = ["ready", "partial", "unsupported", "unreadable"];
const REMOTE: &str = "remote";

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
    let small = parts <= MAX_IMAGE_PARTS;
    let labels = if small {
        text_and_previews::image_labels(bytes)
    } else {
        Vec::new()
    };

    Made {
        found: Found {
            extraction: carried.unwrap_or_else(|| text_and_previews::extract(bytes, name)),
            labels,
        },
        thumb: if small {
            thumbnail(app, bytes, name)
        } else {
            Vec::new()
        },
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

    if parts.len() > MAX_IMAGE_PARTS
        && let Some(extraction) = carried
    {
        return text_only(extraction);
    }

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

fn sealed_card(made: &Made, text: &str) -> Result<Sealed, String> {
    let mut card = DriveCard {
        version: CARD_VERSION,
        status: made.found.extraction.status.to_string(),
        labels: made.found.labels.clone(),
        thumb: made.thumb.clone(),
        text: text.to_string(),
        pad: Vec::new(),
    };

    let plain = Zeroizing::new(seal_card(&card).map_err(|e| e.to_string())?);

    card.pad = vec![0; padding_for(plain.len())];

    Ok(Zeroizing::new(seal_card(&card).map_err(|e| e.to_string())?))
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
        found.push(stored(app, vault, job, Role::Text, &text)?);
    }

    let recorded = vault.access(app, |store| {
        store.record_derived(job.space, job.doc, &found)
    });

    if !matches!(recorded, Ok(true)) {
        forget_unrecorded(app, vault, job.space, &found);

        return recorded.map(drop);
    }

    if for_space(vault, app, job.space).is_ok() {
        start_upload(app, job.space);
        crate::sync::drive_sync::changed_locally(job.space);
    }

    Ok(())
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
