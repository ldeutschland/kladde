use super::{
    SyncState, drive_sync,
    icloud::{BACKEND_KEY, IDENTITY_KEY, forget_icloud, uses_icloud},
    icloud_watch, live_watch,
    session::end_session,
    stored_account::{
        ACCOUNT, EXPECTED_KEYS, forget_keys, forget_traces, known_remote_spaces, stored_access,
    },
};

use crate::{
    ai,
    attachments::{downloads, part_files, uploads},
    drive,
    notebook::vault::Vault,
};

use kladde_store::{DRIVE, NOTEBOOK, Store};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, path::Path};
use tauri::{AppHandle, Manager, State};
use uuid::Uuid;
use zeroize::Zeroizing;

const NOT_CONNECTED: &str = "Not connected";
const UNAVAILABLE: &str = "Sync unavailable";
const SIGN_IN_STATE: [&str; 5] = [
    ACCOUNT,
    EXPECTED_KEYS,
    BACKEND_KEY,
    IDENTITY_KEY,
    icloud_watch::TOKEN_KEY,
];

#[derive(Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Keep {
    Notebooks,
    Nothing,
}

#[derive(Serialize)]
pub struct AccountSpace {
    id: Uuid,
    title: String,
    drive: bool,
    changes: usize,
    files: usize,
}

#[derive(Serialize)]
pub struct Leaving {
    spaces: Vec<AccountSpace>,
    others: usize,
}

struct Root {
    id: Uuid,
    drive: bool,
}

fn unsent_changes(store: &Store, space: Uuid) -> Result<usize, kladde_store::Error> {
    Ok(store.outbox(space)?.len() + store.deletions(space)?.len())
}

pub(super) fn waiting_files(
    store: &Store,
    dir: &Path,
    account: Uuid,
    space: Uuid,
) -> Result<usize, kladde_store::Error> {
    let unsent = store.unsent_parts(space, &uploads::sent_prefix(account, space))?;
    let files: BTreeSet<Uuid> = unsent
        .into_iter()
        .filter(|(part, _)| part_files::size(dir, *part).unwrap_or_default() > 0)
        .map(|(_, doc)| doc)
        .collect();

    Ok(files.len())
}

fn overview(
    store: &Store,
    dir: &Path,
    account: Uuid,
    known: &BTreeSet<Uuid>,
) -> Result<Leaving, kladde_store::Error> {
    let roots = store.roots()?;
    let others = roots
        .iter()
        .filter(|(id, _, kind)| kind == NOTEBOOK && !known.contains(id))
        .count();
    let mut spaces = Vec::new();

    for (id, title, kind) in roots.into_iter().filter(|(id, _, _)| known.contains(id)) {
        spaces.push(AccountSpace {
            id,
            title,
            drive: kind == DRIVE,
            changes: unsent_changes(store, id)?,
            files: waiting_files(store, dir, account, id)?,
        });
    }

    Ok(Leaving { spaces, others })
}

fn leaving(app: &AppHandle) -> Result<Leaving, String> {
    let vault = app.state::<Vault>();
    let access = stored_access(&vault, app)?.ok_or(NOT_CONNECTED)?;
    let known = known_remote_spaces(&vault, app, &access)?;
    let dir = part_files::folder(app)?;

    vault.read(app, |store| overview(store, &dir, access.account, &known))
}

#[tauri::command]
pub async fn sign_out_check(app: AppHandle) -> Result<Leaving, String> {
    tauri::async_runtime::spawn_blocking(move || leaving(&app))
        .await
        .map_err(|_| UNAVAILABLE)?
}

fn removed_spaces(
    store: &Store,
    known: &BTreeSet<Uuid>,
    keep: Keep,
) -> Result<Vec<Root>, kladde_store::Error> {
    Ok(store
        .roots()?
        .into_iter()
        .filter(|(id, _, kind)| known.contains(id) && (keep == Keep::Nothing || kind == DRIVE))
        .map(|(id, _, kind)| Root {
            id,
            drive: kind == DRIVE,
        })
        .collect())
}

