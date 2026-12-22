use crate::{
    attachments::part_files,
    drive::finder::keep_enabled,
    notebook::vault::{self, Vault},
    platform::storage::{available_space, exclude_from_backup},
    sync::{SyncState, sign_out::keep_sign_in},
};

use kladde_store::{SnapshotContents, Store, snapshot_contents, snapshot_parts, verify_snapshot};
use serde::Serialize;
use std::{
    cmp::Reverse,
    collections::{BTreeSet, HashSet},
    fs::{self, File},
    path::{Path, PathBuf},
    sync::Mutex,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use tauri::{AppHandle, Manager, State};
use uuid::Uuid;

const FOLDER: &str = "snapshots";
const SUFFIX: &str = ".snapshot";
const PARTIAL: &str = ".partial";
const STAGED: &str = "notebook.db.restoring";
const JOURNALS: [&str; 3] = ["-journal", "-wal", "-shm"];
const MAX_ID_CHARS: usize = 40;
const HOUR_MS: i64 = 60 * 60 * 1000;
const DAY_MS: i64 = 24 * HOUR_MS;
const WEEK_MS: i64 = 7 * DAY_MS;
const KEEP_ALL_FOR: i64 = DAY_MS;
const KEEP_DAILY_FOR: i64 = 7 * DAY_MS;
const KEEP_WEEKLY_FOR: i64 = 5 * WEEK_MS;
const DUE_AFTER: i64 = DAY_MS;
const KEPT_AFTER_JUMP: usize = 12;
const FIRST_CHECK: Duration = Duration::from_secs(60);
const CHECK_EVERY: Duration = Duration::from_secs(30 * 60);
const SPACE_RESERVE: u64 = 512 * 1024 * 1024;
const UNAVAILABLE: &str = "Snapshots unavailable";
const UNKNOWN: &str = "Unknown snapshot";
const BUSY: &str = "The notebook is busy, try again in a moment";
const NO_ROOM: &str = "Not enough free storage for a snapshot";
const COPY_FAILED: &str = "The snapshot could not be written";
const DAMAGED: &str = "The notebook database is damaged";
const SNAPSHOT_DAMAGED: &str = "This snapshot is damaged";
const EMPTY: &str = "There is no notebook to keep yet";
const SWAP_FAILED: &str = "The notebook could not be replaced";

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "kebab-case")]
enum Kind {
    Daily,
    Manual,
    BeforeRestore,
}

impl Kind {
    const ALL: [Kind; 3] = [Kind::Daily, Kind::Manual, Kind::BeforeRestore];

    fn word(self) -> &'static str {
        match self {
            Kind::Daily => "daily",
            Kind::Manual => "manual",
            Kind::BeforeRestore => "before-restore",
        }
    }

    fn parse(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.word() == word)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Name {
    time: i64,
    kind: Kind,
}

impl Name {
    fn now(kind: Kind) -> Self {
        Self {
            time: now_ms(),
            kind,
        }
    }

    fn id(self) -> String {
        format!("{}-{}", self.time, self.kind.word())
    }

    fn file(self) -> String {
        self.id() + SUFFIX
    }

    fn parse(id: &str) -> Option<Self> {
        let (time, kind) = id.split_once('-').filter(|_| id.len() <= MAX_ID_CHARS)?;
        let digits = !time.is_empty() && time.bytes().all(|b| b.is_ascii_digit());
        let name = Self {
            time: time.parse().ok().filter(|_| digits)?,
            kind: Kind::parse(kind)?,
        };

        Some(name).filter(|name| name.id() == id)
    }

    fn from_file(file: &str) -> Option<Self> {
        Self::parse(file.strip_suffix(SUFFIX)?)
    }
}

#[derive(Serialize)]
pub struct Snapshot {
    id: String,
    time: i64,
    kind: Kind,
    bytes: u64,
    contents: Option<SnapshotContents>,
}

#[derive(Serialize)]
pub struct Overview {
    snapshots: Vec<Snapshot>,
    problem: Option<String>,
}

