use super::{
    SyncState, drive_sync,
    error_messages::sync_error,
    icloud::{AppBackend, backend},
    progress,
    session::renew_session,
    stored_account::{confirmed_access, excluded_spaces, for_space, syncs_here},
    workspaces::{fetch_spaces, refreshed_spaces, store_space_keys},
};

use crate::{notebook::vault::Vault, platform::app_lifecycle::pause_requested};
use kladde_store::Store;
use kladde_sync::{
    Backend,
    engine::{self, Report},
};

use serde::Serialize;
use std::collections::BTreeSet;
use tauri::{AppHandle, Emitter, Manager, State};
use uuid::Uuid;
use zeroize::Zeroizing;

const MAX_HINTS: usize = 4096;
const SYNC_PREFIX: &str = "sync:";
const STOPS_ROUND: [&str; 3] = ["offline", "busy", "auth"];
const UNSYNCED: &str = "unsynced";
const UNKNOWN: &str = "unknown";
const PAUSED: &str = "busy";
const AUTH: &str = "auth";
const ICLOUD_REKEYED: &str = "icloud_rekeyed";

struct Device<'a> {
    vault: &'a Vault,
    app: &'a AppHandle,
    space: Uuid,
}

#[derive(Clone, serde::Serialize)]
struct SyncedDoc {
    space: Uuid,
    id: Uuid,
}

impl engine::Local for Device<'_> {
    fn with<T>(
        &self,
        work: impl FnOnce(&mut Store) -> Result<T, kladde_store::Error>,
    ) -> Result<T, kladde_sync::Error> {
        let mut guard = self
            .vault
            .lock(self.app)
            .map_err(|_| kladde_sync::Error::Storage)?;
        let store = guard.as_mut().ok_or(kladde_sync::Error::Storage)?;

        work(store).map_err(engine::local_error)
    }

    fn changed(&self, id: Uuid) {
        let synced = SyncedDoc {
            space: self.space,
            id,
        };

        let _ = self.app.emit("sync-doc", synced);

        crate::drive::finder::changed(self.space);
        drive_sync::pulled(self.app, self.space);
        progress::advanced(self.app, self.space);
    }

    fn pulling(&self, docs: usize) {
        drive_sync::pulling(self.app, self.space, docs);
        progress::expect(self.app, self.space, docs);
    }

    fn pushing(&self, docs: usize) {
        progress::expect(self.app, self.space, docs);
    }

    fn pause_requested(&self) -> bool {
        pause_requested()
    }
}

#[tauri::command]
pub async fn sync_now(
    space: Uuid,
    full: Option<bool>,
    hints: Option<Vec<(Uuid, i64)>>,
    app: AppHandle,
) -> Result<Report, String> {
    let hints = hints.unwrap_or_default();
    let full = full.unwrap_or(true) || hints.len() > MAX_HINTS;
    let report = run_sync(&app, space, full, &hints).await;

    drive_sync::notice_drive();
    drive_sync::retry_now(space);

    report
}

#[derive(Serialize)]
pub struct OtherSpaces {
    arrived: Vec<Uuid>,
    problem: Option<String>,
}

#[tauri::command]
pub async fn sync_others(app: AppHandle, open: Option<Uuid>) -> Result<OtherSpaces, String> {
    let vault = app.state::<Vault>();
    let backend = backend(&vault, &app)?;
    let (access, spaces) =
        refreshed_spaces(&vault, &app, &app.state::<SyncState>(), &backend).await?;
    let excluded = excluded_spaces(&vault, &app, access.account)?;
    let before = local_spaces(&vault, &app)?;
    let mut problem = None;

    drop(access);

    for (space, _) in spaces.iter().filter(|(space, _)| {
        Some(*space) != open && !excluded.contains(space) && !drive_sync::follows(*space)
    }) {
        let outcome = run_sync(&app, *space, true, &[]).await;

        problem = problem.or_else(|| failure(&outcome));

        if stops_round(&outcome) {
            break;
        }
    }

    let after = local_spaces(&vault, &app)?;

    drive_sync::notice_drive();

    Ok(OtherSpaces {
        arrived: after.difference(&before).copied().collect(),
        problem,
    })
}