fn leave(
    store: &mut Store,
    account: Uuid,
    removed: &[Root],
    keep: Keep,
) -> Result<Vec<Uuid>, kladde_store::Error> {
    let mut parts = Vec::new();

    for root in removed {
        parts.extend(store.parts_in(root.id)?.into_keys());
        store.delete_space(root.id)?;
        store.clear_state(&ai::policy_key(root.id))?;
    }

    match keep {
        Keep::Notebooks => forget_keys(store, account)?,
        Keep::Nothing => {
            forget_traces(store, account)?;
            drive::switch::forget(store)?;
        }
    }

    Ok(parts)
}

async fn remove_part_files(app: &AppHandle, parts: Vec<Uuid>) {
    let Ok(dir) = part_files::folder(app) else {
        return;
    };

    let removing = tauri::async_runtime::spawn_blocking(move || {
        for part in parts {
            part_files::remove(&dir, part);
        }
    });

    let _ = removing.await;
}

fn quiet_transfers(app: &AppHandle) {
    downloads::interrupt();
    downloads::wake();
    live_watch::wake(app);
    drive_sync::wake();
}

async fn finish_leaving(app: &AppHandle, parts: Vec<Uuid>, drive_removed: bool) {
    remove_part_files(app, parts).await;

    if drive_removed || drive::local_drive(app, &app.state::<Vault>()).is_none() {
        let _ = drive::finder::disable(app).await;
    }

    quiet_transfers(app);
}

fn forget_recovery(sync: &SyncState) -> Result<(), String> {
    sync.phrase.lock().map_err(|_| "Recovery")?.take();

    Ok(())
}

fn forget_unreadable(app: &AppHandle, vault: &Vault, sync: &SyncState) -> Result<(), String> {
    uploads::change_access(app, || {
        vault.access(app, |store| store.clear_state(ACCOUNT))
    })?;
    forget_icloud(vault, app)?;
    forget_recovery(sync)?;
    quiet_transfers(app);

    Ok(())
}

#[tauri::command]
pub async fn sign_out(
    app: AppHandle,
    sync: State<'_, SyncState>,
    keep: Keep,
) -> Result<(), String> {
    let _guard = sync.hold().await;
    let vault = app.state::<Vault>();
    let Ok(stored) = stored_access(&vault, &app) else {
        return forget_unreadable(&app, &vault, &sync);
    };

    let access = stored.ok_or(NOT_CONNECTED)?;
    let relay = !uses_icloud(&vault, &app)?;
    let known = known_remote_spaces(&vault, &app, &access)?;
    let removed = vault.read(&app, |store| removed_spaces(store, &known, keep))?;
    let parts = uploads::change_access(&app, || {
        vault.access(&app, |store| leave(store, access.account, &removed, keep))
    })?;

    forget_icloud(&vault, &app)?;
    forget_recovery(&sync)?;

    if relay {
        end_session(access);
    }

    finish_leaving(&app, parts, removed.iter().any(|root| root.drive)).await;

    Ok(())
}

pub(super) fn detach(
    app: &AppHandle,
    vault: &Vault,
    sync: &SyncState,
    account: Uuid,
) -> Result<(), String> {
    uploads::change_access(app, || {
        vault.access(app, |store| {
            store.cancel_downloads()?;
            forget_traces(store, account)?;

            drive::switch::forget(store)
        })
    })?;
    forget_icloud(vault, app)?;
    forget_recovery(sync)?;
    quiet_transfers(app);

    Ok(())
}

pub(crate) fn keep_sign_in(live: &Store, staged: &mut Store) -> Result<(), kladde_store::Error> {
    let mut kept = Vec::new();
    let mut cleared = Vec::new();

    for key in SIGN_IN_STATE {
        match live.state(key)?.map(Zeroizing::new) {
            Some(value) => kept.push((key.to_string(), value)),
            None => cleared.push(key),
        }
    }

    let set: Vec<(String, &[u8])> = kept
        .iter()
        .map(|(key, value)| (key.clone(), value.as_slice()))
        .collect();

    staged.replace_states(&set, &cleared)
}
