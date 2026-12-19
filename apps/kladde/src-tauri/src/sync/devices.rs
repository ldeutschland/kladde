use super::{
    SyncState,
    error_messages::{sync_error, to_message},
    icloud::{AppBackend, backend, forget_icloud, uses_icloud},
    icloud_account::cloud_error,
    session::{backend_access, end_session},
    stored_account::{confirmed_access, for_space, forget_account, stored_access},
};

use crate::notebook::vault::Vault;
use kladde_sync::{
    Backend, Origin,
    account::{self, Access},
    engine,
};

use tauri::{AppHandle, State};
use uuid::Uuid;
use zeroize::Zeroizing;

type AccountInfo = (String, String, Uuid, Uuid, &'static str);

const RELAY: &str = "relay";

const ICLOUD: &str = "icloud";

fn info(access: &Access, kind: &'static str) -> AccountInfo {
    (
        access.origin.clone(),
        access.username.clone(),
        access.space,
        access.cert.device,
        kind,
    )
}

#[tauri::command(async)]
pub fn account_info(
    app: AppHandle,
    vault: State<Vault>,
    space: Option<Uuid>,
) -> Result<Option<AccountInfo>, String> {
    let kind = match uses_icloud(&vault, &app)? {
        true => ICLOUD,
        false => RELAY,
    };

    let Some(space) = space else {
        return Ok(confirmed_access(&vault, &app)?.map(|access| info(&access, kind)));
    };

    if confirmed_access(&vault, &app)?.is_none() {
        return Ok(None);
    }

    Ok(for_space(&vault, &app, space)
        .ok()
        .map(|access| info(&access, kind)))
}

#[tauri::command]
pub async fn device_action(
    app: AppHandle,
    vault: State<'_, Vault>,
    sync: State<'_, SyncState>,
    action: String,
    password: Option<String>,
) -> Result<Vec<Uuid>, String> {
    let password = password.map(Zeroizing::new);
    let _guard = sync.hold().await;

    if action == "disconnect" {
        return disconnect(&app, &vault, &sync);
    }

    if !matches!(action.as_str(), "list" | "erase") {
        return Err("Invalid action".into());
    }

    let backend = backend(&vault, &app)?;
    let auth = backend_access(&vault, &app, &backend).await?;

    if action == "list" {
        return list_devices(&backend, &auth).await;
    }

    let password = password.ok_or("Current password required")?;

    erase_account(&backend, &auth, &password).await?;
    forget_account(&vault, &app)?;
    forget_icloud(&vault, &app)?;

    Ok(vec![])
}

fn disconnect(app: &AppHandle, vault: &Vault, sync: &SyncState) -> Result<Vec<Uuid>, String> {
    let session = stored_access(vault, app).ok().flatten();
    let relay = !uses_icloud(vault, app)?;

    forget_account(vault, app)?;
    forget_icloud(vault, app)?;
    sync.phrase.lock().map_err(|_| "Recovery")?.take();

    if let Some(session) = session.filter(|_| relay) {
        end_session(session);
    }

    Ok(vec![])
}

async fn list_devices(backend: &AppBackend, auth: &Access) -> Result<Vec<Uuid>, String> {
    let http = match backend {
        Backend::Relay(http) => http,
        Backend::Cloud(remote) => return account::cloud_devices(remote).await.map_err(cloud_error),
    };

    let r = engine::call(http, auth, reqwest::Method::GET, "v1/devices")
        .await
        .map_err(|e| sync_error(&e))?;
    kladde_sync::json_limited(r, 2_000_000)
        .await
        .map_err(to_message)
}

async fn erase_account(backend: &AppBackend, auth: &Access, password: &str) -> Result<(), String> {
    let http = match backend {
        Backend::Relay(http) => http,
        Backend::Cloud(remote) => {
            return account::erase_cloud_account(remote, auth, password)
                .await
                .map_err(cloud_error);
        }
    };

    let origin = Origin::parse(&auth.origin).map_err(to_message)?;

    account::erase(http, &origin, auth, password)
        .await
        .map_err(|e| match e {
            kladde_sync::Error::Auth => "Password incorrect".into(),
            other => sync_error(&other),
        })
}
