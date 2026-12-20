use super::{
    error_messages::sync_error,
    stored_account::{ACCOUNT, confirmed_access, for_space},
};

use crate::notebook::vault::Vault;
use kladde_sync::{
    Origin,
    account::{self, Access},
    engine,
};

use kladde_store::Store;
use tauri::AppHandle;
use zeroize::Zeroizing;

pub fn end_session(session: Access) {
    tauri::async_runtime::spawn(async move {
        let Ok(http) = kladde_sync::http() else {
            return;
        };

        let _ = engine::call(&http, &session, reqwest::Method::DELETE, "v1/session").await;
    });
}

static RENEWING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

pub fn current_token(vault: &Vault, app: &AppHandle) -> Zeroizing<String> {
    let access = confirmed_access(vault, app).ok().flatten();

    Zeroizing::new(
        access
            .map(|access| access.token.clone())
            .unwrap_or_default(),
    )
}

pub async fn renew_session(
    vault: &Vault,
    app: &AppHandle,
    client: &reqwest::Client,
    refused: &str,
) -> Result<(), kladde_sync::Error> {
    let _renewing = RENEWING.lock().await;
    let access = confirmed_access(vault, app)
        .map_err(|_| kladde_sync::Error::Storage)?
        .ok_or(kladde_sync::Error::Auth)?;

    if access.token != refused {
        return Ok(());
    }

    let origin = Origin::parse(&access.origin)?;
    let token = Zeroizing::new(account::renew(client, &origin, &access).await?);

    vault
        .access(app, |store| keep_renewed(store, refused, &token))
        .map_err(|_| kladde_sync::Error::Storage)
}

fn keep_renewed(store: &mut Store, refused: &str, token: &str) -> Result<(), kladde_store::Error> {
    let stored = store.state(ACCOUNT)?.map(Zeroizing::new);
    let Some(mut access) = stored.and_then(|bytes| Access::from_json(&bytes).ok()) else {
        return Ok(());
    };

    if access.token != refused {
        return Ok(());
    }

    access.token = token.into();
    let bytes = serde_json::to_vec(&access).map_err(|_| kladde_store::Error::Invalid)?;

    store.set_state(ACCOUNT, &Zeroizing::new(bytes))
}

pub async fn renewed_access(
    app: &AppHandle,
    vault: &Vault,
    client: &reqwest::Client,
    refused: &Access,
) -> Result<Access, String> {
    renew_session(vault, app, client, &refused.token)
        .await
        .map_err(|e| sync_error(&e))?;

    for_space(vault, app, refused.space)
}

pub async fn backend_access(
    vault: &Vault,
    app: &AppHandle,
    backend: &super::icloud::AppBackend,
) -> Result<Access, String> {
    match backend {
        kladde_sync::Backend::Relay(client) => fresh_access(vault, app, client).await,
        kladde_sync::Backend::Cloud(_) => {
            confirmed_access(vault, app)?.ok_or_else(|| "Not connected".into())
        }
    }
}

pub async fn fresh_access(
    vault: &Vault,
    app: &AppHandle,
    client: &reqwest::Client,
) -> Result<Access, String> {
    let access = confirmed_access(vault, app)?.ok_or("Not connected")?;

    match engine::call(client, &access, reqwest::Method::GET, "v1/workspaces").await {
        Ok(_) => return Ok(access),
        Err(kladde_sync::Error::Auth) => {}
        Err(e) => return Err(sync_error(&e)),
    }

    let refused = Zeroizing::new(access.token.clone());

    drop(access);
    renew_session(vault, app, client, &refused)
        .await
        .map_err(|e| sync_error(&e))?;
    confirmed_access(vault, app)?.ok_or_else(|| "Not connected".into())
}
