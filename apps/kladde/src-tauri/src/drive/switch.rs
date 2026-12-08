use super::{status, storage};
use crate::{
    attachments::{part_files, uploads},
    notebook::vault::Vault,
    sync::{
        SyncState, live_watch,
        space_choices::EXCLUDED_MARK,
        stored_account::{confirmed_access, excluded_state},
    },
};

use kladde_store::Store;
use tauri::{AppHandle, State};
use uuid::Uuid;

const OFF_STATE: &str = "drive-off";
const NO_DRIVE: &str = "No Drive on this device";
const NOT_SYNCED: &str = "Drive not synced";
const WAITING: &str = "Drive uploads waiting";
const UNSYNCED: &str = "Drive has unsynced changes";
const NOT_CONNECTED: &str = "Not connected";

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

fn turn_off(app: &AppHandle, vault: &Vault) -> Result<(), String> {
    let drive = status(app, vault)?.local.ok_or(NO_DRIVE)?;
    let access = storage::drive_access(app, vault, drive);
    let (_, waiting) = storage::local_usage(app, vault, drive)?;
    let unsynced = vault.access(app, |store| store.has_unsynced_changes(drive))?;

    may_switch_off(access.is_some(), waiting, unsynced)?;
    let account = access.ok_or(NOT_SYNCED)?.account;
    let parts: Vec<Uuid> = vault.access(app, |store| {
        Ok(store.parts_in(drive)?.into_keys().collect())
    })?;

    uploads::change_access(app, || {
        vault.access(app, |store| {
            store.delete_space(drive)?;
            store.set_state(&excluded_state(account, drive), EXCLUDED_MARK)?;

            store.set_state(OFF_STATE, drive.to_string().as_bytes())
        })
    })?;
    let dir = part_files::folder(app)?;

    for id in parts {
        part_files::remove(&dir, id);
    }

    Ok(())
}

fn turn_on(app: &AppHandle, vault: &Vault) -> Result<(), String> {
    let Some(drive) = vault.access(app, |store| switched_off(store))? else {
        return Ok(());
    };

    let account = confirmed_access(vault, app)?.ok_or(NOT_CONNECTED)?.account;

    vault.access(app, |store| {
        store.clear_state(&excluded_state(account, drive))?;

        store.clear_state(OFF_STATE)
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
    }

    live_watch::wake(&app);
    crate::sync::drive_sync::wake();

    Ok(())
}
