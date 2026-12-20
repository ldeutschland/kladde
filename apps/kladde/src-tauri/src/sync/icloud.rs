use super::cloudkit::{self, CloudStatus, SwiftCloudDb, bind_identity};
use super::error_messages::to_message;
use super::icloud_watch;
use crate::notebook::vault::Vault;
use kladde_sync::{
    Backend,
    cloud::{CloudRemote, Memo},
};

use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use tauri::{AppHandle, Manager};

pub type IcloudRemote = CloudRemote<SwiftCloudDb>;

pub type AppBackend = Backend<SwiftCloudDb>;

pub(super) const BACKEND_KEY: &str = "account-backend";

pub(super) const IDENTITY_KEY: &str = "icloud-identity";

const ICLOUD: &[u8] = b"icloud";

const OUTGOING: &str = "cloudkit-out";

const UNAVAILABLE: &str = "iCloud is not available in this build";

const SWEEP_EVERY: Duration = Duration::from_secs(10 * 60);

const STALE_OUTGOING: Duration = Duration::from_secs(30 * 60);

static REMOTE: OnceLock<IcloudRemote> = OnceLock::new();

static IDENTITY_LOADED: AtomicBool = AtomicBool::new(false);

static LISTENING: OnceLock<AppHandle> = OnceLock::new();

struct VaultMemo {
    app: AppHandle,
}

fn storage<T>(outcome: Result<T, String>) -> Result<T, kladde_sync::Error> {
    outcome.map_err(|_| kladde_sync::Error::Storage)
}

impl Memo for VaultMemo {
    fn recall(&self, key: &str) -> Result<Option<Vec<u8>>, kladde_sync::Error> {
        let vault = self.app.state::<Vault>();

        storage(vault.access(&self.app, |store| store.state(key)))
    }

    fn keep(&self, key: &str, value: &[u8]) -> Result<(), kladde_sync::Error> {
        let vault = self.app.state::<Vault>();

        storage(vault.access(&self.app, |store| store.set_state(key, value)))
    }

    fn forget(&self, key: &str) -> Result<(), kladde_sync::Error> {
        let vault = self.app.state::<Vault>();

        storage(vault.access(&self.app, |store| store.clear_state(key)))
    }
}

pub fn offered() -> bool {
    SwiftCloudDb::configured().is_some()
}

fn load_identity(app: &AppHandle) -> Result<(), String> {
    if IDENTITY_LOADED.load(Ordering::SeqCst) {
        return Ok(());
    }

    let vault = app.state::<Vault>();
    let stored = vault.access(app, |store| store.state(IDENTITY_KEY))?;
    let expected = stored
        .map(|bytes| String::from_utf8(bytes).map_err(|_| UNAVAILABLE))
        .transpose()?;

    bind_identity(expected);
    IDENTITY_LOADED.store(true, Ordering::SeqCst);

    Ok(())
}

pub fn remember_identity(vault: &Vault, app: &AppHandle, identity: &str) -> Result<(), String> {
    vault.access(app, |store| {
        store.set_state(IDENTITY_KEY, identity.as_bytes())
    })?;
    bind_identity(Some(identity.into()));
    IDENTITY_LOADED.store(true, Ordering::SeqCst);

    Ok(())
}

pub fn remote(app: &AppHandle) -> Result<IcloudRemote, String> {
    let db = SwiftCloudDb::configured().ok_or(UNAVAILABLE)?;

    load_identity(app)?;

    if let Some(known) = REMOTE.get() {
        return Ok(known.clone());
    }

    let folder = outgoing_folder(app)?;
    let memo = VaultMemo { app: app.clone() };

    Ok(REMOTE
        .get_or_init(|| CloudRemote::new(db, memo, folder))
        .clone())
}

pub fn uses_icloud(vault: &Vault, app: &AppHandle) -> Result<bool, String> {
    let marker = vault.access(app, |store| store.state(BACKEND_KEY))?;

    Ok(marker.as_deref() == Some(ICLOUD))
}

pub fn mark_icloud(vault: &Vault, app: &AppHandle) -> Result<(), String> {
    vault.access(app, |store| store.set_state(BACKEND_KEY, ICLOUD))
}

pub fn forget_icloud(vault: &Vault, app: &AppHandle) -> Result<(), String> {
    vault.access(app, |store| {
        store.clear_state(BACKEND_KEY)?;
        store.clear_state(icloud_watch::TOKEN_KEY)?;

        store.clear_state(IDENTITY_KEY)
    })?;
    bind_identity(None);
    IDENTITY_LOADED.store(true, Ordering::SeqCst);

    Ok(())
}

pub fn backend(vault: &Vault, app: &AppHandle) -> Result<AppBackend, String> {
    if uses_icloud(vault, app)? {
        return Ok(Backend::Cloud(remote(app)?));
    }

    kladde_sync::http().map(Backend::Relay).map_err(to_message)
}

pub async fn status() -> Result<CloudStatus, String> {
    let db = SwiftCloudDb::configured().ok_or(UNAVAILABLE)?;

    db.status()
        .await
        .map_err(|failure| to_message(kladde_sync::cloud::error_of(&failure)))
}

pub fn sweep() {
    if offered() {
        cloudkit::sweep_incoming();
    }
}

pub fn listen(app: &AppHandle) {
    if !offered() || LISTENING.set(app.clone()).is_err() {
        return;
    }

    cloudkit::listen(pushed, account_changed);
    subscribe(app.clone());
    tauri::async_runtime::spawn(sweep_regularly(outgoing_folder(app).ok()));
}

fn outgoing_folder(app: &AppHandle) -> Result<PathBuf, String> {
    let caches = app.path().app_cache_dir().map_err(to_message)?;

    Ok(caches.join(OUTGOING))
}

async fn sweep_regularly(outgoing: Option<PathBuf>) {
    let mut every = tokio::time::interval(SWEEP_EVERY);

    loop {
        every.tick().await;
        let outgoing = outgoing.clone();

        let _ = tauri::async_runtime::spawn_blocking(move || {
            cloudkit::sweep_stale_incoming();

            if let Some(folder) = outgoing {
                sweep_stale_outgoing(&folder);
            }
        })
        .await;
    }
}

fn is_stale(entry: &fs::DirEntry) -> bool {
    let age = entry
        .metadata()
        .ok()
        .filter(fs::Metadata::is_file)
        .and_then(|meta| meta.modified().ok())
        .and_then(|written| written.elapsed().ok());

    age.is_some_and(|age| age > STALE_OUTGOING)
}

fn sweep_stale_outgoing(folder: &Path) {
    let Ok(entries) = fs::read_dir(folder) else {
        return;
    };

    for entry in entries.flatten().filter(is_stale) {
        let _ = fs::remove_file(entry.path());
    }
}

pub fn subscribe(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        if !uses_icloud(&app.state::<Vault>(), &app).unwrap_or(false) {
            return;
        }

        if let Ok(remote) = remote(&app) {
            let _ = remote.db().subscribe().await;
        }
    });
}

extern "C" fn pushed() {
    icloud_watch::pushed();
}

extern "C" fn account_changed() {
    cloudkit::identity_changed();

    match LISTENING.get() {
        Some(app) => super::resume(app),
        None => icloud_watch::poke(),
    }
}
