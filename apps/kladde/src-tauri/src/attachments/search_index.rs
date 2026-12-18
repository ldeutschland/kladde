use super::{
    file_reading::{DerivedError, FileReadError, file_bytes, is_offline, keep_offline, parts_of},
    part_files, shared_texts,
    text_and_previews::{self, Extraction},
    uploads::{processed, start_upload},
};

use crate::{
    drive::derive::{self, Found},
    local_ai::semantic::controls::{IndexProgress, index_progress},
    notebook::vault::Vault,
    platform::app_lifecycle::may_derive,
    sync::stored_account::for_space,
};

use futures_util::{StreamExt, stream::FuturesUnordered};
use kladde_files::image_labels::searchable;
use kladde_store::{AttachmentJob, DRIVE, DrivePlan, Recognized, SearchHit, Store};
use serde::Serialize;
use std::{collections::BTreeSet, sync::Mutex, time::Duration};
use tauri::{AppHandle, Manager, State};
use tokio::sync::Notify;
use uuid::Uuid;
use zeroize::Zeroizing;

static WORK: Notify = Notify::const_new();
static CARRIED: Mutex<Vec<Carried>> = Mutex::new(Vec::new());
const MAX_CARRIED: usize = 8;
const BACKFILL_ROUND: u32 = 200;
const OFFLINE_RETRY_SECONDS: u32 = 60;
const MISSING_RETRY_SECONDS: u32 = 900;
const DERIVE_LATER_SECONDS: u32 = 300;
const SLOW_RETRY_SECONDS: u32 = 3600;
const PROCESSING_LIMIT: Duration = Duration::from_secs(5 * 60);
const IDLE_CHECK: Duration = Duration::from_secs(60);

#[cfg(target_os = "ios")]
const WORKERS: usize = 2;

#[cfg(not(target_os = "ios"))]
const WORKERS: usize = 4;

pub fn wake() {
    WORK.notify_one();
}

struct Carried {
    doc: Uuid,
    parts: Vec<Uuid>,
    status: &'static str,
    text: Zeroizing<String>,
}

pub fn carry_text(doc: Uuid, parts: Vec<Uuid>, status: &'static str, text: Zeroizing<String>) {
    let Ok(mut carried) = CARRIED.lock() else {
        return;
    };

    carried.retain(|item| item.doc != doc || item.parts != parts);
    carried.push(Carried {
        doc,
        parts,
        status,
        text,
    });

    let surplus = carried.len().saturating_sub(MAX_CARRIED);

    carried.drain(..surplus);
}

pub fn carried(doc: Uuid, parts: &[Uuid]) -> Option<Extraction> {
    let mut carried = CARRIED.lock().ok()?;
    let at = carried
        .iter()
        .position(|item| item.doc == doc && item.parts == parts)?;
    let item = carried.remove(at);

    Some(Extraction::new(item.status, item.text.to_string()))
}

fn carried_text(app: &AppHandle, vault: &Vault, job: &AttachmentJob) -> Option<Extraction> {
    let parts = parts_of(app, vault, job.space, job.doc, job.file).ok()?;

    carried(job.doc, &parts)
}

const MEDIA_SUFFIXES: [&str; 14] = [
    ".m4a", ".mp3", ".wav", ".aac", ".ogg", ".oga", ".flac", ".caf", ".mp4", ".m4v", ".mov",
    ".webm", ".mkv", ".avi",
];

fn plays_media(name: &str) -> bool {
    let name = name.to_lowercase();

    MEDIA_SUFFIXES.iter().any(|suffix| name.ends_with(suffix))
}

enum Indexed {
    Extracted(Extraction),
    KeptOffline,
    Unreadable,
    Unavailable,
}

async fn index_media(app: &AppHandle, vault: &Vault, job: &AttachmentJob) -> Indexed {
    match keep_offline(app, vault, job.space, job.doc, job.file).await {
        Ok(()) => Indexed::KeptOffline,
        Err(FileReadError::Invalid) => Indexed::Unreadable,
        Err(FileReadError::Unavailable(_)) => Indexed::Unavailable,
    }
}

