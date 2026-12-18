use super::{is_drive_file, status};
use crate::{
    attachments::{
        downloads::unix_now,
        file_reading::{FileReadError, hold_revision},
        part_files,
    },
    notebook::vault::Vault,
};

use kladde_store::{
    FileState, KEPT, Limits, MAX_KEPT_PARTS, MAX_KEPT_REVISIONS, MAX_REVISION_PARTS,
    PRUNE_GRACE_SECONDS, PruneRun, Store, file_state,
};

use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};

use tauri::{AppHandle, Emitter, Manager, State};
use tokio::sync::Notify;
use uuid::Uuid;

const PASS_EVERY: Duration = Duration::from_secs(60 * 60);
const FULL_EVERY: Duration = Duration::from_secs(24 * 60 * 60);
const WOKEN_AFTER: Duration = Duration::from_secs(5 * 60);
const LOCKED_RETRY: Duration = Duration::from_secs(60);
const SAVED_SLACK_SECONDS: i64 = 60;
const MAX_SHOWN: usize = 5_000;
const PRUNE_CHUNK: usize = 256;
const UNAVAILABLE: &str = "Drive unavailable";
const NOT_A_FILE: &str = "Not a Drive file";
const UNKNOWN_VERSION: &str = "Unknown version";
const INVALID_SIZE: &str = "Invalid file size";

static WAKE: Notify = Notify::const_new();
static PASSES: LazyLock<Mutex<HashMap<Uuid, Pass>>> = LazyLock::new(Mutex::default);

#[derive(Clone, Copy)]
struct Pass {
    at: Instant,
    since: i64,
    full: Instant,
}

#[derive(Clone, Copy)]
enum Scope {
    Full,
    Since(i64),
}

#[derive(Clone, Serialize)]
struct ChangedDoc {
    space: Uuid,
    id: Uuid,
}

