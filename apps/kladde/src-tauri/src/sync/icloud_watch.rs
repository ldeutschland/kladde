use super::{
    document_sync::run_sync,
    drive_sync,
    icloud::{remote, uses_icloud},
    live_watch,
    stored_account::syncs_here,
};

use crate::notebook::vault::Vault;
use kladde_sync::{Error, cloud::ChangedSpaces};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::Notify;
use uuid::Uuid;

pub const TOKEN_KEY: &str = "icloud-zones-token";

const SOON: Duration = Duration::from_secs(2);
const FIRST: Duration = Duration::from_secs(4);
const CALMEST: Duration = Duration::from_secs(30);
const UNUSED: Duration = Duration::from_secs(60);
const ACCOUNT_EVENT: &str = "sync-account";

static POKE: Notify = Notify::const_new();

pub fn start(app: AppHandle) {
    tauri::async_runtime::spawn(watch(app));
}

pub fn poke() {
    POKE.notify_one();
}

fn calmer(pause: Duration) -> Duration {
    (pause * 3 / 2).clamp(FIRST, CALMEST)
}

fn watched(app: &AppHandle) -> bool {
    let vault = app.state::<Vault>();

    !crate::platform::app_lifecycle::away() && uses_icloud(&vault, app).unwrap_or(false)
}

async fn watch(app: AppHandle) {
    let mut pause = FIRST;

    loop {
        let poked = tokio::time::timeout(pause, POKE.notified()).await.is_ok();

        if !watched(&app) {
            pause = UNUSED;
            continue;
        }

        pause = match poll(&app).await {
            Ok(true) => SOON,
            Ok(false) => calmer(pause),
            Err(()) => {
                if poked {
                    follow_everything(&app);
                }

                CALMEST
            }
        };
    }
}

fn follow_everything(app: &AppHandle) {
    live_watch::icloud_changed(app);
    drive_sync::wake();
}

fn known_token(app: &AppHandle) -> Result<Option<Vec<u8>>, ()> {
    let vault = app.state::<Vault>();

    vault
        .access(app, |store| store.state(TOKEN_KEY))
        .map_err(drop)
}

fn keep_token(app: &AppHandle, token: Option<&[u8]>) -> Result<(), ()> {
    let vault = app.state::<Vault>();
    let kept = vault.access(app, |store| match token {
        Some(token) => store.set_state(TOKEN_KEY, token),
        None => store.clear_state(TOKEN_KEY),
    });

    kept.map_err(drop)
}

async fn poll(app: &AppHandle) -> Result<bool, ()> {
    let known = known_token(app)?;
    let remote = remote(app).map_err(drop)?;
    let changed = match remote.changed_spaces(known.as_deref()).await {
        Ok(changed) => changed,
        Err(Error::Stale) => {
            keep_token(app, None)?;
            follow_everything(app);

            return Ok(true);
        }
        Err(_) => return Err(()),
    };

    keep_token(app, Some(&changed.token))?;

    if known.is_none() || !changed.any() {
        return Ok(false);
    }

    follow(app, &changed).await;

    Ok(true)
}

fn syncs_elsewhere(app: &AppHandle, space: Uuid) -> bool {
    let vault = app.state::<Vault>();
    let local = vault
        .access(app, |store| store.spaces())
        .is_ok_and(|spaces| spaces.iter().any(|(id, _)| *id == space));

    local && syncs_here(&vault, app, space).unwrap_or(false)
}

async fn follow(app: &AppHandle, changed: &ChangedSpaces) {
    if !changed.parts.is_empty() {
        crate::attachments::downloads::wake();
    }

    if changed.account {
        let _ = app.emit(ACCOUNT_EVENT, ());
    }

    let open = live_watch::target(app);

    for space in &changed.documents {
        if Some(*space) == open {
            live_watch::remote_changed(app, *space);
        } else if drive_sync::follows(*space) {
            drive_sync::wake();
        } else if syncs_elsewhere(app, *space) {
            let _ = run_sync(app, *space, true, &[]).await;
        }
    }
}
