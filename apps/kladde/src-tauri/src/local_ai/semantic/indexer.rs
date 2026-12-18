use super::{INDEX_KEY, chunks, controls, engine};

use crate::{
    local_ai::models::{self, SEARCH_MODEL},
    notebook::vault::Vault,
};

use kladde_store::{DRIVE, EmbeddedPassage, PassageSource};
use std::{
    sync::Mutex,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use tauri::{AppHandle, Manager};
use tokio::sync::Notify;
use uuid::Uuid;

const SETTLE_SECONDS: i64 = 30;
const MAX_DRIVE_TEXT_PASSAGES: usize = 8;
const PASS_PAUSE: Duration = Duration::from_secs(60);
const FAILURE_PAUSE: Duration = Duration::from_secs(600);

static WORK: Notify = Notify::const_new();
static WORKING: Mutex<Option<Uuid>> = Mutex::new(None);
static FAILURE: Mutex<Option<(String, Instant)>> = Mutex::new(None);

pub fn wake() {
    WORK.notify_one();
}

pub(super) fn working_on(space: Uuid) -> bool {
    WORKING.lock().is_ok_and(|working| *working == Some(space))
}

fn set_working(space: Option<Uuid>) {
    if let Ok(mut working) = WORKING.lock() {
        *working = space;
    }
}

pub(super) fn failure() -> Option<String> {
    FAILURE
        .lock()
        .ok()
        .and_then(|failure| failure.as_ref().map(|(reason, _)| reason.clone()))
}

fn set_failure(failure: Option<String>) {
    if let Ok(mut stored) = FAILURE.lock() {
        *stored = failure.map(|reason| (reason, Instant::now()));
    }
}

fn backing_off() -> bool {
    FAILURE.lock().is_ok_and(|failure| {
        failure
            .as_ref()
            .is_some_and(|(_, at)| at.elapsed() < FAILURE_PAUSE)
    })
}

pub(super) fn clear_failure() {
    set_failure(None);
}

fn interrupted(epoch: u64) -> bool {
    controls::paused() || controls::epoch() != epoch
}

fn worth_embedding(text: &str) -> Vec<(u32, String)> {
    chunks::passages(text)
        .into_iter()
        .filter(|(_, text)| chunks::meaningful(text))
        .collect()
}

pub(super) fn drive_passages(source: &PassageSource) -> Vec<(u32, String)> {
    let mut found: Vec<(u32, String)> = worth_embedding(&source.text)
        .into_iter()
        .take(MAX_DRIVE_TEXT_PASSAGES)
        .collect();

    if chunks::meaningful(&source.title) {
        found.push((0, chunks::plain(&source.title)));
    }

    found
}

fn source_passages(source: &PassageSource, drive: bool) -> Vec<(u32, String)> {
    if drive {
        return drive_passages(source);
    }

    let found = worth_embedding(&source.text);

    if !found.is_empty() || source.file.is_some() {
        return found;
    }

    worth_embedding(&source.title)
}

fn embedded_passages(
    app: &AppHandle,
    source: &PassageSource,
    drive: bool,
    epoch: u64,
) -> Result<Option<Vec<EmbeddedPassage>>, String> {
    let title = chunks::shown_title(&source.title);
    let mut embedded = Vec::new();

    for (start, text) in source_passages(source, drive) {
        if interrupted(epoch) {
            return Ok(None);
        }

        let vector = engine::embedded(app, &format!("title: {title} | text: {text}"))?;

        embedded.push(EmbeddedPassage {
            start,
            text,
            vector: engine::vector_bytes(&vector),
        });
    }

    Ok(Some(embedded))
}

fn now_seconds() -> i64 {
    let elapsed = SystemTime::now().duration_since(UNIX_EPOCH);

    elapsed.map_or(0, |time| time.as_secs() as i64)
}

fn index_next(
    app: &AppHandle,
    vault: &Vault,
    space: Uuid,
    drive: bool,
    epoch: u64,
) -> Result<bool, String> {
    let settled = now_seconds() - SETTLE_SECONDS;
    let next = vault.access(app, |store| {
        store.next_passage_source(space, INDEX_KEY, settled)
    })?;
    let Some(source) = next else {
        return Ok(false);
    };

    let digest = chunks::digest(INDEX_KEY, &source);

    if source.digest.as_deref() == Some(digest.as_str()) {
        vault.access(app, |store| store.keep_passages(&source, INDEX_KEY))?;

        return Ok(true);
    }

    let Some(passages) = embedded_passages(app, &source, drive, epoch)? else {
        return Ok(false);
    };

    vault.access(app, |store| {
        if controls::epoch() != epoch {
            return Ok(());
        }

        store.replace_passages(&source, INDEX_KEY, &digest, &passages)
    })?;

    Ok(true)
}

fn index_space(app: &AppHandle, vault: &Vault, space: Uuid, epoch: u64) -> Result<(), String> {
    let kind = vault.access(app, |store| store.root_kind(space))?;
    let drive = kind.as_deref() == Some(DRIVE);

    while !interrupted(epoch) && controls::enabled(app, vault, space) {
        if !index_next(app, vault, space, drive, epoch)? {
            return Ok(());
        }
    }

    Ok(())
}

fn enabled_spaces(app: &AppHandle, vault: &Vault) -> Result<Vec<Uuid>, String> {
    let spaces = vault.access(app, |store| store.roots())?;
    let (enabled, disabled): (Vec<Uuid>, Vec<Uuid>) = spaces
        .into_iter()
        .map(|(space, _, _)| space)
        .partition(|space| controls::enabled(app, vault, *space));

    for space in disabled {
        vault.access(app, |store| store.clear_space_passages(space))?;
    }

    Ok(enabled)
}

fn index_spaces(app: &AppHandle, vault: &Vault, epoch: u64) -> Result<(), String> {
    vault.access(app, |store| store.drop_orphan_passages())?;
    let mut indexed = Ok(());

    for space in enabled_spaces(app, vault)? {
        set_working(Some(space));
        let result = index_space(app, vault, space, epoch);

        set_working(None);
        indexed = indexed.and(result);
    }

    indexed
}

fn index_pending(app: &AppHandle) {
    let epoch = controls::epoch();
    let ready = crate::local_ai::SUPPORTED && models::installed(app, &SEARCH_MODEL).is_some();

    controls::load_pause(app);

    if !ready || controls::paused() || backing_off() {
        return;
    }

    let indexed = index_spaces(app, &app.state::<Vault>(), epoch);

    if controls::epoch() != epoch {
        return;
    }

    match indexed {
        Ok(()) if !controls::paused() => clear_failure(),
        Ok(()) => {}
        Err(error) => set_failure(Some(error)),
    }
}

pub async fn index(app: AppHandle) {
    loop {
        tokio::select! {
            _ = WORK.notified() => {}
            _ = tokio::time::sleep(PASS_PAUSE) => {}
        }

        let worker = app.clone();
        let _ = tauri::async_runtime::spawn_blocking(move || index_pending(&worker)).await;

        if controls::away() {
            engine::release();
        } else {
            engine::release_idle();
        }
    }
}