async fn index_text(app: &AppHandle, vault: &Vault, job: &AttachmentJob) -> Indexed {
    if let Some(carried) = carried_text(app, vault, job) {
        return Indexed::Extracted(carried);
    }

    let stored = is_offline(app, vault, job.space, job.doc, job.file);

    if !matches!(stored, Ok(true))
        && let Some(received) = shared_texts::received_text(app, vault, job).await
    {
        return Indexed::Extracted(received);
    }

    let name = job.name.clone();

    match file_bytes(app, vault, job.space, job.doc, job.file).await {
        Ok(bytes) => {
            let extracted =
                tokio::task::spawn_blocking(move || text_and_previews::extract(&bytes, &name));

            extracted
                .await
                .map_or(Indexed::Unreadable, Indexed::Extracted)
        }
        Err(FileReadError::Invalid) => Indexed::Unreadable,
        Err(FileReadError::Unavailable(_)) => Indexed::Unavailable,
    }
}

fn record(
    store: &mut Store,
    job: &AttachmentJob,
    indexed: Indexed,
) -> Result<(), kladde_store::Error> {
    match indexed {
        Indexed::Extracted(result) => store.finish_attachment(job, result.status, &result.text),
        Indexed::KeptOffline => store.finish_attachment(job, "unsupported", ""),
        Indexed::Unreadable => store.finish_attachment(job, "unreadable", ""),
        Indexed::Unavailable => store.defer_attachment(job),
    }
}

enum DriveIndexed {
    Done(Found),
    Later(u32),
}

fn drive_plan(app: &AppHandle, vault: &Vault, job: &AttachmentJob) -> Result<DrivePlan, String> {
    let dir = part_files::folder(app)?;

    vault.with(app, |store| derive::plan(store, &dir, job))
}

async fn index_drive_file(app: &AppHandle, vault: &Vault, job: &AttachmentJob) -> DriveIndexed {
    let Ok(plan) = drive_plan(app, vault, job) else {
        return DriveIndexed::Later(OFFLINE_RETRY_SECONDS);
    };

    match plan {
        DrivePlan::Remote => DriveIndexed::Done(Found::empty("remote")),
        DrivePlan::Derive(_) if !may_derive() => DriveIndexed::Later(DERIVE_LATER_SECONDS),
        DrivePlan::Derive(parts) => {
            DriveIndexed::Done(derive::derive_locally(app, vault, job, &parts).await)
        }
        DrivePlan::Read(blobs) => match derive::read(app, vault, job, blobs).await {
            Ok(found) => DriveIndexed::Done(found),
            Err(DerivedError::Missing) => DriveIndexed::Later(MISSING_RETRY_SECONDS),
            Err(DerivedError::Unavailable) => DriveIndexed::Later(OFFLINE_RETRY_SECONDS),
            Err(DerivedError::Invalid) => DriveIndexed::Done(Found::empty("unreadable")),
        },
    }
}

fn record_drive(
    store: &mut Store,
    job: &AttachmentJob,
    indexed: DriveIndexed,
) -> Result<(), kladde_store::Error> {
    match indexed {
        DriveIndexed::Done(found) => {
            let words = searchable(&found.labels);
            let recognized = Recognized {
                status: found.extraction.status,
                text: &found.extraction.text,
                labels: &found.labels,
                words: &words,
            };

            store.finish_drive_file(job, &recognized)
        }
        DriveIndexed::Later(seconds) => store.defer_drive_file(job, seconds),
    }
}

fn is_drive_job(app: &AppHandle, vault: &Vault, job: &AttachmentJob) -> bool {
    vault
        .access(app, |store| store.root_kind(job.space))
        .is_ok_and(|kind| kind.as_deref() == Some(DRIVE))
}

fn backfill_drive(app: &AppHandle, vault: &Vault) {
    while let Ok(true) = vault.access(app, |store| store.backfill_drive(BACKFILL_ROUND)) {}
}

type JobKey = (Uuid, Uuid);

enum Worked {
    Done,
    Shared(Uuid),
    Failed,
}

async fn timed_drive_file(app: &AppHandle, vault: &Vault, job: &AttachmentJob) -> DriveIndexed {
    tokio::time::timeout(PROCESSING_LIMIT, index_drive_file(app, vault, job))
        .await
        .unwrap_or(DriveIndexed::Later(SLOW_RETRY_SECONDS))
}