#[derive(Default)]
pub struct Snapshots {
    busy: Mutex<()>,
    problem: Mutex<Option<String>>,
}

impl Snapshots {
    fn remember(&self, outcome: &Result<(), String>) {
        if let Ok(mut problem) = self.problem.lock() {
            *problem = outcome.as_ref().err().cloned();
        }
    }

    fn problem(&self) -> Option<String> {
        self.problem.lock().ok().and_then(|problem| problem.clone())
    }
}

fn now_ms() -> i64 {
    let elapsed = SystemTime::now().duration_since(UNIX_EPOCH);

    elapsed.map_or(0, |time| {
        i64::try_from(time.as_millis()).unwrap_or(i64::MAX)
    })
}

fn snapshot_folder(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = vault::folder(app)?.join(FOLDER);

    fs::create_dir_all(&dir).map_err(|_| UNAVAILABLE)?;
    exclude_from_backup(&dir);

    Ok(dir)
}

fn listed(dir: &Path) -> Result<Vec<Name>, String> {
    let mut names: Vec<Name> = fs::read_dir(dir)
        .map_err(|_| UNAVAILABLE)?
        .filter_map(|entry| {
            let entry = entry.ok()?;

            entry.file_type().ok()?.is_file().then_some(())?;

            Name::from_file(entry.file_name().to_str()?)
        })
        .collect();

    names.sort_by_key(|name| Reverse(name.time));

    Ok(names)
}

fn regular_file(path: &Path) -> Result<(), String> {
    let found = fs::symlink_metadata(path).map_err(|_| UNKNOWN)?;

    if !found.is_file() {
        return Err(UNKNOWN.into());
    }

    Ok(())
}

fn sync_path(path: &Path) {
    if let Ok(file) = File::open(path) {
        let _ = file.sync_all();
    }
}

fn remove_journals(path: &Path) {
    for suffix in JOURNALS {
        let mut journal = path.as_os_str().to_owned();

        journal.push(suffix);
        let _ = fs::remove_file(PathBuf::from(journal));
    }
}

fn remove_with_journals(path: &Path) {
    let _ = fs::remove_file(path);

    remove_journals(path);
}

fn is_due(names: &[Name], now: i64) -> bool {
    names
        .iter()
        .filter(|name| name.kind != Kind::BeforeRestore && name.time <= now)
        .map(|name| name.time)
        .max()
        .is_none_or(|newest| now - newest >= DUE_AFTER)
}

fn keeps(name: &Name, now: i64, periods: &mut HashSet<(i64, i64)>) -> bool {
    let age = now - name.time;

    if age < KEEP_ALL_FOR {
        return true;
    }

    if name.kind == Kind::BeforeRestore && age < KEEP_WEEKLY_FOR {
        return true;
    }

    let period = match age {
        age if age < KEEP_DAILY_FOR => DAY_MS,
        age if age < KEEP_WEEKLY_FOR => WEEK_MS,
        _ => return false,
    };

    periods.insert((period, name.time.div_euclid(period)))
}

fn expired(newest_first: &[Name], now: i64) -> Vec<Name> {
    let mut periods = HashSet::new();

    newest_first
        .iter()
        .enumerate()
        .filter(|(index, name)| !keeps(name, now, &mut periods) && *index > 0)
        .map(|(_, name)| *name)
        .collect()
}

fn remove_partials(dir: &Path) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };

    for entry in entries.flatten() {
        if entry.file_name().to_string_lossy().ends_with(PARTIAL) {
            let _ = fs::remove_file(entry.path());
        }
    }
}

fn looks_like_clock_jump(newest_first: &[Name], now: i64) -> bool {
    newest_first
        .get(1)
        .is_some_and(|previous| now - previous.time > KEEP_DAILY_FOR)
}

