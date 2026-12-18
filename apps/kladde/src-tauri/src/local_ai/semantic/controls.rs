use super::{INDEX_KEY, engine, indexer};

use crate::{
    local_ai::models::{self, SEARCH_MODEL},
    notebook::vault::Vault,
};

use serde::Serialize;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use tauri::{AppHandle, Manager, State};
use uuid::Uuid;

const SETTING_PREFIX: &str = "semantic:";
const PAUSED_KEY: &str = "semantic-paused";
const ON: &[u8] = b"1";
const UNKNOWN_SPACE: &str = "Unknown notebook";

static PAUSED: AtomicBool = AtomicBool::new(false);
static AWAY: AtomicBool = AtomicBool::new(false);
static EPOCH: AtomicU64 = AtomicU64::new(0);

fn setting_key(space: Uuid) -> String {
    format!("{SETTING_PREFIX}{space}")
}

fn flag(app: &AppHandle, vault: &Vault, key: &str) -> bool {
    vault
        .access(app, |store| store.state(key))
        .ok()
        .flatten()
        .is_some_and(|value| value == ON)
}

fn store_flag(app: &AppHandle, vault: &Vault, key: &str, on: bool) -> Result<(), String> {
    vault.access(app, |store| {
        if on {
            store.set_state(key, ON)
        } else {
            store.clear_state(key)
        }
    })
}

fn known_space(app: &AppHandle, vault: &Vault, space: Uuid) -> Result<(), String> {
    let spaces = vault.access(app, |store| store.roots())?;

    if spaces.iter().any(|(id, _, _)| *id == space) {
        Ok(())
    } else {
        Err(UNKNOWN_SPACE.into())
    }
}

pub(super) fn enabled(app: &AppHandle, vault: &Vault, space: Uuid) -> bool {
    flag(app, vault, &setting_key(space))
}

pub(super) fn load_pause(app: &AppHandle) {
    let paused = flag(app, &app.state::<Vault>(), PAUSED_KEY);

    PAUSED.store(paused, Ordering::Release);
}

pub(super) fn paused() -> bool {
    PAUSED.load(Ordering::Acquire) || away()
}

pub(super) fn away() -> bool {
    AWAY.load(Ordering::Acquire)
}

#[cfg(target_os = "ios")]
pub fn leave() {
    AWAY.store(true, Ordering::Release);
    engine::release();
}

#[cfg(target_os = "ios")]
pub fn come_back() {
    AWAY.store(false, Ordering::Release);
    indexer::wake();
}

pub(super) fn epoch() -> u64 {
    EPOCH.load(Ordering::Acquire)
}

fn discard_running_work() {
    EPOCH.fetch_add(1, Ordering::AcqRel);
}

fn clear_space(app: &AppHandle, vault: &Vault, space: Uuid) -> Result<(), String> {
    discard_running_work();

    vault.access(app, |store| store.clear_space_passages(space))
}

pub fn forget(app: &AppHandle) -> Result<(), String> {
    discard_running_work();
    std::thread::spawn(engine::drop_engine);
    indexer::clear_failure();

    app.state::<Vault>()
        .access(app, |store| store.clear_passages())
}

#[derive(Serialize)]
pub struct IndexProgress {
    done: u32,
    total: u32,
}

pub fn index_progress(app: &AppHandle, vault: &Vault, space: Uuid) -> Option<IndexProgress> {
    if paused() || !indexer::working_on(space) {
        return None;
    }

    let progress = vault
        .read(app, |store| store.passage_progress(space, INDEX_KEY))
        .ok()?;

    Some(IndexProgress {
        done: progress.done,
        total: progress.total,
    })
}

#[derive(Serialize)]
pub struct SemanticStatus {
    supported: bool,
    enabled: bool,
    paused: bool,
    installed: bool,
    phase: &'static str,
    done: u32,
    total: u32,
    passages: u32,
    failure: String,
}

