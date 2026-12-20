pub mod account_setup;
pub mod cloudkit;
pub mod devices;
pub mod document_sync;
pub mod drive_sync;
pub mod error_messages;
pub mod icloud;
pub mod icloud_account;
pub mod icloud_watch;
pub mod live_watch;
pub mod progress;
pub mod session;
pub mod shared_versions;
pub mod sign_out;
pub mod space_choices;
pub mod stored_account;
pub mod workspaces;

use kladde_crypto::Key;
use std::{
    collections::{BTreeSet, HashMap},
    sync::{Arc, Mutex},
};

use tauri::AppHandle;
use tokio::sync::{Mutex as SpaceLock, OwnedMutexGuard, RwLock, RwLockReadGuard, RwLockWriteGuard};

use uuid::Uuid;

pub fn resume(app: &AppHandle) {
    crate::attachments::uploads::resume(app);
    crate::attachments::downloads::wake();
    live_watch::wake(app);
    live_watch::announce_open(app);
    drive_sync::wake();
    icloud_watch::poke();
}

#[derive(Default)]
pub struct SyncState {
    phrase: Mutex<Option<(Key, usize, usize)>>,
    lock: RwLock<()>,
    spaces: Mutex<HashMap<Uuid, Arc<SpaceLock<()>>>>,
    stuck: Mutex<HashMap<Uuid, BTreeSet<Uuid>>>,
}

struct SpaceHold<'a> {
    _shared: RwLockReadGuard<'a, ()>,
    _space: OwnedMutexGuard<()>,
}

impl SyncState {
    pub async fn hold(&self) -> RwLockWriteGuard<'_, ()> {
        self.lock.write().await
    }

    async fn share(&self) -> RwLockReadGuard<'_, ()> {
        self.lock.read().await
    }

    async fn hold_space(&self, space: Uuid) -> SpaceHold<'_> {
        let shared = self.lock.read().await;
        let gate = self.gate(space);

        SpaceHold {
            _shared: shared,
            _space: gate.lock_owned().await,
        }
    }

    fn gate(&self, space: Uuid) -> Arc<SpaceLock<()>> {
        let mut spaces = self
            .spaces
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());

        spaces.entry(space).or_default().clone()
    }

    fn stuck_in(&self, space: Uuid) -> BTreeSet<Uuid> {
        let known = self.stuck.lock().ok();

        known
            .and_then(|spaces| spaces.get(&space).cloned())
            .unwrap_or_default()
    }

    fn remember_stuck(&self, space: Uuid, failed: &[Uuid]) {
        if let Ok(mut spaces) = self.stuck.lock() {
            spaces.insert(space, failed.iter().copied().collect());
        }
    }
}
