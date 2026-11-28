use crate::local_ai::{
    embedding::Embedder,
    models::{self, SEARCH_MODEL},
};

use std::{
    sync::{Mutex, MutexGuard},
    time::{Duration, Instant},
};

use tauri::AppHandle;

const IDLE: Duration = Duration::from_secs(300);

static EMBEDDER: Mutex<Option<Loaded>> = Mutex::new(None);

struct Loaded {
    embedder: Embedder,
    used: Instant,
}

fn slot() -> MutexGuard<'static, Option<Loaded>> {
    EMBEDDER
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[cfg(target_os = "ios")]
pub fn release() {
    if let Ok(mut slot) = EMBEDDER.try_lock() {
        *slot = None;
    }
}

pub(super) fn release_idle() {
    if let Ok(mut slot) = EMBEDDER.try_lock()
        && slot
            .as_ref()
            .is_some_and(|loaded| loaded.used.elapsed() > IDLE)
    {
        *slot = None;
    }
}

pub(super) fn drop_engine() {
    *slot() = None;
}

fn load(app: &AppHandle) -> Result<Embedder, String> {
    let model = models::installed(app, &SEARCH_MODEL).ok_or("missing")?;
    let cache = crate::local_ai::cache_folder(app)?;

    std::fs::create_dir_all(&cache).map_err(|_| "storage")?;

    Embedder::load(&crate::local_ai::library()?, &model, &cache)
}

pub(super) fn embedded(app: &AppHandle, text: &str) -> Result<Vec<f32>, String> {
    let mut slot = slot();

    if slot.is_none() {
        *slot = Some(Loaded {
            embedder: load(app)?,
            used: Instant::now(),
        });
    }

    let loaded = slot.as_mut().ok_or("unavailable")?;

    loaded.used = Instant::now();

    loaded.embedder.embed(text)
}

pub(super) fn vector_bytes(vector: &[f32]) -> Vec<u8> {
    vector
        .iter()
        .flat_map(|value| value.to_le_bytes())
        .collect()
}
