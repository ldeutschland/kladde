use super::local_drive;
use crate::{
    attachments::{
        downloads, encrypted_files::FILE_PART_BYTES, network::Rules, part_files,
        uploads::upload_marker,
    },
    notebook::vault::Vault,
    platform::storage::available_space,
    sync::stored_account::{UNCONFIRMED, for_space},
};

use kladde_store::{DRIVE, Store};
use kladde_sync::account::Access;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

use tauri::{AppHandle, Manager, State};
use uuid::Uuid;

pub const RESERVE: u64 = 1024 * 1024 * 1024;
pub const PART_ESTIMATE: u64 = FILE_PART_BYTES as u64 + 64 * 1024;
const MIN_CACHE: u64 = 64 * 1024 * 1024;
const MAX_CACHE: u64 = 1024 * 1024 * 1024 * 1024;
const PHONE_CACHE_CAP: u64 = 2_000_000_000;
const PHONE_FREE_SHARE: u64 = 10;
const MODE_KEY: &str = "drive-offline";
const CACHE_KEY: &str = "drive-cache";
const CELLULAR_KEY: &str = "drive-cellular";
const LOW_DATA_KEY: &str = "drive-low-data";
const ALL: &[u8] = b"all";
const MARKED: &[u8] = b"marked";
const ON: &[u8] = &[1];
const OFF: &[u8] = &[0];
const INVALID_SETTINGS: &str = "Invalid offline settings";
const NO_DRIVE: &str = "No Drive on this device";
const PHONE: bool = cfg!(target_os = "ios");
const RECONCILE_GAP: Duration = Duration::from_secs(2);