fn outdated(newest_first: &[Name], now: i64) -> Vec<Name> {
    let spared = match looks_like_clock_jump(newest_first, now) {
        true => KEPT_AFTER_JUMP.min(newest_first.len()),
        false => 0,
    };

    expired(newest_first, now)
        .into_iter()
        .filter(|name| !newest_first[..spared].contains(name))
        .collect()
}

fn prune(dir: &Path, now: i64) {
    remove_partials(dir);

    let Ok(names) = listed(dir) else {
        return;
    };

    for name in outdated(&names, now) {
        let _ = fs::remove_file(dir.join(name.file()));
    }
}

fn ensure_room(dir: &Path) -> Result<(), String> {
    if available_space(dir).is_some_and(|space| space < SPACE_RESERVE) {
        return Err(NO_ROOM.into());
    }

    Ok(())
}

fn copy_live(app: &AppHandle, to: &Path) -> Result<(), String> {
    let live = vault::database_path(&vault::folder(app)?);
    let vault = app.state::<Vault>();
    let held = vault.settled(app)?.ok_or(BUSY)?;

    fs::copy(&live, to).map_err(|_| COPY_FAILED)?;
    drop(held);
    standalone(app, to)?;
    sync_path(to);

    Ok(())
}

fn standalone(app: &AppHandle, copy: &Path) -> Result<(), String> {
    let key = vault::stored_key(app)?;

    kladde_store::use_rollback_journal(copy, &key).map_err(|_| COPY_FAILED.into())
}

fn verified(app: &AppHandle, path: &Path, damaged: &str) -> Result<(), String> {
    let key = vault::stored_key(app)?;
    let contents = verify_snapshot(path, &key).map_err(|_| damaged.to_string())?;

    if contents.notebooks == 0 {
        return Err(EMPTY.into());
    }

    Ok(())
}

fn capture(app: &AppHandle, kind: Kind) -> Result<(), String> {
    let dir = snapshot_folder(app)?;
    let name = Name::now(kind);
    let partial = dir.join(name.id() + PARTIAL);

    ensure_room(&dir)?;
    let written = copy_live(app, &partial).and_then(|()| verified(app, &partial, DAMAGED));

    if let Err(problem) = written {
        remove_with_journals(&partial);

        return Err(problem);
    }

    fs::rename(&partial, dir.join(name.file())).map_err(|_| COPY_FAILED)?;
    sync_path(&dir);

    Ok(())
}

fn kept_parts(app: &AppHandle, dir: &Path) -> Result<BTreeSet<Uuid>, String> {
    let key = vault::stored_key(app)?;
    let mut kept = app
        .state::<Vault>()
        .access(app, |store| store.all_parts())?;

    for name in listed(dir)? {
        let parts = snapshot_parts(&dir.join(name.file()), &key).map_err(|_| SNAPSHOT_DAMAGED)?;

        kept.extend(parts);
    }

    Ok(kept)
}

fn collect_parts(app: &AppHandle, dir: &Path) {
    let Ok(parts) = part_files::folder(app) else {
        return;
    };

    if let Ok(kept) = kept_parts(app, dir) {
        part_files::collect(&parts, &kept, SystemTime::now());
    }
}

fn take(app: &AppHandle, kind: Kind) -> Result<(), String> {
    let state = app.state::<Snapshots>();
    let _busy = state.busy.lock().map_err(|_| UNAVAILABLE)?;
    let outcome = capture(app, kind);

    if let Ok(dir) = snapshot_folder(app) {
        prune(&dir, now_ms());
        collect_parts(app, &dir);
    }

    state.remember(&outcome);

    outcome
}

fn take_if_due(app: &AppHandle) -> Result<(), String> {
    let dir = snapshot_folder(app)?;

    if !is_due(&listed(&dir)?, now_ms()) {
        return Ok(());
    }

    take(app, Kind::Daily)
}

fn stage(app: &AppHandle, source: &Path, staged: &Path) -> Result<(), String> {
    regular_file(source)?;
    remove_with_journals(staged);
    fs::copy(source, staged).map_err(|_| COPY_FAILED)?;
    verified(app, staged, SNAPSHOT_DAMAGED)?;
    let key = vault::stored_key(app)?;
    let mut store = Store::open(staged, &key).map_err(|_| SNAPSHOT_DAMAGED)?;

    store.mark_restored().map_err(|e| e.to_string())?;

    carry_live_state(app, &mut store)
}