fn failure(outcome: &Result<Report, String>) -> Option<String> {
    let report = match outcome {
        Ok(report) => report,
        Err(problem) => return Some(problem.clone()),
    };

    match report.stopped {
        Some(UNSYNCED) => None,
        Some(code) => Some(format!("{SYNC_PREFIX}{code}")),
        None => (!report.failed.is_empty()).then(|| format!("{SYNC_PREFIX}{UNKNOWN}")),
    }
}

fn local_spaces(vault: &Vault, app: &AppHandle) -> Result<BTreeSet<Uuid>, String> {
    let spaces = vault.access(app, |store| store.spaces())?;

    Ok(spaces.into_iter().map(|(space, _)| space).collect())
}

fn stops_round(outcome: &Result<Report, String>) -> bool {
    let code = match outcome {
        Ok(report) => report.stopped,
        Err(problem) => problem.strip_prefix(SYNC_PREFIX),
    };

    code.is_some_and(|code| STOPS_ROUND.contains(&code))
}

pub async fn push_pending(app: &AppHandle) {
    for space in pending_spaces(app) {
        let _ = run_sync(app, space, false, &[]).await;
    }
}

fn pending_spaces(app: &AppHandle) -> Vec<Uuid> {
    let vault = app.state::<Vault>();
    let waiting = vault.access(app, |store| {
        let mut waiting = Vec::new();

        for (space, _) in store.spaces()? {
            if !store.outbox(space)?.is_empty() || !store.deletions(space)?.is_empty() {
                waiting.push(space);
            }
        }

        Ok(waiting)
    });
    let mut spaces: Vec<Uuid> = [crate::sync::live_watch::target(app), drive_sync::followed()]
        .into_iter()
        .flatten()
        .collect();

    for space in waiting.unwrap_or_default() {
        if !spaces.contains(&space) {
            spaces.push(space);
        }
    }

    spaces
}

fn held_back(mut report: Report, paused: bool) -> Report {
    if paused {
        report.stopped.get_or_insert(PAUSED);
    }

    report
}

pub(super) async fn run_sync(
    app: &AppHandle,
    space: Uuid,
    full: bool,
    hints: &[(Uuid, i64)],
) -> Result<Report, String> {
    let _hold = crate::platform::app_lifecycle::Hold::new();
    let paused = full && pause_requested();

    drive_sync::syncing(app, space);
    progress::started(app, space);
    let outcome = sync_documents(app, space, full && !paused, hints)
        .await
        .map(|report| held_back(report, paused));

    progress::finished(app, space);
    drive_sync::finished(app, space, &outcome);
    let report = outcome?;

    crate::attachments::search_index::wake();

    if report.stopped.is_none() {
        crate::attachments::uploads::start_upload(app, space);

        if full || !report.changed.is_empty() || !report.removed.is_empty() {
            crate::drive::offline::after_sync(app, space);
        }

        crate::drive::versions::after_sync();
    }

    Ok(report)
}

async fn sync_documents(
    app: &AppHandle,
    space: Uuid,
    full: bool,
    hints: &[(Uuid, i64)],
) -> Result<Report, String> {
    let sync = app.state::<SyncState>();
    let _guard = sync.hold_space(space).await;
    let vault = app.state::<Vault>();

    if !syncs_here(&vault, app, space)? {
        return Ok(unsynced());
    }

    let backend = backend(&vault, app)?;

    if !full {
        let stuck = sync.stuck_in(space);
        let mut report = sync_hinted_docs(app, &vault, &backend, space, hints, &stuck).await?;

        if !needs_complete(&report) || pause_requested() {
            report.failed.extend(still_stuck_docs(&stuck, hints));

            return Ok(in_terms_of(&backend, report));
        }
    }

    let report = sync_all_docs(app, &vault, &backend, space).await?;

    sync.remember_stuck(space, &report.failed);

    Ok(in_terms_of(&backend, report))
}

fn in_terms_of(backend: &AppBackend, mut report: Report) -> Report {
    if matches!(backend, Backend::Cloud(_)) && report.stopped == Some(AUTH) {
        report.stopped = Some(ICLOUD_REKEYED);
    }

    report
}

