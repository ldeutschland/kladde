use crate::{attachments::uploads::upload_marker, notebook::vault::Vault, platform::menu_bar};
use journal::{Journal, Marks};
use kladde_store::{DRIVE, Store};
use serde::Serialize;
use std::{
    path::PathBuf,
    sync::{LazyLock, Mutex},
    time::Duration,
};

use tauri::{AppHandle, Manager, async_runtime::JoinHandle};
use tokio::sync::Notify;
use uuid::Uuid;

const ENABLED_STATE: &str = "drive-finder";
const ENABLED_MARK: &[u8] = b"1";
const SOCKET: &str = "finder.sock";
const SETTLE: Duration = Duration::from_millis(300);
const TIDY_PAUSE: Duration = Duration::from_secs(15 * 60);
const RECONNECT_PAUSES: [Duration; 3] = [
    Duration::ZERO,
    Duration::from_secs(3),
    Duration::from_secs(15),
];
const NOT_AVAILABLE: &str = "Finder integration unavailable";
const NO_DRIVE: &str = "No Drive on this device";

pub(super) struct Running {
    space: Uuid,
    root: PathBuf,
    journal: Journal,
    tasks: Vec<JoinHandle<()>>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FinderStatus {
    available: bool,
    enabled: bool,
    allowed: bool,
    evict_days: u32,
}

static RUNNING: LazyLock<Mutex<Option<Running>>> = LazyLock::new(Mutex::default);
static CHANGED: LazyLock<Notify> = LazyLock::new(Notify::new);

fn with_running<T>(work: impl FnOnce(&mut Running) -> T) -> Option<T> {
    RUNNING.lock().ok()?.as_mut().map(work)
}

fn with_journal<T>(work: impl FnOnce(&Journal) -> T) -> Option<T> {
    with_running(|running| {
        if !running.journal.is_read() {
            CHANGED.notify_one();

            return None;
        }

        Some(work(&running.journal))
    })
    .flatten()
}

pub fn keeps_running() -> bool {
    with_running(|_| ()).is_some()
}

pub fn changed(space: Uuid) {
    if with_running(|running| running.space == space) == Some(true) {
        CHANGED.notify_one();
    }
}

pub fn window_started() {
    requests::give_up_claimed();
    recheck();
}

pub fn recheck() {
    if keeps_running() {
        CHANGED.notify_one();
    }
}

fn followed_space(app: &AppHandle, vault: &Vault, space: Uuid) -> Option<Uuid> {
    let kind = vault.read(app, |store| store.root_kind(space)).ok()?;

    if kind.as_deref() == Some(DRIVE) {
        return Some(space);
    }

    super::local_drive(app, vault)
}

fn refresh(app: &AppHandle) {
    let vault = app.state::<Vault>();
    let Some(current) = with_running(|running| running.space) else {
        return;
    };

    let Some(space) = followed_space(app, &vault, current) else {
        return;
    };

    let sent =
        super::storage::drive_access(app, &vault, space).map(|access| upload_marker(&access, ""));
    let read = vault.read(app, |store| {
        let marks = Marks {
            pins: store.direct_pins(space)?.into_iter().collect(),
            unsent: match &sent {
                Some(prefix) => store.unsent_files(space, prefix)?,
                None => Default::default(),
            },
        };

        Ok((store.drive_tree(space)?, store.drive_trash(space)?, marks))
    });
    let Ok((entries, trashed, marks)) = read else {
        return;
    };

    let mut items = journal::placed(entries, &marks);

    items.extend(journal::placed_in_trash(trashed, &marks));
    let absorbed = with_running(|running| {
        running.space = space;

        running.journal.absorb(items)
    });

    if absorbed == Some(true) {
        native::signal();
    }
}

async fn watch(app: AppHandle) {
    loop {
        CHANGED.notified().await;
        tokio::time::sleep(SETTLE).await;
        refresh(&app);
    }
}

async fn tidy(root: PathBuf) {
    loop {
        tokio::time::sleep(TIDY_PAUSE).await;
        let _ = exchange::prepare(&root);
    }
}

async fn reconnect() {
    for pause in RECONNECT_PAUSES {
        tokio::time::sleep(pause).await;
        native::reconnect();
    }

    native::retry();
}

fn launch(app: &AppHandle, space: Uuid) -> Result<(), String> {
    let root = native::group_folder().ok_or(NOT_AVAILABLE)?;

    exchange::prepare(&root)?;
    let listener = server::listen(&root.join(SOCKET))?;
    let tasks = vec![
        tauri::async_runtime::spawn(server::serve(app.clone(), listener)),
        tauri::async_runtime::spawn(watch(app.clone())),
        tauri::async_runtime::spawn(tidy(root.clone())),
        tauri::async_runtime::spawn(eviction::run(app.clone())),
        tauri::async_runtime::spawn(reconnect()),
    ];

    let running = Running {
        space,
        root,
        journal: Journal::default(),
        tasks,
    };

    if let Some(earlier) = RUNNING.lock().map_err(|_| NOT_AVAILABLE)?.replace(running) {
        halt(earlier);
    }

    refresh(app);
    native::signal();
    menu_bar::refresh();

    Ok(())
}

fn halt(running: Running) {
    for task in &running.tasks {
        task.abort();
    }

    let _ = std::fs::remove_file(running.root.join(SOCKET));
}

fn is_enabled(app: &AppHandle) -> bool {
    app.state::<Vault>()
        .read(app, |store| store.has_state(ENABLED_STATE))
        .unwrap_or(false)
}

fn remember(app: &AppHandle, enabled: bool) -> Result<(), String> {
    app.state::<Vault>().access(app, |store| match enabled {
        true => store.set_state(ENABLED_STATE, ENABLED_MARK),
        false => store.clear_state(ENABLED_STATE),
    })
}

pub(crate) fn keep_enabled(live: &Store, staged: &Store) -> Result<(), kladde_store::Error> {
    match live.has_state(ENABLED_STATE)? {
        true => staged.set_state(ENABLED_STATE, ENABLED_MARK),
        false => staged.clear_state(ENABLED_STATE),
    }
}

async fn enable(app: &AppHandle) -> Result<(), String> {
    let space = super::local_drive(app, &app.state::<Vault>()).ok_or(NO_DRIVE)?;

    if native::group_folder().is_none() || !native::set_domain(true).await {
        return Err(NOT_AVAILABLE.into());
    }

    launch(app, space)?;

    remember(app, true)
}

pub async fn disable(app: &AppHandle) -> Result<(), String> {
    if let Some(running) = RUNNING.lock().map_err(|_| NOT_AVAILABLE)?.take() {
        halt(running);
    }

    menu_bar::refresh();

    let root = native::group_folder();

    if root.is_none() && !is_enabled(app) {
        return Ok(());
    }

    native::set_domain(false).await;

    if let Some(root) = root {
        exchange::clear(&root);
    }

    remember(app, false)
}

async fn resume(app: AppHandle) {
    if !is_enabled(&app) {
        return;
    }

    let launched = super::local_drive(&app, &app.state::<Vault>())
        .ok_or_else(|| NO_DRIVE.to_string())
        .and_then(|space| launch(&app, space));

    if let Err(problem) = launched {
        eprintln!("Finder integration paused: {problem}");
    }
}

pub fn start(app: AppHandle) {
    tauri::async_runtime::spawn(resume(app));
}

pub fn closing() {
    if !keeps_running() {
        return;
    }

    if let Some(reason) = menu_bar::closed_reason() {
        native::disconnect(&reason);
    }
}

#[tauri::command]
pub async fn drive_finder_status(app: AppHandle) -> Result<FinderStatus, String> {
    let enabled = is_enabled(&app);
    let evict_days = app.state::<Vault>().read(&app, eviction::days)?;

    Ok(FinderStatus {
        available: native::group_folder().is_some(),
        enabled,
        allowed: !enabled || native::allowed().await,
        evict_days,
    })
}

#[tauri::command(async)]
pub fn drive_finder_set_eviction(app: AppHandle, days: u32) -> Result<(), String> {
    eviction::set_days(&app, days)
}

#[tauri::command]
pub async fn drive_finder_set(app: AppHandle, enabled: bool) -> Result<(), String> {
    if enabled {
        enable(&app).await
    } else {
        disable(&app).await
    }
}

#[tauri::command]
pub fn drive_finder_reveal() {
    native::reveal();
}

#[tauri::command]
pub fn drive_finder_open_settings() {
    native::open_settings();
}

mod changes;
mod eviction;
mod exchange;
mod journal;
mod native;
pub mod requests;
mod server;

#[cfg(test)]
mod tests;
