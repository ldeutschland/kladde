use super::{
    SyncState,
    account_setup::confirmed_phrase,
    cloudkit::CloudStatus,
    error_messages::sync_error,
    icloud::{IcloudRemote, mark_icloud, offered, remote, status, uses_icloud},
    stored_account::{confirms_expected_keys, save_account, stored_access},
};

use crate::notebook::vault::Vault;
use kladde_crypto as c;
use kladde_sync::{
    Error,
    account::{
        Access, cloud_space_list, create_cloud_account, has_cloud_account, join_cloud_account,
        recover_cloud_account,
    },
    engine,
};

use tauri::{AppHandle, State};
use uuid::Uuid;
use zeroize::Zeroizing;

const SHORTEST_PASSWORD: usize = 12;

const LONGEST_PASSWORD: usize = 1024;

#[derive(serde::Serialize)]
pub struct IcloudState {
    offered: bool,
    account: &'static str,
    exists: Option<bool>,
}

#[derive(serde::Deserialize)]
pub struct IcloudInput {
    action: String,
    password: Option<String>,
    confirm: Option<(String, String)>,
    recovery: Option<String>,
}

fn account_name(status: CloudStatus) -> &'static str {
    match status {
        CloudStatus::Available => "available",
        CloudStatus::NoAccount => "none",
        CloudStatus::Restricted => "restricted",
        CloudStatus::TemporarilyUnavailable => "unavailable",
        CloudStatus::Unknown => "unknown",
    }
}

pub fn cloud_error(error: Error) -> String {
    match error {
        Error::Conflict => "sync:icloud_exists".into(),
        Error::Denied => "sync:icloud_missing".into(),
        Error::Auth => "sync:icloud_password".into(),
        other => sync_error(&other),
    }
}

#[tauri::command]
pub async fn icloud_status(app: AppHandle, deep: Option<bool>) -> Result<IcloudState, String> {
    if !offered() || deep != Some(true) {
        return Ok(IcloudState {
            offered: offered(),
            account: "unknown",
            exists: None,
        });
    }

    let account = status().await?;
    let exists = match account {
        CloudStatus::Available => Some(
            has_cloud_account(&remote(&app)?)
                .await
                .map_err(cloud_error)?,
        ),
        _ => None,
    };

    Ok(IcloudState {
        offered: true,
        account: account_name(account),
        exists,
    })
}

fn checked_password(password: Option<String>) -> Result<Zeroizing<String>, String> {
    let password = Zeroizing::new(password.ok_or("sync:icloud_password")?);

    if !(SHORTEST_PASSWORD..=LONGEST_PASSWORD).contains(&password.len()) {
        return Err("sync:icloud_password_short".into());
    }

    Ok(password)
}

async fn signed_in(
    remote: &IcloudRemote,
    sync: &SyncState,
    space: Uuid,
    input: IcloudInput,
    previous: Option<&Access>,
) -> Result<Access, String> {
    match input.action.as_str() {
        "create" => {
            let password = checked_password(input.password)?;
            let key = confirmed_phrase(sync, input.confirm)?;

            create_cloud_account(remote, &password, &key, space).await
        }
        "join" => {
            let password = checked_password(input.password)?;

            join_cloud_account(remote, &password, previous).await
        }
        "recover" => {
            let words = Zeroizing::new(input.recovery.ok_or("sync:icloud_password")?);
            let key = c::recover(&words).map_err(|_| "sync:icloud_password")?;

            recover_cloud_account(remote, &key, previous).await
        }
        _ => return Err("Invalid action".into()),
    }
    .map_err(cloud_error)
}

async fn ready_icloud(app: &AppHandle) -> Result<IcloudRemote, String> {
    if status().await? != CloudStatus::Available {
        return Err("sync:icloud_signed_out".into());
    }

    remote(app)
}

fn previous_cloud_access(vault: &Vault, app: &AppHandle) -> Result<Option<Access>, String> {
    let stored = stored_access(vault, app)?;

    if stored.is_some() && !uses_icloud(vault, app)? {
        return Err("sync:relay_connected".into());
    }

    Ok(stored)
}

#[tauri::command]
pub async fn icloud_connect(
    app: AppHandle,
    vault: State<'_, Vault>,
    sync: State<'_, SyncState>,
    space: Uuid,
    input: IcloudInput,
) -> Result<Uuid, String> {
    let remote = ready_icloud(&app).await?;
    let _guard = sync.hold().await;
    let previous = previous_cloud_access(&vault, &app)?;
    let auth = signed_in(&remote, &sync, space, input, previous.as_ref()).await?;
    let spaces = cloud_space_list(&remote).await.map_err(cloud_error)?;
    let confirms_expected = confirms_expected_keys(&vault, &app, &auth)?;

    crate::attachments::uploads::change_access(&app, || {
        save_account(&vault, &app, &auth, &spaces, confirms_expected)?;

        mark_icloud(&vault, &app)
    })?;
    vault.access(&app, |store| engine::remember_fresh_sign_in(store, &auth))?;

    Ok(auth.space)
}
