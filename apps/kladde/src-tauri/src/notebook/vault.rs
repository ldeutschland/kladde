use crate::platform::keychain::{read_secret, write_secret};
use kladde_store::Store;
use rand::{RngCore, rngs::OsRng};
use std::{
    path::{Path, PathBuf},
    sync::{
        Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
    },
};

use tauri::{AppHandle, Manager};
use zeroize::Zeroizing;

const DATABASE: &str = "notebook.db";
const KEY_NAME: &str = "local-db-v1";
const UNAVAILABLE: &str = "Storage unavailable";
const MISSING_KEY: &str = "Missing database key";
const AWAITING_RELOAD: &str = "The notebook was restored and is reopening";

#[derive(Default)]
pub struct Vault {
    store: Mutex<Option<Store>>,
    awaiting_reload: AtomicBool,
}

pub fn folder(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app.path().app_data_dir().map_err(|_| UNAVAILABLE)?;

    #[cfg(feature = "native-acceptance")]
    let dir = dir
        .join("acceptance")
        .join(crate::acceptance::run_id().to_string());
    std::fs::create_dir_all(&dir).map_err(|_| UNAVAILABLE)?;

    Ok(dir)
}

pub fn database_path(folder: &Path) -> PathBuf {
    folder.join(DATABASE)
}

fn service(app: &AppHandle) -> String {
    let service = app.config().identifier.clone();

    #[cfg(feature = "native-acceptance")]
    let service = format!("{service}.acceptance.{}", crate::acceptance::run_id());

    service
}

fn key_from(bytes: &[u8]) -> Result<Zeroizing<[u8; 32]>, String> {
    let key = <[u8; 32]>::try_from(bytes).map_err(|_| "Keychain data")?;

    Ok(Zeroizing::new(key))
}

pub fn stored_key(app: &AppHandle) -> Result<Zeroizing<[u8; 32]>, String> {
    let bytes = read_secret(&service(app), KEY_NAME)?.ok_or(MISSING_KEY)?;

    key_from(&Zeroizing::new(bytes))
}

fn fresh_key(service: &str) -> Result<Zeroizing<[u8; 32]>, String> {
    let mut key = Zeroizing::new([0u8; 32]);

    OsRng.fill_bytes(key.as_mut());
    write_secret(service, KEY_NAME, key.as_ref())?;

    Ok(key)
}

fn database(path: &Path, service: &str) -> Result<Store, String> {
    let key = match read_secret(service, KEY_NAME)?.map(Zeroizing::new) {
        Some(bytes) => key_from(&bytes)?,
        None if !path.exists() => fresh_key(service)?,
        None => return Err(MISSING_KEY.into()),
    };

    Store::open(path, &key).map_err(|e| e.to_string())
}

impl Vault {
    pub fn lock<'a>(&'a self, app: &AppHandle) -> Result<MutexGuard<'a, Option<Store>>, String> {
        let mut guard = self.store.lock().map_err(|_| UNAVAILABLE)?;

        if self.awaiting_reload.load(Ordering::SeqCst) {
            return Err(AWAITING_RELOAD.into());
        }

        if guard.is_none() {
            let path = database_path(&folder(app)?);

            *guard = Some(database(&path, &service(app))?);
        }

        Ok(guard)
    }

    pub fn access<T>(
        &self,
        app: &AppHandle,
        work: impl FnOnce(&mut Store) -> Result<T, kladde_store::Error>,
    ) -> Result<T, String> {
        let mut guard = self.lock(app)?;

        work(guard.as_mut().ok_or(UNAVAILABLE)?).map_err(|e| e.to_string())
    }

    pub fn with<T>(
        &self,
        app: &AppHandle,
        work: impl FnOnce(&mut Store) -> Result<T, String>,
    ) -> Result<T, String> {
        let mut guard = self.lock(app)?;

        work(guard.as_mut().ok_or(UNAVAILABLE)?)
    }

    pub fn closed(&self) -> Result<MutexGuard<'_, Option<Store>>, String> {
        let mut guard = self.store.lock().map_err(|_| UNAVAILABLE)?;

        guard.take();

        Ok(guard)
    }

    pub fn await_reload(&self) {
        self.awaiting_reload.store(true, Ordering::SeqCst);
    }

    pub fn resume(&self) {
        self.awaiting_reload.store(false, Ordering::SeqCst);
    }
}
