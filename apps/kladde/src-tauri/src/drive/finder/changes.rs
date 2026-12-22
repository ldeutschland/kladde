use super::{
    eviction::note_use,
    exchange,
    journal::Item,
    refresh,
    requests::{self, Change},
    with_journal, with_running,
};

use crate::{
    attachments::file_reading,
    drive::import::{self, Picked},
    notebook::vault::Vault,
};

use std::path::PathBuf;
use tauri::{AppHandle, Manager};
use uuid::Uuid;

pub const NOT_FOUND: &str = "notFound";
pub const INVALID: &str = "invalid";
pub const EXCLUDED: &str = "excluded";
pub const UNAVAILABLE: &str = "unavailable";
const TOO_LARGE: &str = "tooLarge";
const LARGE_FILE: &str = "File too large";

pub struct NewFile {
    pub parent: Option<Uuid>,
    pub name: String,
    pub file: Uuid,
    pub modified: i64,
    pub merge: bool,
}

pub struct Edit {
    pub id: Uuid,
    pub name: Option<String>,
    pub moved: bool,
    pub parent: Option<Uuid>,
    pub file: Option<Uuid>,
    pub modified: i64,
    pub used: bool,
    pub trashed: bool,
    pub base: Option<Uuid>,
}

fn named(name: &str) -> Result<String, String> {
    let cleaned = import::clean_name(name).ok_or(INVALID)?;

    if import::is_junk(&cleaned) {
        return Err(EXCLUDED.into());
    }

    Ok(cleaned)
}

fn root() -> Result<PathBuf, String> {
    with_running(|running| running.root.clone()).ok_or_else(|| UNAVAILABLE.into())
}

fn known(id: Uuid) -> Result<Item, String> {
    with_journal(|journal| journal.item(id).cloned())
        .ok_or(UNAVAILABLE)?
        .ok_or_else(|| NOT_FOUND.into())
}

fn folder_exists(place: Option<Uuid>) -> Result<(), String> {
    match with_journal(|journal| journal.is_folder(place)) {
        Some(true) => Ok(()),
        Some(false) => Err(NOT_FOUND.into()),
        None => Err(UNAVAILABLE.into()),
    }
}

fn twin(parent: Option<Uuid>, name: &str, folder: bool) -> Option<Item> {
    with_journal(|journal| journal.child_named(parent, name, folder).cloned()).flatten()
}

fn settled(app: &AppHandle, id: Option<Uuid>) -> Result<Item, String> {
    refresh(app);

    known(id.ok_or(requests::FAILED)?)
}

fn picked(file: Uuid, name: &str, modified: i64) -> Result<Picked, String> {
    let found = exchange::incoming(&root()?, file, name, modified).map_err(|problem| {
        if problem == LARGE_FILE {
            TOO_LARGE.to_string()
        } else {
            INVALID.to_string()
        }
    })?;
    let mut remembered = import::remember(vec![found], import::extension_media)?;

    remembered.pop().ok_or_else(|| UNAVAILABLE.into())
}

fn forget_picked(picked: &Picked) {
    if let Ok(source) = import::take(picked.token) {
        import::discard(&source);
    }
}

async fn asked(app: &AppHandle, change: Change, picked: Option<&Picked>) -> Result<Item, String> {
    let outcome = requests::ask(app, change).await;

    if let (Err(_), Some(picked)) = (&outcome, picked) {
        forget_picked(picked);
    }

    settled(app, outcome?)
}

pub fn find_file(parent: Option<Uuid>, name: &str) -> Result<Option<Item>, String> {
    let name = named(name)?;

    folder_exists(parent)?;

    Ok(twin(parent, &name, false))
}

pub async fn create_folder(
    app: &AppHandle,
    parent: Option<Uuid>,
    name: &str,
) -> Result<Item, String> {
    let name = named(name)?;

    folder_exists(parent)?;

    if let Some(existing) = twin(parent, &name, true) {
        return Ok(existing);
    }

    asked(app, Change::CreateFolder { parent, name }, None).await
}

fn already_there(new: &NewFile, name: &str, size: u64) -> Option<Item> {
    twin(new.parent, name, false).filter(|item| new.merge && item.size == size)
}