async fn index_drive_job(app: &AppHandle, vault: &Vault, job: &AttachmentJob) -> Worked {
    let indexed = timed_drive_file(app, vault, job).await;

    if vault
        .access(app, |store| record_drive(store, job, indexed))
        .is_err()
    {
        return Worked::Failed;
    }

    processed(app, job.space, job.doc);
    crate::local_ai::semantic::wake();

    Worked::Done
}

async fn index_page_job(app: &AppHandle, vault: &Vault, job: &AttachmentJob) -> Worked {
    let indexed = if plays_media(&job.name) {
        index_media(app, vault, job).await
    } else {
        index_text(app, vault, job).await
    };

    let shared =
        matches!(&indexed, Indexed::Extracted(found) if shared_texts::is_shared(found.status));

    if vault
        .access(app, |store| record(store, job, indexed))
        .is_err()
    {
        return Worked::Failed;
    }

    crate::local_ai::semantic::wake();

    match shared {
        true => Worked::Shared(job.space),
        false => Worked::Done,
    }
}

async fn index_job(app: &AppHandle, vault: &Vault, job: AttachmentJob) -> (JobKey, Worked) {
    let worked = match is_drive_job(app, vault, &job) {
        true => index_drive_job(app, vault, &job).await,
        false => index_page_job(app, vault, &job).await,
    };

    ((job.doc, job.file), worked)
}

fn next_free(app: &AppHandle, vault: &Vault, busy: &BTreeSet<JobKey>) -> Option<AttachmentJob> {
    vault
        .access(app, |store| store.next_attachments(WORKERS * 2))
        .ok()?
        .into_iter()
        .find(|job| !busy.contains(&(job.doc, job.file)))
}

async fn index_due(app: &AppHandle, vault: &Vault) -> BTreeSet<Uuid> {
    let mut running = FuturesUnordered::new();
    let mut busy = BTreeSet::new();
    let mut shareable = BTreeSet::new();
    let mut failed = false;

    loop {
        while !failed && running.len() < WORKERS {
            let Some(job) = next_free(app, vault, &busy) else {
                break;
            };

            busy.insert((job.doc, job.file));
            running.push(index_job(app, vault, job));
        }

        let Some((key, worked)) = running.next().await else {
            return shareable;
        };

        busy.remove(&key);

        match worked {
            Worked::Done => {}
            Worked::Shared(space) => {
                shareable.insert(space);
            }
            Worked::Failed => failed = true,
        }
    }
}

pub async fn index_files(app: AppHandle) {
    WORK.notified().await;
    let vault = app.state::<Vault>();

    loop {
        backfill_drive(&app, &vault);
        let shareable = index_due(&app, &vault).await;

        share_found_texts(&app, &vault, shareable);

        tokio::select! {
            _ = WORK.notified() => {}
            _ = tokio::time::sleep(IDLE_CHECK) => {}
        }
    }
}

fn share_found_texts(app: &AppHandle, vault: &Vault, spaces: BTreeSet<Uuid>) {
    for space in spaces {
        if for_space(vault, app, space).is_ok() {
            start_upload(app, space);
        }
    }
}

#[derive(Serialize)]
pub struct SearchResults {
    hits: Vec<SearchHit>,
    pending: u32,
}

#[tauri::command(async)]
pub fn search_content(
    app: AppHandle,
    vault: State<Vault>,
    space: Uuid,
    query: String,
    parent: Option<Uuid>,
) -> Result<SearchResults, String> {
    vault.read(&app, |store| {
        Ok(SearchResults {
            hits: store.search_content(space, &query, parent)?,
            pending: store.pending_attachments(space)?,
        })
    })
}

#[derive(Serialize)]
pub struct DriveIndexing {
    files: usize,
    meaning: Option<IndexProgress>,
}

#[tauri::command(async)]
pub fn drive_indexing(
    app: AppHandle,
    vault: State<Vault>,
    space: Uuid,
) -> Result<DriveIndexing, String> {
    let files = vault.read(&app, |store| store.processing_files(space))?;

    Ok(DriveIndexing {
        files: files.len(),
        meaning: index_progress(&app, &vault, space),
    })
}
