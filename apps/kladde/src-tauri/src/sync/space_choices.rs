use super::{
    SyncState,
    error_messages::sync_error,
    icloud::{AppBackend, backend},
    live_watch,
    session::backend_access,
    sign_out::waiting_files,
    stored_account::{
        confirmed_access, excluded_spaces, excluded_state, forget_space, is_excluded,
        known_remote_spaces, space_access, stored_access,
    },
    workspaces::refreshed_spaces,
};

use crate::{attachments::part_files, notebook::vault::Vault};
use kladde_store::Store;
use kladde_sync::{Channel, Remote, account::Access, engine};
use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

use tauri::{AppHandle, State};
use uuid::Uuid;

const MAX_TITLE_CHARS: usize = 200;
pub const EXCLUDED_MARK: &[u8] = &[1];
const UNKNOWN_SPACE: &str = "Unknown workspace";
const FIRST_SPACE_STAYS: &str = "The account's first notebook stays on the server";
const NOT_ON_DEVICE: &str = "Workspace not on this device";
const LAST_SPACE_STAYS: &str = "The last notebook on this device stays";
const UNSYNCED_CHANGES: &str = "Notebook has unsynced changes";

#[derive(Serialize)]
pub struct Choice {
    id: Uuid,
    title: Option<String>,
    local: bool,
    remote: bool,
    excluded: bool,
    primary: bool,
    drive: bool,
}

#[derive(Clone)]
struct SpaceRoot {
    title: String,
    drive: bool,
}

impl SpaceRoot {
    fn notebook(title: String) -> Self {
        Self {
            title,
            drive: false,
        }
    }

    fn drive() -> Self {
        Self {
            title: String::new(),
            drive: true,
        }
    }
}

struct Known {
    primary: Uuid,
    local: Vec<(Uuid, SpaceRoot)>,
    remote: BTreeSet<Uuid>,
    excluded: BTreeSet<Uuid>,
}

fn synced_drive(vault: &Vault, app: &AppHandle, remote: &BTreeSet<Uuid>) -> Option<Uuid> {
    crate::drive::local_drive(app, vault).filter(|drive| remote.contains(drive))
}

fn local_roots(
    vault: &Vault,
    app: &AppHandle,
    remote: &BTreeSet<Uuid>,
) -> Result<Vec<(Uuid, SpaceRoot)>, String> {
    let notebooks = vault.access(app, |store| store.spaces())?;
    let mut roots: Vec<(Uuid, SpaceRoot)> = notebooks
        .into_iter()
        .map(|(id, title)| (id, SpaceRoot::notebook(title)))
        .collect();

    roots.extend(synced_drive(vault, app, remote).map(|drive| (drive, SpaceRoot::drive())));

    Ok(roots)
}

impl Known {
    fn read(
        vault: &Vault,
        app: &AppHandle,
        access: &Access,
        remote: BTreeSet<Uuid>,
    ) -> Result<Self, String> {
        Ok(Self {
            primary: access.space,
            local: local_roots(vault, app, &remote)?,
            remote,
            excluded: excluded_spaces(vault, app, access.account)?,
        })
    }

    fn remote_only(&self) -> Vec<Uuid> {
        let local: BTreeSet<Uuid> = self.local.iter().map(|(id, _)| *id).collect();

        self.remote
            .iter()
            .filter(|id| !local.contains(id))
            .copied()
            .collect()
    }

    fn choice(&self, id: Uuid, root: Option<SpaceRoot>, local: bool) -> Choice {
        Choice {
            id,
            drive: root.as_ref().is_some_and(|root| root.drive),
            title: root.map(|root| root.title),
            local,
            remote: self.remote.contains(&id),
            excluded: self.excluded.contains(&id),
            primary: id == self.primary,
        }
    }

    fn choices(&self, roots: &BTreeMap<Uuid, SpaceRoot>) -> Vec<Choice> {
        let mut choices: Vec<Choice> = self
            .local
            .iter()
            .map(|(id, root)| self.choice(*id, Some(root.clone()), true))
            .collect();

        for id in self.remote_only() {
            choices.push(self.choice(id, roots.get(&id).cloned(), false));
        }

        choices
    }
}

async fn root_of(
    socket: &mut impl Channel,
    vault: &Vault,
    app: &AppHandle,
    space: Uuid,
) -> Result<Option<SpaceRoot>, kladde_sync::Error> {
    let Ok(reader) = space_access(vault, app, space) else {
        return Ok(None);
    };

    let root = engine::space_root(socket, &reader).await?;

    Ok(root.map(|(kind, title)| SpaceRoot {
        title: title.chars().take(MAX_TITLE_CHARS).collect(),
        drive: kind == kladde_store::DRIVE,
    }))
}

async fn remote_roots(
    vault: &Vault,
    app: &AppHandle,
    backend: &AppBackend,
    access: &Access,
    spaces: &[Uuid],
) -> BTreeMap<Uuid, SpaceRoot> {
    let mut roots = BTreeMap::new();

    if spaces.is_empty() {
        return roots;
    }

    let Ok(mut socket) = backend.channel(access).await else {
        return roots;
    };

    for space in spaces {
        match root_of(&mut socket, vault, app, *space).await {
            Ok(Some(root)) => {
                roots.insert(*space, root);
            }
            Ok(None) => {}
            Err(_) => match backend.channel(access).await {
                Ok(fresh) => socket = fresh,
                Err(_) => break,
            },
        }
    }

    roots
}