pub async fn create_file(app: &AppHandle, new: NewFile) -> Result<Item, String> {
    let root = root()?;
    let checked = named(&new.name).and_then(|name| folder_exists(new.parent).map(|()| name));
    let name = checked.inspect_err(|_| exchange::discard_incoming(&root, new.file))?;
    let picked = picked(new.file, &name, new.modified)?;

    if let Some(existing) = already_there(&new, &name, picked.size) {
        forget_picked(&picked);

        return Ok(existing);
    }

    let change = Change::CreateFile {
        parent: new.parent,
        picked: picked.clone(),
    };

    let created = asked(app, change, Some(&picked)).await?;

    note_use(app, created.id);

    Ok(created)
}

fn content_of(edit: &Edit, item: &Item, name: &str) -> Result<Option<Picked>, String> {
    let Some(file) = edit.file else {
        return Ok(None);
    };

    if item.folder {
        exchange::discard_incoming(&root()?, file);

        return Err(INVALID.into());
    }

    picked(file, name, edit.modified).map(Some)
}

fn discard_content(edit: &Edit) {
    if let (Some(file), Ok(root)) = (edit.file, root()) {
        exchange::discard_incoming(&root, file);
    }
}

async fn store_content(app: &AppHandle, edit: &Edit, item: &Item) -> Result<Item, String> {
    let picked = content_of(edit, item, &item.name)?;
    let change = Change::Update {
        id: edit.id,
        name: None,
        moved: false,
        parent: None,
        picked: picked.clone(),
        base: edit.base,
    };

    asked(app, change, picked.as_ref()).await
}

async fn trash(app: &AppHandle, edit: &Edit, item: Item) -> Result<Item, String> {
    let item = match edit.file {
        Some(_) => store_content(app, edit, &item).await?,
        None => item,
    };

    if item.trashed {
        return Ok(item);
    }

    requests::ask(app, Change::Trash { id: item.id }).await?;

    settled(app, Some(item.id))
}

async fn restore(app: &AppHandle, edit: &Edit, item: Item) -> Result<Item, String> {
    if !edit.moved {
        return Ok(item);
    }

    folder_exists(edit.parent)?;
    let name = edit.name.as_deref().map(named).transpose()?;
    let change = Change::Restore {
        id: edit.id,
        parent: edit.parent,
        name,
    };

    asked(app, change, None).await
}

pub async fn update(app: &AppHandle, edit: Edit) -> Result<Item, String> {
    let item = known(edit.id).inspect_err(|_| discard_content(&edit))?;

    if edit.trashed {
        return trash(app, &edit, item).await;
    }

    if item.trashed && edit.file.is_none() {
        return restore(app, &edit, item).await;
    }

    let name = edit.name.as_deref().map(named).transpose();
    let name = name.inspect_err(|_| discard_content(&edit))?;
    let name = name.filter(|name| *name != item.name);
    let moved = edit.moved && (item.trashed || edit.parent != item.parent);

    if moved {
        folder_exists(edit.parent).inspect_err(|_| discard_content(&edit))?;
    }

    let picked = content_of(&edit, &item, name.as_deref().unwrap_or(&item.name))?;

    if edit.used || picked.is_some() {
        note_use(app, edit.id);
    }

    if name.is_none() && !moved && picked.is_none() {
        return Ok(item);
    }

    let change = Change::Update {
        id: edit.id,
        name,
        moved,
        parent: edit.parent,
        picked: picked.clone(),
        base: edit.base,
    };

    asked(app, change, picked.as_ref()).await
}

pub async fn delete(app: &AppHandle, id: Uuid) -> Result<(), String> {
    let item = match known(id) {
        Err(problem) if problem == NOT_FOUND => return Ok(()),
        found => found?,
    };

    let change = match item.trashed {
        true => Change::Erase { id },
        false => Change::Trash { id },
    };

    requests::ask(app, change).await?;
    refresh(app);

    Ok(())
}

pub async fn fetch(app: &AppHandle, id: Uuid) -> Result<(Uuid, Item), String> {
    let item = known(id)?;
    let revision = item.revision.filter(|_| !item.folder).ok_or(NOT_FOUND)?;
    let space = with_running(|running| running.space).ok_or(UNAVAILABLE)?;
    let vault = app.state::<Vault>();

    crate::drive::checked_file(app, &vault, space, id).map_err(|_| NOT_FOUND)?;
    let (token, path, file) = exchange::outgoing(&root()?).map_err(|_| UNAVAILABLE)?;
    let written = file_reading::write_file(app, &vault, space, id, revision, file).await;

    if written.is_err() {
        let _ = std::fs::remove_file(path);

        return Err(UNAVAILABLE.into());
    }

    note_use(app, id);

    Ok((token, item))
}