static RECONCILING: AtomicBool = AtomicBool::new(false);
static RECONCILE_AGAIN: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    All,
    Marked,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OfflineSettings {
    pub mode: Mode,
    pub cache: Option<u64>,
    pub cellular: bool,
    pub low_data: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Room {
    pub free: u64,
    pub cached: u64,
    pub budget: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Need {
    Open,
    Background,
    Hold,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fit {
    Keep,
    Pass,
    Full,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct OfflineUsage {
    offline: u64,
    cached: u64,
    budget: Option<u64>,
}

pub(super) struct Disk<'a> {
    pub dir: &'a Path,
    pub space: Uuid,
    pub uploaded: BTreeSet<Uuid>,
    pub free: u64,
    pub phone: bool,
}

pub(super) struct Evictable {
    id: Uuid,
    doc: Uuid,
    size: u64,
}

fn flag(store: &Store, key: &str, fallback: bool) -> Result<bool, kladde_store::Error> {
    Ok(match store.state(key)?.as_deref() {
        Some(ON) => true,
        Some(OFF) => false,
        _ => fallback,
    })
}

pub fn default_mode() -> Mode {
    if cfg!(target_os = "ios") {
        Mode::Marked
    } else {
        Mode::All
    }
}

fn stored_cache(value: Option<Vec<u8>>) -> Option<u64> {
    let bytes: [u8; 8] = value?.try_into().ok()?;

    Some(u64::from_le_bytes(bytes))
}

pub fn settings(store: &Store) -> Result<OfflineSettings, kladde_store::Error> {
    let rules = transfer_rules(store)?;
    let mode = match store.state(MODE_KEY)?.as_deref() {
        Some(ALL) => Mode::All,
        Some(MARKED) => Mode::Marked,
        _ => default_mode(),
    };

    Ok(OfflineSettings {
        mode,
        cache: stored_cache(store.state(CACHE_KEY)?),
        cellular: rules.cellular,
        low_data: rules.low_data,
    })
}

pub fn transfer_rules(store: &Store) -> Result<Rules, kladde_store::Error> {
    let fallback = Rules::default();

    Ok(Rules {
        cellular: flag(store, CELLULAR_KEY, fallback.cellular)?,
        low_data: flag(store, LOW_DATA_KEY, fallback.low_data)?,
    })
}

pub fn valid(settings: &OfflineSettings) -> bool {
    settings
        .cache
        .is_none_or(|bytes| bytes == 0 || (MIN_CACHE..=MAX_CACHE).contains(&bytes))
}

pub(super) fn save(store: &Store, settings: &OfflineSettings) -> Result<(), kladde_store::Error> {
    let mode = match settings.mode {
        Mode::All => ALL,
        Mode::Marked => MARKED,
    };

    store.set_state(MODE_KEY, mode)?;
    store.set_state(CELLULAR_KEY, if settings.cellular { ON } else { OFF })?;
    store.set_state(LOW_DATA_KEY, if settings.low_data { ON } else { OFF })?;

    match settings.cache {
        Some(bytes) => store.set_state(CACHE_KEY, &bytes.to_le_bytes()),
        None => store.clear_state(CACHE_KEY),
    }
}

pub fn budget(cache: Option<u64>, phone: bool, free: u64, cached: u64) -> Option<u64> {
    match cache {
        Some(0) => None,
        Some(bytes) => Some(bytes),
        None if phone => Some(PHONE_CACHE_CAP.min(free.saturating_add(cached) / PHONE_FREE_SHARE)),
        None => None,
    }
}

fn leaves_reserve(free: u64, incoming: u64) -> bool {
    free >= incoming.saturating_add(RESERVE)
}

fn fits(room: Room, incoming: u64, cached: bool) -> bool {
    let within = room
        .budget
        .is_none_or(|budget| room.cached.saturating_add(incoming) <= budget);

    leaves_reserve(room.free, incoming) && (!cached || within)
}

pub fn victims(room: Room, incoming: u64, cached: bool, candidates: &[u64]) -> Option<usize> {
    let mut room = room;

    for (evicted, size) in candidates.iter().enumerate() {
        if fits(room, incoming, cached) {
            return Some(evicted);
        }

        room.free = room.free.saturating_add(*size);
        room.cached = room.cached.saturating_sub(*size);
    }

    fits(room, incoming, cached).then_some(candidates.len())
}

fn protected_docs(
    store: &Store,
    space: Uuid,
    mode: Mode,
) -> Result<BTreeSet<Uuid>, kladde_store::Error> {
    let docs = match mode {
        Mode::All => store.drive_file_ids(space)?,
        Mode::Marked => store.pinned_files(space)?,
    };

    Ok(docs.into_iter().collect())
}

fn is_protected(
    store: &Store,
    space: Uuid,
    mode: Mode,
    doc: Uuid,
) -> Result<bool, kladde_store::Error> {
    match mode {
        Mode::All => store.has_drive_file(space, doc),
        Mode::Marked => store.is_pinned(space, doc),
    }
}

pub(super) fn uploaded_parts(
    store: &Store,
    access: &Access,
) -> Result<BTreeSet<Uuid>, kladde_store::Error> {
    let prefix = upload_marker(access, "");

    Ok(store
        .state_keys(&prefix)?
        .iter()
        .filter_map(|key| key.strip_prefix(&prefix)?.parse().ok())
        .collect())
}

fn disk<'a>(
    store: &Store,
    dir: &'a Path,
    access: &Access,
    free: u64,
) -> Result<Disk<'a>, kladde_store::Error> {
    Ok(Disk {
        dir,
        space: access.space,
        uploaded: uploaded_parts(store, access)?,
        free,
        phone: PHONE,
    })
}

pub(super) fn evictable(
    store: &Store,
    disk: &Disk<'_>,
    protected: &BTreeSet<Uuid>,
) -> Result<Vec<Evictable>, kladde_store::Error> {
    Ok(store
        .cached_parts(disk.space)?
        .into_iter()
        .filter(|part| !protected.contains(&part.doc) && disk.uploaded.contains(&part.id))
        .filter_map(|part| {
            let size = part_files::size(disk.dir, part.id)?;

            Some(Evictable {
                id: part.id,
                doc: part.doc,
                size,
            })
        })
        .collect())
}

fn evict(store: &Store, disk: &Disk<'_>, parts: &[Evictable]) -> Result<u64, kladde_store::Error> {
    let mut freed = 0_u64;

    for part in parts {
        store.forget_part(disk.space, part.id)?;
        part_files::remove(disk.dir, part.id);
        freed = freed.saturating_add(part.size);
    }

    Ok(freed)
}

fn is_drive(store: &Store, space: Uuid) -> Result<bool, kladde_store::Error> {
    Ok(store.root_kind(space)?.as_deref() == Some(DRIVE))
}

fn drive_access(app: &AppHandle, vault: &Vault, space: Uuid) -> Option<Access> {
    for_space(vault, app, space)
        .ok()
        .filter(|access| access.space == space)
}

fn free_space(dir: &Path) -> u64 {
    available_space(dir).unwrap_or(0)
}

pub fn make_room(app: &AppHandle, vault: &Vault, space: Uuid, doc: Uuid, need: Need) -> Fit {
    let Some(access) = drive_access(app, vault, space) else {
        return Fit::Keep;
    };

    let Ok(dir) = part_files::folder(app) else {
        return refused(need);
    };

    let free = free_space(&dir);

    vault
        .access(app, |store| room_for(store, &dir, &access, free, doc, need))
        .unwrap_or_else(|_| refused(need))
}

fn room_for(
    store: &Store,
    dir: &Path,
    access: &Access,
    free: u64,
    doc: Uuid,
    need: Need,
) -> Result<Fit, kladde_store::Error> {
    let space = access.space;

    if !is_drive(store, space)? || fits_as_is(store, space, free, PHONE, doc, need)? {
        return Ok(Fit::Keep);
    }

    fit_part(store, &disk(store, dir, access, free)?, doc, need)
}

fn fits_as_is(
    store: &Store,
    space: Uuid,
    free: u64,
    phone: bool,
    doc: Uuid,
    need: Need,
) -> Result<bool, kladde_store::Error> {
    if !leaves_reserve(free, PART_ESTIMATE) {
        return Ok(false);
    }

    let chosen = settings(store)?;
    let unbounded = budget(chosen.cache, phone, free, 0).is_none();

    if need == Need::Hold || unbounded {
        return Ok(true);
    }

    is_protected(store, space, chosen.mode, doc)
}

fn refused(need: Need) -> Fit {
    match need {
        Need::Open => Fit::Pass,
        Need::Background | Need::Hold => Fit::Full,
    }
}

fn room_of(disk: &Disk<'_>, cache: Option<u64>, candidates: &[Evictable]) -> Room {
    let cached = candidates.iter().map(|part| part.size).sum();

    Room {
        free: disk.free,
        cached,
        budget: budget(cache, disk.phone, disk.free, cached),
    }
}

fn sizes(candidates: &[Evictable]) -> Vec<u64> {
    candidates.iter().map(|part| part.size).collect()
}

pub(super) fn fit_part(
    store: &Store,
    disk: &Disk<'_>,
    doc: Uuid,
    need: Need,
) -> Result<Fit, kladde_store::Error> {
    if fits_as_is(store, disk.space, disk.free, disk.phone, doc, need)? {
        return Ok(Fit::Keep);
    }

    let chosen = settings(store)?;
    let protected = protected_docs(store, disk.space, chosen.mode)?;
    let candidates = evictable(store, disk, &protected)?;
    let room = room_of(disk, chosen.cache, &candidates);
    let cache = need != Need::Hold && !protected.contains(&doc);

    match victims(room, PART_ESTIMATE, cache, &sizes(&candidates)) {
        Some(count) => {
            evict(store, disk, &candidates[..count])?;

            Ok(Fit::Keep)
        }
        None => Ok(refused(need)),
    }
}

pub(super) fn trim(
    store: &Store,
    disk: &Disk<'_>,
    everything: bool,
) -> Result<u64, kladde_store::Error> {
    let chosen = settings(store)?;
    let protected = protected_docs(store, disk.space, chosen.mode)?;
    let candidates = evictable(store, disk, &protected)?;

    if everything {
        return evict(store, disk, &candidates);
    }

    let room = room_of(disk, chosen.cache, &candidates);
    let count = victims(room, 0, true, &sizes(&candidates)).unwrap_or(candidates.len());

    evict(store, disk, &candidates[..count])
}

fn plan(app: &AppHandle, vault: &Vault, space: Uuid) -> Result<(), String> {
    let access = for_space(vault, app, space);

    if access.as_ref().is_err_and(|problem| problem == UNCONFIRMED) {
        return Ok(());
    }

    let signed_in = access.is_ok_and(|access| access.space == space);

    vault.access(app, |store| {
        if !is_drive(store, space)? {
            return Ok(());
        }

        let wanted = if signed_in {
            store.offline_plan(space, settings(store)?.mode == Mode::All)?
        } else {
            Vec::new()
        };

        store.plan_downloads(space, &wanted)
    })?;
    downloads::wake();
    downloads::announce(app);

    Ok(())
}

fn reconcile_now(app: &AppHandle) {
    let vault = app.state::<Vault>();

    loop {
        RECONCILE_AGAIN.store(false, Ordering::SeqCst);

        if let Some(space) = local_drive(app, &vault) {
            let _ = plan(app, &vault, space);
        }

        if !RECONCILE_AGAIN.load(Ordering::SeqCst) {
            return;
        }

        std::thread::sleep(RECONCILE_GAP);
    }
}

pub fn reconcile(app: &AppHandle) {
    RECONCILE_AGAIN.store(true, Ordering::SeqCst);

    if RECONCILING.swap(true, Ordering::SeqCst) {
        return;
    }

    let app = app.clone();

    tauri::async_runtime::spawn_blocking(move || {
        reconcile_now(&app);
        RECONCILING.store(false, Ordering::SeqCst);

        if RECONCILE_AGAIN.load(Ordering::SeqCst) {
            reconcile(&app);
        }
    });
}

pub fn after_sync(app: &AppHandle, space: Uuid) {
    let vault = app.state::<Vault>();

    if vault
        .access(app, |store| is_drive(store, space))
        .unwrap_or(false)
    {
        reconcile(app);
    }
}

fn trimmed(app: &AppHandle, vault: &Vault, everything: bool) -> Result<u64, String> {
    let drive = local_drive(app, vault).ok_or(NO_DRIVE)?;
    let Some(access) = drive_access(app, vault, drive) else {
        return Ok(0);
    };

    let dir = part_files::folder(app)?;
    let free = free_space(&dir);
    let freed = vault.access(app, |store| {
        trim(store, &disk(store, &dir, &access, free)?, everything)
    })?;

    downloads::space_freed(app);

    Ok(freed)
}

pub(super) fn usage(store: &Store, disk: &Disk<'_>) -> Result<OfflineUsage, kladde_store::Error> {
    let chosen = settings(store)?;
    let protected = protected_docs(store, disk.space, chosen.mode)?;
    let candidates = evictable(store, disk, &protected)?;
    let room = room_of(disk, chosen.cache, &candidates);
    let offline = store
        .cached_parts(disk.space)?
        .iter()
        .filter(|part| protected.contains(&part.doc))
        .filter_map(|part| part_files::size(disk.dir, part.id))
        .sum();

    Ok(OfflineUsage {
        offline,
        cached: room.cached,
        budget: room.budget,
    })
}

#[tauri::command(async)]
pub fn drive_pins(app: AppHandle, vault: State<Vault>, space: Uuid) -> Result<Vec<Uuid>, String> {
    vault.read(&app, |store| store.direct_pins(space))
}

#[tauri::command(async)]
pub fn drive_pin(
    app: AppHandle,
    vault: State<Vault>,
    space: Uuid,
    docs: Vec<Uuid>,
    on: bool,
) -> Result<(), String> {
    vault.access(&app, |store| {
        store.pin(space, &docs, on)?;

        if on {
            store.clear_cancelled(&store.files_below(space, &docs)?)?;
        }

        Ok(())
    })?;
    reconcile(&app);
    super::finder::changed(space);

    Ok(())
}

#[tauri::command(async)]
pub fn drive_evict(
    app: AppHandle,
    vault: State<Vault>,
    space: Uuid,
    docs: Vec<Uuid>,
) -> Result<u64, String> {
    let access = drive_access(&app, &vault, space).ok_or(NO_DRIVE)?;
    let dir = part_files::folder(&app)?;
    let free = free_space(&dir);

    vault.access(&app, |store| store.pin(space, &docs, false))?;
    plan(&app, &vault, space)?;

    let freed = vault.access(&app, |store| {
        free_up(store, &disk(store, &dir, &access, free)?, &docs)
    })?;

    downloads::space_freed(&app);

    Ok(freed)
}

pub(super) fn free_up(
    store: &Store,
    disk: &Disk<'_>,
    docs: &[Uuid],
) -> Result<u64, kladde_store::Error> {
    let chosen = settings(store)?;
    let protected = protected_docs(store, disk.space, chosen.mode)?;
    let files: BTreeSet<Uuid> = store.files_below(disk.space, docs)?.into_iter().collect();
    let doomed: Vec<Evictable> = evictable(store, disk, &protected)?
        .into_iter()
        .filter(|part| files.contains(&part.doc))
        .collect();

    evict(store, disk, &doomed)
}

#[tauri::command(async)]
pub fn drive_offline_settings(
    app: AppHandle,
    vault: State<Vault>,
) -> Result<OfflineSettings, String> {
    vault.read(&app, settings)
}

#[tauri::command(async)]
pub fn drive_set_offline(
    app: AppHandle,
    vault: State<Vault>,
    settings: OfflineSettings,
) -> Result<(), String> {
    if !valid(&settings) {
        return Err(INVALID_SETTINGS.into());
    }

    vault.access(&app, |store| save(store, &settings))?;
    let _ = trimmed(&app, &vault, false);

    reconcile(&app);
    crate::attachments::uploads::restart(&app);
    crate::sync::live_watch::wake(&app);

    Ok(())
}

#[tauri::command(async)]
pub fn drive_clear_cache(app: AppHandle, vault: State<Vault>) -> Result<u64, String> {
    trimmed(&app, &vault, true)
}

#[tauri::command(async)]
pub fn drive_offline_usage(
    app: AppHandle,
    vault: State<Vault>,
) -> Result<Option<OfflineUsage>, String> {
    let Some(drive) = local_drive(&app, &vault) else {
        return Ok(None);
    };

    let Some(access) = drive_access(&app, &vault, drive) else {
        return Ok(Some(OfflineUsage {
            offline: 0,
            cached: 0,
            budget: None,
        }));
    };

    let dir = part_files::folder(&app)?;
    let free = free_space(&dir);

    vault
        .read(&app, |store| {
            usage(store, &disk(store, &dir, &access, free)?)
        })
        .map(Some)
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod scale_tests;