fn phase(status: &SemanticStatus, working: bool) -> &'static str {
    match status {
        SemanticStatus {
            supported: false, ..
        } => "unsupported",
        SemanticStatus { enabled: false, .. } => "off",
        SemanticStatus {
            installed: false, ..
        } => "model",
        SemanticStatus { paused: true, .. } => "paused",
        _ if !status.failure.is_empty() => "failed",
        _ if working => "indexing",
        SemanticStatus { done, total, .. } if done < total => "waiting",
        _ => "ready",
    }
}

#[tauri::command(async)]
pub fn semantic_status(
    app: AppHandle,
    vault: State<Vault>,
    space: Uuid,
) -> Result<SemanticStatus, String> {
    let progress = vault.access(&app, |store| store.passage_progress(space, INDEX_KEY))?;
    let mut status = SemanticStatus {
        supported: models::search_supported(),
        enabled: enabled(&app, &vault, space),
        paused: flag(&app, &vault, PAUSED_KEY),
        installed: models::installed(&app, &SEARCH_MODEL).is_some(),
        phase: "",
        done: progress.done,
        total: progress.total,
        passages: progress.passages,
        failure: indexer::failure().unwrap_or_default(),
    };

    status.phase = phase(&status, indexer::working_on(space));

    Ok(status)
}

#[tauri::command(async)]
pub fn semantic_set(
    app: AppHandle,
    vault: State<Vault>,
    space: Uuid,
    enabled: bool,
) -> Result<(), String> {
    known_space(&app, &vault, space)?;

    if enabled && !models::search_supported() {
        return Err("device".into());
    }

    store_flag(&app, &vault, &setting_key(space), enabled)?;

    if !enabled {
        clear_space(&app, &vault, space)?;
    }

    indexer::wake();

    Ok(())
}

#[tauri::command(async)]
pub fn semantic_pause(app: AppHandle, vault: State<Vault>, paused: bool) -> Result<(), String> {
    store_flag(&app, &vault, PAUSED_KEY, paused)?;
    PAUSED.store(paused, Ordering::Release);

    if !paused {
        indexer::clear_failure();
        indexer::wake();
    }

    Ok(())
}

#[tauri::command(async)]
pub fn semantic_rebuild(app: AppHandle, vault: State<Vault>, space: Uuid) -> Result<(), String> {
    known_space(&app, &vault, space)?;

    if !enabled(&app, &vault, space) {
        return Err("Semantic search is off".into());
    }

    clear_space(&app, &vault, space)?;
    indexer::clear_failure();
    indexer::wake();

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn status() -> SemanticStatus {
        SemanticStatus {
            supported: true,
            enabled: true,
            paused: false,
            installed: true,
            phase: "",
            done: 3,
            total: 3,
            passages: 5,
            failure: String::new(),
        }
    }

    #[test]
    fn the_phase_names_the_first_thing_that_blocks_the_index() {
        assert_eq!(phase(&status(), false), "ready");
        assert_eq!(phase(&status(), true), "indexing");
        assert_eq!(
            phase(
                &SemanticStatus {
                    done: 1,
                    ..status()
                },
                false
            ),
            "waiting"
        );
        assert_eq!(
            phase(
                &SemanticStatus {
                    failure: "x".into(),
                    ..status()
                },
                true
            ),
            "failed"
        );
        assert_eq!(
            phase(
                &SemanticStatus {
                    paused: true,
                    failure: "x".into(),
                    ..status()
                },
                true
            ),
            "paused"
        );
        assert_eq!(
            phase(
                &SemanticStatus {
                    installed: false,
                    ..status()
                },
                false
            ),
            "model"
        );
        assert_eq!(
            phase(
                &SemanticStatus {
                    enabled: false,
                    installed: false,
                    ..status()
                },
                false
            ),
            "off"
        );
        assert_eq!(
            phase(
                &SemanticStatus {
                    supported: false,
                    ..status()
                },
                false
            ),
            "unsupported"
        );
    }
}
