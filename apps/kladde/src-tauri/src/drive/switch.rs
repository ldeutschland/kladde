use super::{status, storage};
use crate::{
    attachments::{
        part_files,
        uploads::{self, upload_marker},
    },
    notebook::vault::Vault,
    sync::{
        SyncState, live_watch,
        space_choices::EXCLUDED_MARK,
        stored_account::{confirmed_access, excluded_state},
    },
};

use kladde_store::Store;
use std::path::Path;
use tauri::{AppHandle, State};
use uuid::Uuid;

const OFF_STATE: &str = "drive-off";
const NO_DRIVE: &str = "No Drive on this device";
const NOT_SYNCED: &str = "Drive not synced";
const WAITING: &str = "Drive uploads waiting";
const UNSYNCED: &str = "Drive has unsynced changes";

pub(crate) fn forget(store: &Store) -> Result<(), kladde_store::Error> {
    store.clear_state(OFF_STATE)
}

pub(super) fn switched_off(store: &Store) -> Result<Option<Uuid>, kladde_store::Error> {
    Ok(store
        .state(OFF_STATE)?
        .and_then(|value| String::from_utf8(value).ok())
        .and_then(|value| value.parse().ok()))
}

pub(super) fn may_switch_off(
    synced: bool,
    waiting: u64,
    unsynced: bool,
) -> Result<(), &'static str> {
    if !synced {
        return Err(NOT_SYNCED);
    }

    if waiting > 0 {
        return Err(WAITING);
    }

    if unsynced {
        return Err(UNSYNCED);
    }

    Ok(())
}

struct Leaving<'a> {
    drive: Uuid,
    account: Uuid,
    sent: String,
    dir: &'a Path,
}

fn settled(store: &Store, leaving: &Leaving) -> Result<bool, kladde_store::Error> {
    let unsent = store.unsent_parts(leaving.drive, &leaving.sent)?;
    let waiting = unsent
        .keys()
        .any(|id| part_files::size(leaving.dir, *id).unwrap_or_default() > 0);

    Ok(!waiting && !store.has_unsynced_changes(leaving.drive)?)
}

fn removed(store: &mut Store, leaving: &Leaving) -> Result<Option<Vec<Uuid>>, kladde_store::Error> {
    if !settled(store, leaving)? {
        return Ok(None);
    }

    let drive = leaving.drive;
    let parts = store.parts_in(drive)?.into_keys().collect();

    store.delete_space(drive)?;
    store.set_state(&excluded_state(leaving.account, drive), EXCLUDED_MARK)?;
    store.set_state(OFF_STATE, drive.to_string().as_bytes())?;

    Ok(Some(parts))
}

fn turn_off(app: &AppHandle, vault: &Vault) -> Result<(), String> {
    let drive = status(app, vault)?.local.ok_or(NO_DRIVE)?;
    let access = storage::drive_access(app, vault, drive);
    let (_, waiting) = storage::local_usage(app, vault, drive)?;
    let unsynced = vault.access(app, |store| store.has_unsynced_changes(drive))?;

    may_switch_off(access.is_some(), waiting, unsynced)?;
    let access = access.ok_or(NOT_SYNCED)?;
    let dir = part_files::folder(app)?;
    let leaving = Leaving {
        drive,
        account: access.account,
        sent: upload_marker(&access, ""),
        dir: &dir,
    };

    let parts =
        uploads::change_access(app, || vault.access(app, |store| removed(store, &leaving)))?;

    for id in parts.ok_or(UNSYNCED)? {
        part_files::remove(&dir, id);
    }

    Ok(())
}

fn turn_on(app: &AppHandle, vault: &Vault) -> Result<(), String> {
    let Some(drive) = vault.access(app, |store| switched_off(store))? else {
        return Ok(());
    };

    let account = confirmed_access(vault, app)?.map(|access| access.account);

    vault.access(app, |store| {
        if let Some(account) = account {
            store.clear_state(&excluded_state(account, drive))?;
        }

        forget(store)
    })
}

#[tauri::command]
pub async fn drive_switch(
    app: AppHandle,
    vault: State<'_, Vault>,
    sync: State<'_, SyncState>,
    enabled: bool,
) -> Result<(), String> {
    let _guard = sync.hold().await;

    if enabled {
        turn_on(&app, &vault)?;
    } else {
        turn_off(&app, &vault)?;
        super::finder::disable(&app).await?;
    }

    live_watch::wake(&app);
    crate::sync::drive_sync::wake();

    Ok(())
}

#[cfg(test)]
mod tests;
