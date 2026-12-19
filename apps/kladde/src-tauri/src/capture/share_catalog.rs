use kladde_store::{FOLDER, Place, Store};
use serde::Serialize;
use std::collections::HashMap;
use uuid::Uuid;

const VERSION: u8 = 1;
const MAX_PLACES: u32 = 10_000;
const MAX_TITLE_CHARS: usize = 200;
const OPENED_SPACE: &str = "opened";
const NOTEBOOK_KINDS: [&str; 3] = ["page", "database", "row"];

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Catalog {
    version: u8,
    opened: Option<usize>,
    drive_off: bool,
    spaces: Vec<Space>,
    places: Vec<Entry>,
}

pub struct ShownDrive {
    pub id: Option<Uuid>,
    pub off: bool,
}

#[derive(Serialize)]
struct Space {
    id: Uuid,
    title: String,
    drive: bool,
}

#[derive(Serialize)]
struct Entry {
    id: Uuid,
    space: usize,
    kind: String,
    title: String,
    parent: Option<Uuid>,
    edited: i64,
}

fn shown_title(title: &str) -> String {
    title
        .chars()
        .filter(|c| !c.is_control())
        .take(MAX_TITLE_CHARS)
        .collect()
}

fn spaces_of(store: &Store, drive: Option<Uuid>) -> Result<Vec<Space>, kladde_store::Error> {
    let books = store.spaces()?.into_iter().map(|(id, title)| Space {
        id,
        title: shown_title(&title),
        drive: false,
    });
    let drive = drive.map(|id| Space {
        id,
        title: String::new(),
        drive: true,
    });

    Ok(books.chain(drive).collect())
}

fn fits(place: &Place, space: &Space) -> bool {
    if space.drive {
        return place.kind == FOLDER;
    }

    NOTEBOOK_KINDS.contains(&place.kind.as_str())
}

fn entry_of(place: Place, index: &HashMap<Uuid, usize>, spaces: &[Space]) -> Option<Entry> {
    let space = *index.get(&place.space)?;

    fits(&place, &spaces[space]).then(|| Entry {
        id: place.id,
        space,
        title: shown_title(&place.title),
        kind: place.kind,
        parent: place.parent,
        edited: place.edited,
    })
}

fn opened_space(store: &Store, index: &HashMap<Uuid, usize>) -> Option<usize> {
    let bytes = store.state(OPENED_SPACE).ok()??;

    index.get(&Uuid::from_slice(&bytes).ok()?).copied()
}

pub fn catalog_of(store: &Store, drive: &ShownDrive) -> Result<Vec<u8>, kladde_store::Error> {
    let spaces = spaces_of(store, drive.id.filter(|_| !drive.off))?;
    let index: HashMap<Uuid, usize> = spaces
        .iter()
        .enumerate()
        .map(|(at, space)| (space.id, at))
        .collect();
    let places = store
        .places(MAX_PLACES)?
        .into_iter()
        .filter_map(|place| entry_of(place, &index, &spaces))
        .collect();
    let catalog = Catalog {
        version: VERSION,
        opened: opened_space(store, &index),
        drive_off: drive.off,
        spaces,
        places,
    };

    serde_json::to_vec(&catalog).map_err(|_| kladde_store::Error::Invalid)
}

#[cfg(target_os = "ios")]
mod publishing {
    use super::{ShownDrive, catalog_of};
    use crate::{
        attachments::encrypted_files::content_hash, capture::share_extension_inbox,
        notebook::vault::Vault,
    };

    use std::sync::Mutex;
    use tauri::{AppHandle, Manager};

    static PUBLISHED: Mutex<Option<[u8; 32]>> = Mutex::new(None);

    fn changed(catalog: &[u8]) -> bool {
        let digest = content_hash(catalog);

        PUBLISHED
            .lock()
            .map(|published| *published != Some(digest))
            .unwrap_or(true)
    }

    fn remember(catalog: &[u8]) {
        if let Ok(mut published) = PUBLISHED.lock() {
            *published = Some(content_hash(catalog));
        }
    }

    pub fn publish(app: &AppHandle) {
        let vault = app.state::<Vault>();
        let Ok(status) = crate::drive::status(app, &vault) else {
            return;
        };

        let drive = ShownDrive {
            id: status.local,
            off: status.off,
        };

        let Ok(catalog) = vault.read(app, |store| catalog_of(store, &drive)) else {
            return;
        };

        if changed(&catalog) && share_extension_inbox::write_catalog(&catalog).is_ok() {
            remember(&catalog);
        }
    }
}

#[cfg(target_os = "ios")]
pub use publishing::publish;

#[cfg(test)]
mod tests;
