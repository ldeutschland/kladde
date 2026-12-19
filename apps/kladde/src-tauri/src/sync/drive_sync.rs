use super::{
    document_sync::run_sync,
    icloud::uses_icloud,
    stored_account::{for_space, syncs_here},
};

use crate::{
    attachments::uploads::{self, upload_marker},
    drive::local_drive,
    notebook::vault::Vault,
};

use kladde_sync::{
    engine::Report,
    watch::{Notice, Watch},
};

use serde::Serialize;
use std::{
    collections::BTreeMap,
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use tauri::{AppHandle, Emitter, Manager};
use tokio::{
    sync::{Notify, mpsc},
    time::Instant,
};

use uuid::Uuid;

const PUSH_DELAY: Duration = Duration::from_millis(800);
const REMOTE_DELAY: Duration = Duration::from_millis(150);
const PARTS_FIRST: Duration = Duration::from_secs(10);
const PART_CHECK: Duration = Duration::from_millis(250);
const FULL_EVERY: Duration = Duration::from_secs(5 * 60);
const IDLE_CHECK: Duration = Duration::from_secs(60);
const RETRY_SECONDS: [u64; 6] = [2, 5, 10, 30, 60, 120];
const MAX_HINTS: usize = 4096;
const NOTICE_BACKLOG: usize = 256;
const STATUS_EVENT: &str = "drive-sync";
const SYNC_PREFIX: &str = "sync:";
const UNKNOWN_PROBLEM: &str = "unknown";
const OFFLINE: &str = "offline";
const PROGRESS_STEP: usize = 10;

static WAKE: Notify = Notify::const_new();
static RETRY: Notify = Notify::const_new();
static RECHECK: AtomicBool = AtomicBool::new(false);
static FOLLOWED: Mutex<Option<Uuid>> = Mutex::new(None);
static LIVE: AtomicBool = AtomicBool::new(false);
static STATUS: Mutex<DriveSyncStatus> = Mutex::new(DriveSyncStatus::idle());

struct Gathered {
    hints: Vec<(Uuid, i64)>,
    full: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct DriveSyncStatus {
    space: Option<Uuid>,
    syncing: bool,
    stopped: Option<String>,
    waiting: usize,
    at: Option<i64>,
    pulled: usize,
    pulling: usize,
}

impl DriveSyncStatus {
    const fn idle() -> Self {
        Self {
            space: None,
            syncing: false,
            stopped: None,
            waiting: 0,
            at: None,
            pulled: 0,
            pulling: 0,
        }
    }

    fn restart_progress(&mut self) {
        self.pulled = 0;
        self.pulling = 0;
    }

    fn count_pulled(&mut self) -> bool {
        self.pulled += 1;

        self.pulled.is_multiple_of(PROGRESS_STEP) || self.pulled == self.pulling
    }
}

struct Live;

impl Live {
    fn begin() -> Self {
        LIVE.store(true, Ordering::SeqCst);

        Self
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        LIVE.store(false, Ordering::SeqCst);
    }
}

fn unix_millis() -> i64 {
    let elapsed = SystemTime::now().duration_since(UNIX_EPOCH);

    elapsed.map_or(0, |time| {
        i64::try_from(time.as_millis()).unwrap_or(i64::MAX)
    })
}

fn publish(app: &AppHandle, change: impl FnOnce(&mut DriveSyncStatus)) {
    publish_if(app, |status| {
        change(status);

        true
    });
}

fn publish_if(app: &AppHandle, change: impl FnOnce(&mut DriveSyncStatus) -> bool) {
    let snapshot = {
        let Ok(mut status) = STATUS.lock() else {
            return;
        };

        if !change(&mut status) {
            return;
        }

        status.clone()
    };

    let _ = app.emit(STATUS_EVENT, snapshot);
}

fn waiting_changes(app: &AppHandle, space: Uuid) -> usize {
    let vault = app.state::<Vault>();

    vault
        .access(app, |store| store.outbox(space))
        .map_or(0, |ids| ids.len())
}

fn stopped_code(outcome: &Result<Report, String>) -> Option<String> {
    match outcome {
        Ok(report) => report.stopped.map(str::to_owned),
        Err(problem) => Some(
            problem
                .strip_prefix(SYNC_PREFIX)
                .unwrap_or(UNKNOWN_PROBLEM)
                .to_owned(),
        ),
    }
}

pub(super) fn syncing(app: &AppHandle, space: Uuid) {
    if follows(space) {
        publish(app, |status| {
            status.syncing = true;
            status.restart_progress();
        });
    }
}

pub(super) fn pulling(app: &AppHandle, space: Uuid, docs: usize) {
    if follows(space) {
        publish(app, |status| status.pulling += docs);
    }
}

pub(super) fn pulled(app: &AppHandle, space: Uuid) {
    if follows(space) {
        publish_if(app, DriveSyncStatus::count_pulled);
    }
}

pub(super) fn finished(app: &AppHandle, space: Uuid, outcome: &Result<Report, String>) {
    if !follows(space) {
        return;
    }

    let waiting = waiting_changes(app, space);
    let stopped = stopped_code(outcome);

    publish(app, |status| {
        status.syncing = false;
        status.waiting = waiting;
        status.restart_progress();

        if stopped.is_none() {
            status.at = Some(unix_millis());
        }

        status.stopped = stopped;
    });
}

pub fn went_offline(app: &AppHandle) {
    if followed().is_some() {
        publish(app, |status| {
            status.syncing = false;
            status.stopped = Some(OFFLINE.to_owned());
            status.restart_progress();
        });
    }
}

pub fn retry_now(space: Uuid) {
    if follows(space) && !LIVE.load(Ordering::SeqCst) {
        wake();
    }
}

#[tauri::command]
pub fn drive_sync_status() -> DriveSyncStatus {
    STATUS
        .lock()
        .map_or_else(|_| DriveSyncStatus::idle(), |status| status.clone())
}

pub fn start(app: AppHandle) {
    tauri::async_runtime::spawn(follow(app));
}

pub fn wake() {
    RECHECK.store(true, Ordering::SeqCst);
    WAKE.notify_one();
    RETRY.notify_one();
}

pub fn notice_drive() {
    if followed().is_none() {
        wake();
    }
}

pub fn changed_locally(space: Uuid) {
    if follows(space) {
        WAKE.notify_one();
    }
}

pub fn followed() -> Option<Uuid> {
    *FOLLOWED.lock().ok()?
}

pub fn follows(space: Uuid) -> bool {
    followed() == Some(space)
}

fn set_followed(app: &AppHandle, space: Option<Uuid>) {
    let Ok(mut followed) = FOLLOWED.lock() else {
        return;
    };

    if *followed == space {
        return;
    }

    *followed = space;
    drop(followed);
    publish(app, |status| {
        *status = DriveSyncStatus {
            space,
            ..DriveSyncStatus::idle()
        };
    });
}

fn synced_drive(app: &AppHandle) -> Option<Uuid> {
    let vault = app.state::<Vault>();
    let space = local_drive(app, &vault)?;

    syncs_here(&vault, app, space).ok()?.then_some(space)
}

async fn follow(app: AppHandle) {
    let mut failures = 0;

    loop {
        let Some(space) = synced_drive(&app) else {
            set_followed(&app, None);
            pause(IDLE_CHECK).await;
            continue;
        };

        set_followed(&app, Some(space));

        if follow_space(&app, space, &mut failures).await.is_err() {
            failures += 1;
            pause(retry_delay(failures)).await;
        }
    }
}

async fn pause(duration: Duration) {
    let _ = tokio::time::timeout(duration, RETRY.notified()).await;
}

fn retry_delay(failures: usize) -> Duration {
    let base = RETRY_SECONDS[failures.clamp(1, RETRY_SECONDS.len()) - 1] * 1000;
    let jitter = rand::random::<u64>() % (base / 4 + 1);

    Duration::from_millis(base + jitter)
}

async fn follow_space(app: &AppHandle, space: Uuid, failures: &mut usize) -> Result<(), ()> {
    RECHECK.store(false, Ordering::SeqCst);
    let listening = watched(app, space).await;

    push(app, space, true).await?;
    let mut notices = listening?;

    *failures = 0;
    let _live = Live::begin();
    let mut full_at = Instant::now() + FULL_EVERY;

    loop {
        tokio::select! {
            notice = notices.recv() => {
                let Some(notice) = notice else {
                    return Err(());
                };

                let gathered = gathered(notice, &mut notices).await;

                synced(app, space, gathered.full, &gathered.hints).await?;
            }
            () = WAKE.notified() => {
                tokio::time::sleep(PUSH_DELAY).await;

                if synced_drive(app) != Some(space) {
                    return Ok(());
                }

                let full = RECHECK.swap(false, Ordering::SeqCst);

                push(app, space, full).await?;
            }
            () = tokio::time::sleep_until(full_at) => {
                synced(app, space, true, &[]).await?;
                full_at = Instant::now() + FULL_EVERY;
            }
        }
    }
}

async fn push(app: &AppHandle, space: Uuid, full: bool) -> Result<(), ()> {
    uploads::start_upload(app, space);

    if !full {
        parts_first(app, space).await;
    }

    synced(app, space, full, &[]).await
}

async fn parts_first(app: &AppHandle, space: Uuid) {
    let vault = app.state::<Vault>();
    let Ok(access) = for_space(&vault, app, space) else {
        return;
    };

    let sent = upload_marker(&access, "");
    let deadline = Instant::now() + PARTS_FIRST;

    drop(access);

    while Instant::now() < deadline && uploads::may_upload(app, space) {
        let waiting = vault.access(app, |store| store.outbox_waits_for_parts(space, &sent));

        if !waiting.unwrap_or(false) {
            return;
        }

        tokio::time::sleep(PART_CHECK).await;
    }
}

async fn synced(app: &AppHandle, space: Uuid, full: bool, hints: &[(Uuid, i64)]) -> Result<(), ()> {
    match run_sync(app, space, full, hints).await {
        Ok(report) if report.stopped.is_none() => Ok(()),
        _ => Err(()),
    }
}

fn quiet() -> mpsc::Receiver<Notice> {
    let (sender, receiver) = mpsc::channel(NOTICE_BACKLOG);

    tauri::async_runtime::spawn(async move { sender.closed().await });

    receiver
}

async fn watched(app: &AppHandle, space: Uuid) -> Result<mpsc::Receiver<Notice>, ()> {
    let vault = app.state::<Vault>();
    let access = for_space(&vault, app, space).map_err(|_| ())?;

    if uses_icloud(&vault, app).map_err(|_| ())? {
        return Ok(quiet());
    }

    let watch = Watch::open(&access).await.map_err(|_| ())?;
    let (sender, receiver) = mpsc::channel(NOTICE_BACKLOG);

    drop(access);
    tauri::async_runtime::spawn(forward(watch, sender));

    Ok(receiver)
}

async fn forward(mut watch: Watch, sender: mpsc::Sender<Notice>) {
    loop {
        let notice = tokio::select! {
            () = sender.closed() => return,
            notice = watch.next() => notice,
        };

        let Ok(notice) = notice else {
            return;
        };

        if sender.send(notice).await.is_err() {
            return;
        }
    }
}

async fn gathered(first: Notice, notices: &mut mpsc::Receiver<Notice>) -> Gathered {
    let mut hints = BTreeMap::new();
    let mut full = false;
    let until = Instant::now() + REMOTE_DELAY;
    let mut notice = Some(first);

    while let Some(heard) = notice {
        match heard {
            Notice::Changed { doc, seq } => {
                let known = hints.entry(doc).or_insert(seq);

                *known = (*known).max(seq);
            }
            Notice::Removed(_) => full = true,
        }

        notice = tokio::time::timeout_at(until, notices.recv())
            .await
            .ok()
            .flatten();
    }

    Gathered {
        full: full || hints.len() > MAX_HINTS,
        hints: hints.into_iter().collect(),
    }
}