#[tauri::command]
pub async fn sync_choices(
    app: AppHandle,
    vault: State<'_, Vault>,
    sync: State<'_, SyncState>,
    refresh: bool,
) -> Result<Vec<Choice>, String> {
    if !refresh {
        let access = confirmed_access(&vault, &app)?.ok_or("Not connected")?;
        let remote = known_remote_spaces(&vault, &app, &access)?;

        return Ok(Known::read(&vault, &app, &access, remote)?.choices(&BTreeMap::new()));
    }

    let backend = backend(&vault, &app)?;
    let (access, spaces) = refreshed_spaces(&vault, &app, &sync, &backend).await?;
    let remote = spaces.iter().map(|(space, _)| *space).collect();
    let known = Known::read(&vault, &app, &access, remote)?;
    let roots = remote_roots(&vault, &app, &backend, &access, &known.remote_only()).await;

    Ok(known.choices(&roots))
}

#[tauri::command(async)]
pub fn exclude_space(
    app: AppHandle,
    vault: State<Vault>,
    space: Uuid,
    excluded: bool,
) -> Result<(), String> {
    let access = confirmed_access(&vault, &app)?.ok_or("Not connected")?;
    let marker = excluded_state(access.account, space);

    if excluded && !known_remote_spaces(&vault, &app, &access)?.contains(&space) {
        return Err(UNKNOWN_SPACE.into());
    }

    vault.access(&app, |store| {
        if excluded {
            store.set_state(&marker, EXCLUDED_MARK)
        } else {
            store.clear_state(&marker)
        }
    })?;
    live_watch::wake(&app);
    super::drive_sync::wake();

    Ok(())
}

fn check_removable(
    vault: &Vault,
    app: &AppHandle,
    access: &Access,
    space: Uuid,
) -> Result<(), String> {
    if space == access.space {
        return Err(FIRST_SPACE_STAYS.into());
    }

    if !known_remote_spaces(vault, app, access)?.contains(&space) {
        return Err(UNKNOWN_SPACE.into());
    }

    if vault
        .access(app, |store| store.get(space))?
        .is_none_or(|n| n.kind != "workspace")
    {
        return Err(NOT_ON_DEVICE.into());
    }

    Ok(())
}

#[tauri::command]
pub async fn remove_space(
    app: AppHandle,
    vault: State<'_, Vault>,
    sync: State<'_, SyncState>,
    space: Uuid,
) -> Result<(), String> {
    let _guard = sync.hold().await;
    let backend = backend(&vault, &app)?;
    let access = backend_access(&vault, &app, &backend).await?;

    check_removable(&vault, &app, &access, space)?;
    engine::remove_space(&backend, &access, space)
        .await
        .map_err(|e| sync_error(&e))?;
    forget_space(&vault, &app, access.account, space)?;
    live_watch::wake(&app);
    super::drive_sync::wake();

    Ok(())
}

fn check_deletable(vault: &Vault, app: &AppHandle, space: Uuid) -> Result<(), String> {
    let spaces = vault.access(app, |store| store.spaces())?;

    if !spaces.iter().any(|(id, _)| *id == space) {
        return Err(NOT_ON_DEVICE.into());
    }

    if spaces.len() < 2 {
        return Err(LAST_SPACE_STAYS.into());
    }

    Ok(())
}

fn remote_account(vault: &Vault, app: &AppHandle, space: Uuid) -> Result<Option<Uuid>, String> {
    let Some(access) = stored_access(vault, app)? else {
        return Ok(None);
    };

    let on_server = known_remote_spaces(vault, app, &access)?.contains(&space);

    Ok(on_server.then_some(access.account))
}

fn holds_unsent(
    store: &Store,
    dir: &Path,
    account: Uuid,
    space: Uuid,
) -> Result<bool, kladde_store::Error> {
    Ok(store.has_unsynced_changes(space)? || waiting_files(store, dir, account, space)? > 0)
}

fn check_synced(vault: &Vault, app: &AppHandle, account: Uuid, space: Uuid) -> Result<(), String> {
    if is_excluded(vault, app, account, space)? {
        return Ok(());
    }

    let dir = part_files::folder(app)?;
    let unsynced = vault.access(app, |store| holds_unsent(store, &dir, account, space))?;

    if unsynced {
        return Err(UNSYNCED_CHANGES.into());
    }

    Ok(())
}

fn delete_here(vault: &Vault, app: &AppHandle, space: Uuid) -> Result<(), String> {
    let account = remote_account(vault, app, space)?;

    if let Some(account) = account {
        check_synced(vault, app, account, space)?;
    }

    vault.access(app, |store| {
        store.delete_space(space)?;

        store.clear_state(&crate::ai::policy_key(space))
    })?;

    let Some(account) = account else {
        return Ok(());
    };

    let marker = excluded_state(account, space);

    vault.access(app, |store| store.set_state(&marker, EXCLUDED_MARK))
}

#[tauri::command]
pub async fn delete_space(
    app: AppHandle,
    vault: State<'_, Vault>,
    sync: State<'_, SyncState>,
    space: Uuid,
) -> Result<(), String> {
    let _guard = sync.hold().await;

    check_deletable(&vault, &app, space)?;
    crate::attachments::uploads::change_access(&app, || delete_here(&vault, &app, space))?;
    live_watch::wake(&app);
    super::drive_sync::wake();

    Ok(())
}

#[cfg(test)]
mod tests;