#[derive(Deserialize)]
pub struct Shown {
    doc: Uuid,
    revision: Uuid,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct CurrentView {
    id: Uuid,
    #[serde(rename = "type")]
    media: String,
    size: u64,
    modified: i64,
    at: i64,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct HeadView {
    doc: Uuid,
    current: Option<CurrentView>,
    heads: usize,
    known: bool,
}

#[cfg(feature = "native-acceptance")]
fn grace() -> i64 {
    std::env::var("KLADDE_QA_GRACE_SECONDS")
        .ok()
        .and_then(|value| value.parse::<i64>().ok())
        .map_or(PRUNE_GRACE_SECONDS, |seconds| {
            seconds.clamp(60, PRUNE_GRACE_SECONDS)
        })
}

#[cfg(not(feature = "native-acceptance"))]
fn grace() -> i64 {
    PRUNE_GRACE_SECONDS
}

fn last_pass(space: Uuid) -> Option<Pass> {
    PASSES.lock().ok()?.get(&space).copied()
}

fn scope_of(last: Option<Pass>) -> Scope {
    match last {
        Some(pass) if pass.full.elapsed() < FULL_EVERY => {
            Scope::Since(pass.since.saturating_sub(SAVED_SLACK_SECONDS))
        }
        _ => Scope::Full,
    }
}

fn remember_pass(space: Uuid, last: Option<Pass>, scope: Scope, now: i64) {
    let full = match (scope, last) {
        (Scope::Since(_), Some(pass)) => pass.full,
        _ => Instant::now(),
    };

    if let Ok(mut passes) = PASSES.lock() {
        passes.insert(
            space,
            Pass {
                at: Instant::now(),
                since: now,
                full,
            },
        );
    }
}

fn docs_in(store: &Store, space: Uuid, scope: Scope) -> Result<Vec<Uuid>, kladde_store::Error> {
    match scope {
        Scope::Full => store.drive_files(space),
        Scope::Since(since) => store.drive_files_saved_since(space, since),
    }
}

fn announce<'a>(app: &AppHandle, space: Uuid, docs: impl IntoIterator<Item = &'a Uuid>) {
    let mut changed = false;

    for id in docs {
        changed = true;
        let _ = app.emit("sync-doc", ChangedDoc { space, id: *id });
    }

    if changed {
        crate::sync::drive_sync::changed_locally(space);
        super::finder::changed(space);
    }
}

fn remove_files(app: &AppHandle, erased: &[Uuid]) {
    let Ok(dir) = part_files::folder(app) else {
        return;
    };

    for id in erased {
        part_files::remove(&dir, *id);
    }
}

fn prune_in_chunks(
    app: &AppHandle,
    vault: &Vault,
    space: Uuid,
    run: &PruneRun,
    changed: &mut Vec<Uuid>,
) -> Result<(), String> {
    for docs in run.docs.chunks(PRUNE_CHUNK) {
        let chunk = PruneRun { docs, ..*run };
        let pruned = vault.access(app, |store| store.prune_drive(space, &chunk))?;

        changed.extend(pruned.into_keys());
    }

    Ok(())
}

fn clean_up(
    app: &AppHandle,
    vault: &Vault,
    space: Uuid,
    run: &PruneRun,
    changed: &mut Vec<Uuid>,
) -> Result<(), String> {
    prune_in_chunks(app, vault, space, run, changed)?;
    changed.extend(vault.access(app, |store| store.sweep_drive(space, run))?);
    let erased = vault.access(app, |store| store.erase_due(space, run.now))?;

    remove_files(app, &erased);

    Ok(())
}

fn prune_space(app: &AppHandle, vault: &Vault, space: Uuid) -> Result<(), String> {
    let last = last_pass(space);
    let scope = scope_of(last);
    let now = unix_now();
    let docs = vault.access(app, |store| docs_in(store, space, scope))?;
    let run = PruneRun {
        now,
        grace: grace(),
        limits: KEPT,
        docs: &docs,
    };

    let mut changed = Vec::new();
    let cleaned = clean_up(app, vault, space, &run, &mut changed);

    announce(app, space, &changed);
    cleaned?;
    remember_pass(space, last, scope, now);

    Ok(())
}

fn pass(app: &AppHandle) -> Result<(), String> {
    let vault = app.state::<Vault>();
    let found = status(app, &vault)?;
    let Some(space) = found.local.filter(|_| !found.off) else {
        return Ok(());
    };

    if last_pass(space).is_some_and(|pass| pass.at.elapsed() < WOKEN_AFTER) {
        return Ok(());
    }

    prune_space(app, &vault, space)
}

pub async fn run(app: AppHandle) {
    loop {
        let worker = app.clone();
        let outcome = tauri::async_runtime::spawn_blocking(move || pass(&worker)).await;
        let wait = match outcome {
            Ok(Ok(())) => PASS_EVERY,
            _ => LOCKED_RETRY,
        };

        tokio::select! {
            () = WAKE.notified() => {}
            () = tokio::time::sleep(wait) => {}
        }
    }
}

pub fn after_sync() {
    WAKE.notify_one();
}

pub(super) fn has_room(state: &FileState, parts: usize) -> bool {
    let listed: usize = state.revisions.iter().map(|r| r.parts.len()).sum();

    state.revisions.len() < MAX_KEPT_REVISIONS && listed.saturating_add(parts) <= MAX_KEPT_PARTS
}

fn room_limits(parts: usize) -> Limits {
    Limits {
        revisions: MAX_KEPT_REVISIONS - 1,
        parts: MAX_KEPT_PARTS.saturating_sub(parts),
    }
}

fn file_of(store: &Store, space: Uuid, doc: Uuid) -> Result<FileState, kladde_store::Error> {
    let note = store
        .get(doc)?
        .filter(|note| note.space == space)
        .ok_or(kladde_store::Error::Invalid)?;

    file_state(&note.data)
}

fn make_room(app: &AppHandle, space: Uuid, doc: Uuid, parts: usize) -> Result<bool, String> {
    let vault = app.state::<Vault>();

    if !vault.access(app, |store| is_drive_file(store, space, doc))? {
        return Err(NOT_A_FILE.into());
    }

    let docs = [doc];
    let run = PruneRun {
        now: unix_now(),
        grace: grace(),
        limits: room_limits(parts),
        docs: &docs,
    };

    let pruned = vault.access(app, |store| store.prune_drive(space, &run))?;

    announce(app, space, pruned.keys());

    vault.access(app, |store| {
        Ok(has_room(&file_of(store, space, doc)?, parts))
    })
}

#[tauri::command]
pub async fn drive_prune_file(
    app: AppHandle,
    space: Uuid,
    doc: Uuid,
    parts: usize,
) -> Result<bool, String> {
    if parts == 0 || parts > MAX_REVISION_PARTS {
        return Err(INVALID_SIZE.into());
    }

    tauri::async_runtime::spawn_blocking(move || make_room(&app, space, doc, parts))
        .await
        .map_err(|_| UNAVAILABLE)?
}

fn delete_versions(
    app: &AppHandle,
    space: Uuid,
    doc: Uuid,
    revision: Uuid,
) -> Result<Vec<Uuid>, String> {
    let vault = app.state::<Vault>();
    let pruned = vault.access(app, |store| {
        store.delete_versions(space, doc, revision, unix_now(), grace())
    })?;

    announce(app, space, [&doc]);

    Ok(pruned.revisions.into_iter().collect())
}

#[tauri::command]
pub async fn drive_delete_versions(
    app: AppHandle,
    space: Uuid,
    doc: Uuid,
    revision: Uuid,
) -> Result<Vec<Uuid>, String> {
    tauri::async_runtime::spawn_blocking(move || delete_versions(&app, space, doc, revision))
        .await
        .map_err(|_| UNAVAILABLE)?
}

#[tauri::command]
pub async fn drive_fetch_revision(
    app: AppHandle,
    vault: State<'_, Vault>,
    space: Uuid,
    doc: Uuid,
    revision: Uuid,
) -> Result<(), String> {
    let listed = vault.access(&app, |store| {
        Ok(is_drive_file(store, space, doc)? && store.file_parts(space, doc, revision)?.is_some())
    })?;

    if !listed {
        return Err(UNKNOWN_VERSION.into());
    }

    hold_revision(&app, &vault, space, doc, revision)
        .await
        .map_err(FileReadError::reason)
}

pub(super) fn head_view(state: &FileState, shown: &Shown) -> Option<HeadView> {
    let known = state.revisions.iter().any(|r| r.id == shown.revision);

    if state.heads.len() < 2 && state.current == Some(shown.revision) {
        return None;
    }

    let current = state.revisions.iter().find(|r| Some(r.id) == state.current);

    Some(HeadView {
        doc: shown.doc,
        current: current.map(|revision| CurrentView {
            id: revision.id,
            media: revision.media.clone(),
            size: revision.size,
            modified: revision.modified,
            at: revision.at,
        }),
        heads: state.heads.len(),
        known,
    })
}

fn heads(app: &AppHandle, space: Uuid, files: &[Shown]) -> Result<Vec<HeadView>, String> {
    let vault = app.state::<Vault>();

    vault.access(app, |store| {
        if store.root_kind(space)?.as_deref() != Some(kladde_store::DRIVE) {
            return Err(kladde_store::Error::Invalid);
        }

        Ok(files
            .iter()
            .filter_map(|shown| {
                let state = file_of(store, space, shown.doc).ok()?;

                head_view(&state, shown)
            })
            .collect())
    })
}

#[tauri::command]
pub async fn drive_heads(
    app: AppHandle,
    space: Uuid,
    files: Vec<Shown>,
) -> Result<Vec<HeadView>, String> {
    if files.len() > MAX_SHOWN {
        return Err(UNAVAILABLE.into());
    }

    tauri::async_runtime::spawn_blocking(move || heads(&app, space, &files))
        .await
        .map_err(|_| UNAVAILABLE)?
}

#[cfg(test)]
mod tests;
