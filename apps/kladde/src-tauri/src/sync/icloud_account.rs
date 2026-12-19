use super::{
    SyncState,
    account_setup::confirmed_phrase,
    cloudkit::CloudStatus,
    error_messages::sync_error,
    icloud::{
        IcloudRemote, mark_icloud, offered, remember_identity, remote, status, subscribe,
        uses_icloud,
    },
    stored_account::{confirms_expected_keys, save_account, stored_access, stored_keysets},
};

use crate::notebook::vault::Vault;
use kladde_crypto::{self as c, Key};
use kladde_sync::{
    Error,
    account::{
        Access, CloudProof, cloud_space_list, create_cloud_account, has_cloud_account,
        join_cloud_account, rotate_cloud_keys,
    },
    engine,
};

use tauri::{AppHandle, State};
use uuid::Uuid;
use zeroize::Zeroizing;

const SHORTEST_PASSWORD: usize = 12;

const LONGEST_PASSWORD: usize = 1024;

const SIGNED_OUT: &str = "sync:icloud_signed_out";

#[derive(serde::Serialize)]
pub struct IcloudState {
    offered: bool,
    account: &'static str,
    exists: Option<bool>,
}

#[derive(serde::Deserialize)]
pub struct IcloudInput {
    action: String,
    password: Option<Zeroizing<String>>,
    previous: Option<Zeroizing<String>>,
    confirm: Option<(String, String)>,
    recovery: Option<Zeroizing<String>>,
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
        Error::Stale => "sync:icloud_busy_keys".into(),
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

fn checked_password(password: Option<Zeroizing<String>>) -> Result<Zeroizing<String>, String> {
    let password = password.ok_or("sync:icloud_password")?;

    if !(SHORTEST_PASSWORD..=LONGEST_PASSWORD).contains(&password.len()) {
        return Err("sync:icloud_password_short".into());
    }

    Ok(password)
}

fn recovery_key(words: Option<Zeroizing<String>>) -> Result<Key, String> {
    let words = words.ok_or("sync:icloud_password")?;

    c::recover(&words).map_err(|_| "sync:icloud_password".into())
}

async fn rotated(
    remote: &IcloudRemote,
    sync: &SyncState,
    proof: CloudProof<'_>,
    input: &mut IcloudInput,
) -> Result<Access, String> {
    let password = checked_password(input.password.take())?;
    let key = confirmed_phrase(sync, input.confirm.take())?;

    rotate_cloud_keys(remote, proof, &password, &key)
        .await
        .map_err(cloud_error)?;

    join_cloud_account(remote, &password, None)
        .await
        .map_err(cloud_error)
}

async fn signed_in(
    remote: &IcloudRemote,
    sync: &SyncState,
    space: Uuid,
    mut input: IcloudInput,
    previous: Option<&Access>,
) -> Result<Access, String> {
    match input.action.as_str() {
        "create" => {
            let password = checked_password(input.password)?;
            let key = confirmed_phrase(sync, input.confirm)?;

            create_cloud_account(remote, &password, &key, space)
                .await
                .map_err(cloud_error)
        }
        "join" => {
            let password = checked_password(input.password)?;

            join_cloud_account(remote, &password, previous)
                .await
                .map_err(cloud_error)
        }
        "recover" => {
            let old = recovery_key(input.recovery.take())?;

            rotated(remote, sync, CloudProof::Recovery(&old), &mut input).await
        }
        "change" | "revoke" => {
            let old = input.previous.take().ok_or("sync:icloud_password")?;

            if input
                .password
                .as_ref()
                .is_some_and(|new| new.as_str() == old.as_str())
            {
                return Err("sync:icloud_same_password".into());
            }

            rotated(remote, sync, CloudProof::Password(&old), &mut input).await
        }
        _ => Err("Invalid action".into()),
    }
}

async fn ready_icloud(app: &AppHandle) -> Result<(IcloudRemote, String), String> {
    if status().await? != CloudStatus::Available {
        return Err(SIGNED_OUT.into());
    }

    let remote = remote(app)?;
    let identity = remote.db().identity().await.map_err(|_| SIGNED_OUT)?;

    Ok((remote, identity))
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
    let (remote, identity) = ready_icloud(&app).await?;
    let _guard = sync.hold().await;
    let previous = previous_cloud_access(&vault, &app)?;
    let auth = signed_in(&remote, &sync, space, input, previous.as_ref()).await?;
    let known = match previous.filter(|previous| previous.account == auth.account) {
        Some(previous) => stored_keysets(&vault, &app, &previous)?,
        None => Vec::new(),
    };

    let spaces = cloud_space_list(&remote, &auth, &known)
        .await
        .map_err(cloud_error)?;
    let confirms_expected = confirms_expected_keys(&vault, &app, &auth)?;

    crate::attachments::uploads::change_access(&app, || {
        save_account(&vault, &app, &auth, &spaces, confirms_expected)?;
        remember_identity(&vault, &app, &identity)?;

        mark_icloud(&vault, &app)
    })?;
    vault.access(&app, |store| engine::remember_fresh_sign_in(store, &auth))?;
    subscribe(app.clone());

    Ok(auth.space)
}
