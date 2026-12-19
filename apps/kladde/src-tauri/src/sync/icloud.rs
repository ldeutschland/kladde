use super::cloudkit::{CloudStatus, SwiftCloudDb};
use super::error_messages::to_message;
use crate::notebook::vault::Vault;
use kladde_sync::{
    Backend,
    cloud::{CloudRemote, Memo},
};

use std::sync::OnceLock;
use tauri::{AppHandle, Manager};

pub type IcloudRemote = CloudRemote<SwiftCloudDb>;

pub type AppBackend = Backend<SwiftCloudDb>;

const BACKEND_KEY: &str = "account-backend";

const ICLOUD: &[u8] = b"icloud";

const OUTGOING: &str = "cloudkit-out";

const UNAVAILABLE: &str = "iCloud is not available in this build";

static REMOTE: OnceLock<IcloudRemote> = OnceLock::new();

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

pub fn remote(app: &AppHandle) -> Result<IcloudRemote, String> {
    let db = SwiftCloudDb::configured().ok_or(UNAVAILABLE)?;

    if let Some(known) = REMOTE.get() {
        return Ok(known.clone());
    }

    let folder = app
        .path()
        .app_cache_dir()
        .map_err(to_message)?
        .join(OUTGOING);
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
    vault.access(app, |store| store.clear_state(BACKEND_KEY))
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
        super::cloudkit::sweep_incoming();
    }
}
