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
const UNSETTLED: &str = "The notebook is still writing, try again in a moment";

#[derive(Default)]
pub struct Vault {
    store: Mutex<Option<Store>>,
    reader: Mutex<Option<Store>>,
    readable: AtomicBool,
    awaiting_reload: AtomicBool,
}

pub struct Held<'a> {
    _store: MutexGuard<'a, Option<Store>>,
    _reader: MutexGuard<'a, Option<Store>>,
}

pub fn folder(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app.path().app_data_dir().map_err(|_| UNAVAILABLE)?;

    #[cfg(feature = "native-acceptance")]
    let dir = dir
        .join("acceptance")
        .join(crate::acceptance::run_id().to_string());
    std::fs::create_dir_all(&dir).map_err(|_| UNAVAILABLE)?;

    #[cfg(target_os = "ios")]
    crate::platform::storage::exclude_from_backup(&dir);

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
            self.readable.store(true, Ordering::SeqCst);
        }

        Ok(guard)
    }

    pub fn read<T>(
        &self,
        app: &AppHandle,
        work: impl FnOnce(&Store) -> Result<T, kladde_store::Error>,
    ) -> Result<T, String> {
        self.read_with(app, |store| work(store).map_err(|e| e.to_string()))
    }

    pub fn read_with<T>(
        &self,
        app: &AppHandle,
        work: impl FnOnce(&Store) -> Result<T, String>,
    ) -> Result<T, String> {
        let mut reader = self.reader.lock().map_err(|_| UNAVAILABLE)?;

        if self.awaiting_reload.load(Ordering::SeqCst) {
            return Err(AWAITING_RELOAD.into());
        }

        if reader.is_none() && self.readable.load(Ordering::SeqCst) {
            *reader = self.opened_reader(app);
        }

        let Some(store) = reader.as_ref() else {
            drop(reader);

            return self.with(app, |store| work(store));
        };

        work(store)
    }

    fn opened_reader(&self, app: &AppHandle) -> Option<Store> {
        let path = database_path(&folder(app).ok()?);
        let opened = stored_key(app)
            .and_then(|key| Store::open_reader(&path, &key).map_err(|e| e.to_string()));

        if opened.is_err() {
            self.readable.store(false, Ordering::SeqCst);
        }

        opened.ok()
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

    #[cfg(target_os = "ios")]
    pub fn trim_log(&self, app: &AppHandle) {
        let _ = self.access(app, |store| store.checkpoint());
    }

    pub fn settled(&self, app: &AppHandle) -> Result<Option<Held<'_>>, String> {
        let store = self.lock(app)?;
        let reader = self.reader.lock().map_err(|_| UNAVAILABLE)?;
        let open = store.as_ref().ok_or(UNAVAILABLE)?;

        if !open.is_idle() || !open.checkpoint().map_err(|e| e.to_string())? {
            return Ok(None);
        }

        Ok(Some(Held {
            _store: store,
            _reader: reader,
        }))
    }

    pub fn closed(&self) -> Result<Held<'_>, String> {
        let mut store = self.store.lock().map_err(|_| UNAVAILABLE)?;
        let mut reader = self.reader.lock().map_err(|_| UNAVAILABLE)?;
        let checkpointed = store
            .as_ref()
            .is_none_or(|open| open.checkpoint().unwrap_or(false));

        if !checkpointed {
            return Err(UNSETTLED.into());
        }

        reader.take();
        store.take();
        self.readable.store(false, Ordering::SeqCst);

        Ok(Held {
            _store: store,
            _reader: reader,
        })
    }

    pub fn await_reload(&self) {
        self.awaiting_reload.store(true, Ordering::SeqCst);
    }

    pub fn resume(&self) {
        self.awaiting_reload.store(false, Ordering::SeqCst);
    }
}
