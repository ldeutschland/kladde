use super::{
    encrypted_files::{Local, claim_part},
    part_files,
};

use crate::notebook::vault::Vault;
use kladde_protocol::decode_attachment;
use kladde_store::Store;
use std::{path::Path, time::Duration};
use tauri::{AppHandle, Manager};
use tokio::sync::Notify;
use uuid::Uuid;
use zeroize::Zeroizing;

const ASSET_PREFIX: &str = "asset:";
const CHECK_EVERY: Duration = Duration::from_secs(30 * 60);
const MOVE_FAILED: &str = "Attachment could not be moved";

static WORK: Notify = Notify::const_new();

pub fn wake() {
    WORK.notify_one();
}

pub async fn move_to_disk(app: AppHandle) {
    loop {
        let handle = app.clone();
        let _ = tauri::async_runtime::spawn_blocking(move || move_assets(&handle)).await;
        let _ = tokio::time::timeout(CHECK_EVERY, WORK.notified()).await;
    }
}

fn move_assets(app: &AppHandle) -> Result<(), String> {
    let vault = app.state::<Vault>();
    let dir = part_files::folder(app)?;

    for key in vault.access(app, |store| store.state_keys(ASSET_PREFIX))? {
        vault.with(app, |store| move_asset(store, &dir, &key))?;
    }

    Ok(())
}

fn asset_of(key: &str) -> Option<(Uuid, Uuid)> {
    let (space, id) = key.strip_prefix(ASSET_PREFIX)?.split_once(':')?;

    Some((space.parse().ok()?, id.parse().ok()?))
}

pub(super) fn move_asset(store: &mut Store, dir: &Path, key: &str) -> Result<(), String> {
    let Some((space, id)) = asset_of(key) else {
        return Ok(());
    };

    let Some(bytes) = store.state(key).map_err(|e| e.to_string())? else {
        return Ok(());
    };

    let Ok(local) = decode_attachment::<Local>(&Zeroizing::new(bytes)) else {
        return Ok(());
    };

    if local.id != id || claim_part(store, space, &local).is_err() {
        return Ok(());
    }

    part_files::write(dir, id, &local.file)?;

    if part_files::read(dir, id)?.as_ref() != Some(&local.file) {
        return Err(MOVE_FAILED.into());
    }

    store
        .keep_part(space, local.doc, id, &local.key)
        .map_err(|e| e.to_string())
}
