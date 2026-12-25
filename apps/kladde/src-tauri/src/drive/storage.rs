use super::{offline::uploaded_parts, status};
use crate::{
    attachments::part_files,
    notebook::vault::Vault,
    sync::{
        icloud::{remote, uses_icloud},
        stored_account::{confirmed_access, for_space},
    },
};

use kladde_sync::account::Access;
use reqwest::Method;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, State};
use uuid::Uuid;

const USAGE_PATH: &str = "v1/usage";
const USAGE_LIMIT: usize = 64 * 1024;
const MAX_SPACES: usize = 256;

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct ServerUsage {
    used: u64,
    quota: Option<u64>,
    drive: u64,
}

#[derive(Serialize)]
pub struct DriveStorage {
    stored: u64,
    waiting: u64,
    signed_in: bool,
    icloud: bool,
    server: Option<ServerUsage>,
}

#[derive(Deserialize)]
pub(super) struct RelayUsage {
    used: i64,
    quota: Option<i64>,
    spaces: Vec<(Uuid, i64, i64)>,
}

pub(super) fn reported(relay: RelayUsage, drive: Uuid) -> Option<ServerUsage> {
    if relay.spaces.len() > MAX_SPACES {
        return None;
    }

    let used = u64::try_from(relay.used).ok()?;
    let quota = match relay.quota {
        Some(quota) => Some(u64::try_from(quota).ok().filter(|quota| *quota > 0)?),
        None => None,
    };

    let drive = relay
        .spaces
        .iter()
        .find(|(space, _, _)| *space == drive)
        .map_or(Some(0), |(_, size, _)| u64::try_from(*size).ok())?;

    Some(ServerUsage { used, quota, drive })
}

pub(super) fn drive_access(app: &AppHandle, vault: &Vault, drive: Uuid) -> Option<Access> {
    for_space(vault, app, drive)
        .ok()
        .filter(|access| access.space == drive)
}

pub(super) fn local_usage(
    app: &AppHandle,
    vault: &Vault,
    drive: Uuid,
) -> Result<(u64, u64), String> {
    let dir = part_files::folder(app)?;
    let access = drive_access(app, vault, drive);

    let (parts, uploaded) = vault.read(app, |store| {
        let uploaded = access.as_ref().map(|access| uploaded_parts(store, access));

        Ok((store.parts_in(drive)?, uploaded.transpose()?))
    })?;

    let mut stored = 0_u64;
    let mut waiting = 0_u64;

    for id in parts.keys() {
        let size = part_files::size(&dir, *id).unwrap_or_default();

        stored = stored.saturating_add(size);

        if uploaded.as_ref().is_some_and(|sent| !sent.contains(id)) {
            waiting = waiting.saturating_add(size);
        }
    }

    Ok((stored, waiting))
}

async fn server_usage(access: &Access, drive: Uuid) -> Option<ServerUsage> {
    let http = kladde_sync::http().ok()?;
    let response = kladde_sync::engine::call(&http, access, Method::GET, USAGE_PATH)
        .await
        .ok()?;
    let relay = kladde_sync::json_limited(response, USAGE_LIMIT)
        .await
        .ok()?;

    reported(relay, drive)
}

async fn icloud_usage(app: &AppHandle, vault: &Vault, drive: Uuid) -> Option<ServerUsage> {
    let access = drive_access(app, vault, drive)?;
    let bytes = remote(app).ok()?.stored_bytes(&access).await.ok()?;

    Some(ServerUsage {
        used: bytes,
        quota: None,
        drive: bytes,
    })
}

#[tauri::command]
pub async fn drive_storage(
    app: AppHandle,
    vault: State<'_, Vault>,
    local_only: Option<bool>,
) -> Result<Option<DriveStorage>, String> {
    let Some(drive) = status(&app, &vault)?.local else {
        return Ok(None);
    };

    let (stored, waiting) = local_usage(&app, &vault, drive)?;
    let account = confirmed_access(&vault, &app)?;
    let icloud = uses_icloud(&vault, &app)?;
    let server = match &account {
        _ if local_only.unwrap_or_default() => None,
        Some(_) if icloud => icloud_usage(&app, &vault, drive).await,
        Some(access) => server_usage(access, drive).await,
        None => None,
    };

    Ok(Some(DriveStorage {
        stored,
        waiting,
        signed_in: account.is_some(),
        icloud,
        server,
    }))
}