fn carry_live_state(app: &AppHandle, staged: &mut Store) -> Result<(), String> {
    let vault = app.state::<Vault>();
    let Ok(live) = vault.lock(app) else {
        return Ok(());
    };

    let Some(live) = live.as_ref() else {
        return Ok(());
    };

    staged.remember_undo(live).map_err(|e| e.to_string())?;

    keep_sign_in(live, staged).map_err(|e| e.to_string())?;

    keep_enabled(live, staged).map_err(|e| e.to_string())
}

fn swap(app: &AppHandle, dir: &Path, staged: &Path) -> Result<(), String> {
    let folder = vault::folder(app)?;
    let live = vault::database_path(&folder);
    let vault = app.state::<Vault>();
    let _closed = vault.closed()?;

    if live.exists() {
        let before = dir.join(Name::now(Kind::BeforeRestore).file());

        fs::copy(&live, &before).map_err(|_| COPY_FAILED)?;
        standalone(app, &before)?;
        sync_path(&before);
    }

    remove_journals(&live);
    fs::rename(staged, &live).map_err(|_| SWAP_FAILED)?;
    sync_path(&folder);
    vault.await_reload();

    Ok(())
}

fn restore(app: &AppHandle, name: Name) -> Result<(), String> {
    let state = app.state::<Snapshots>();
    let _busy = state.busy.lock().map_err(|_| UNAVAILABLE)?;
    let dir = snapshot_folder(app)?;
    let staged = vault::folder(app)?.join(STAGED);
    let outcome = stage(app, &dir.join(name.file()), &staged).and_then(|()| {
        crate::attachments::uploads::change_access(app, || swap(app, &dir, &staged))
    });

    remove_with_journals(&staged);

    outcome
}

fn describe(dir: &Path, name: Name, key: Option<&[u8; 32]>) -> Snapshot {
    let path = dir.join(name.file());

    Snapshot {
        id: name.id(),
        time: name.time,
        kind: name.kind,
        bytes: fs::metadata(&path).map_or(0, |found| found.len()),
        contents: key.and_then(|key| snapshot_contents(&path, key).ok()),
    }
}

fn overview(app: &AppHandle) -> Result<Overview, String> {
    let dir = snapshot_folder(app)?;
    let key = vault::stored_key(app).ok();
    let snapshots = listed(&dir)?
        .into_iter()
        .map(|name| describe(&dir, name, key.as_deref()))
        .collect();

    Ok(Overview {
        snapshots,
        problem: app.state::<Snapshots>().problem(),
    })
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|_| UNAVAILABLE.to_string())?
}

pub fn start(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(FIRST_CHECK).await;

        loop {
            let handle = app.clone();
            let _ = blocking(move || take_if_due(&handle)).await;

            tokio::time::sleep(CHECK_EVERY).await;
        }
    });
}

#[tauri::command]
pub async fn snapshots(app: AppHandle) -> Result<Overview, String> {
    blocking(move || overview(&app)).await
}

#[tauri::command]
pub async fn take_snapshot(app: AppHandle) -> Result<(), String> {
    blocking(move || take(&app, Kind::Manual)).await
}

#[tauri::command]
pub async fn restore_snapshot(app: AppHandle, id: String) -> Result<(), String> {
    let name = Name::parse(&id).ok_or(UNKNOWN)?;
    let sync = app.state::<SyncState>();
    let _sync = sync.hold().await;
    let handle = app.clone();

    blocking(move || restore(&handle, name)).await
}

#[tauri::command]
pub fn resume_storage(vault: State<Vault>) {
    vault.resume();
    crate::drive::finder::window_started();
    crate::attachments::search_index::wake();
    crate::attachments::part_migration::wake();
}