fn cloud_error(error: &kladde_sync::Error) -> String {
    match error {
        kladde_sync::Error::Auth => format!("{SYNC_PREFIX}{ICLOUD_REKEYED}"),
        other => sync_error(other),
    }
}

fn needs_complete(report: &Report) -> bool {
    report.stopped == Some("auth") || !report.failed.is_empty()
}

fn still_stuck_docs(stuck: &BTreeSet<Uuid>, hints: &[(Uuid, i64)]) -> Vec<Uuid> {
    let hinted = |id: &Uuid| hints.iter().any(|(doc, _)| doc == id);

    stuck.iter().filter(|id| !hinted(id)).copied().collect()
}

async fn sync_hinted_docs(
    app: &AppHandle,
    vault: &Vault,
    backend: &AppBackend,
    space: Uuid,
    hints: &[(Uuid, i64)],
    stuck: &BTreeSet<Uuid>,
) -> Result<Report, String> {
    let access = for_space(vault, app, space)?;
    let local = Device { vault, app, space };

    let mut report = Report::default();

    engine::sync_changes_except(&local, backend, &access, hints, stuck, &mut report).await;

    Ok(report)
}

async fn sync_latest_once(
    app: &AppHandle,
    vault: &Vault,
    backend: &AppBackend,
    space: Uuid,
) -> Result<Report, kladde_sync::Error> {
    let access = for_space(vault, app, space).map_err(|_| kladde_sync::Error::Storage)?;
    let local = Device { vault, app, space };

    let mut report = Report::default();

    engine::sync_latest(&local, backend, &access, &mut report).await?;

    Ok(report)
}

async fn sync_all_docs(
    app: &AppHandle,
    vault: &Vault,
    backend: &AppBackend,
    space: Uuid,
) -> Result<Report, String> {
    let Backend::Relay(client) = backend else {
        return sync_latest_once(app, vault, backend, space)
            .await
            .map_err(|e| cloud_error(&e));
    };

    let used = Zeroizing::new(for_space(vault, app, space)?.token.clone());

    match sync_latest_once(app, vault, backend, space).await {
        Err(kladde_sync::Error::Auth) => {}
        outcome => return outcome.map_err(|e| sync_error(&e)),
    }

    renew_session(vault, app, client, &used)
        .await
        .map_err(|e| sync_error(&e))?;

    match sync_latest_once(app, vault, backend, space).await {
        Err(kladde_sync::Error::Auth) => unsynced_if_removed(app, vault, client, space).await,
        renewed => renewed.map_err(|e| sync_error(&e)),
    }
}

async fn unsynced_if_removed(
    app: &AppHandle,
    vault: &Vault,
    client: &reqwest::Client,
    space: Uuid,
) -> Result<Report, String> {
    let refused = sync_error(&kladde_sync::Error::Auth);
    let access = confirmed_access(vault, app)?.ok_or("Not connected")?;
    let Ok(spaces) = fetch_spaces(client, &access).await else {
        return Err(refused);
    };

    if spaces.iter().any(|(listed, _)| *listed == space) {
        return Err(refused);
    }

    store_space_keys(vault, app, &access, &spaces)?;

    Ok(unsynced())
}

fn unsynced() -> Report {
    Report {
        stopped: Some(UNSYNCED),
        ..Report::default()
    }
}

#[tauri::command(async)]
pub fn discard_rescued(
    app: AppHandle,
    vault: State<'_, Vault>,
    space: Uuid,
    id: Uuid,
) -> Result<(), String> {
    let access = for_space(&vault, &app, space)?;
    let local = Device {
        vault: &vault,
        app: &app,
        space,
    };

    engine::discard_rescued(&local, &access, id).map_err(|e| sync_error(&e))
}

#[tauri::command]
pub async fn repair_sync(space: Uuid, app: AppHandle) -> Result<(), String> {
    let sync = app.state::<SyncState>();
    let _guard = sync.hold_space(space).await;
    let vault = app.state::<Vault>();
    let access = for_space(&vault, &app, space)?;
    let local = Device {
        vault: &vault,
        app: &app,
        space,
    };

    engine::resync(&local, &access).map_err(|e| sync_error(&e))
}
