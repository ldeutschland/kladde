use super::{
    import::{clean_name, is_junk, valid_media},
    is_drive_file,
};

use crate::{
    attachments::encrypted_files::{Saved, store_parts},
    notebook::vault::Vault,
};

use kladde_crypto::{
    Key,
    share_chunks::{MAX_SHARE_BYTES, MAX_SHARE_HEADER, SHARE_CHUNK, ShareReader},
};

use serde::{Deserialize, Serialize};
use std::{
    fs::File,
    os::unix::fs::MetadataExt,
    path::Path,
    time::{Duration, SystemTime},
};

use tauri::{AppHandle, Manager};
use uuid::Uuid;

pub use routing::{Content, Routing};

pub mod contents;
mod routing;

const MAX_SHARED_ITEMS: usize = 64;
const PARTIAL: &str = ".partial";
const PARTIAL_LIFETIME: Duration = Duration::from_secs(60 * 60);
const RECORD_OVERHEAD: u64 = 4 + 1 + 12 + 16;
const NOT_A_FILE: &str = "Not a Drive file";
const UNREADABLE: &str = "Shared file unreadable";
const UNAVAILABLE: &str = "Shared inbox unavailable";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Header {
    name: String,
    #[serde(rename = "type")]
    media: String,
    size: u64,
    modified: i64,
    #[serde(default)]
    share: Option<Routing>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SharedDriveItem {
    pub id: Uuid,
    pub name: String,
    #[serde(rename = "type")]
    pub media: String,
    pub size: u64,
    pub modified: i64,
    pub share: Option<Routing>,
}

impl SharedDriveItem {
    pub fn holds(&self, content: Content) -> bool {
        self.share
            .as_ref()
            .map_or(Content::File, |share| share.content)
            == content
    }
}

pub(super) fn largest_file() -> u64 {
    let records = MAX_SHARE_BYTES.div_ceil(SHARE_CHUNK as u64) + 1;

    5 + MAX_SHARE_HEADER as u64 + MAX_SHARE_BYTES + records * RECORD_OVERHEAD
}

pub(super) fn item_of(id: Uuid, header: &[u8]) -> Option<SharedDriveItem> {
    let header: Header = serde_json::from_slice(header).ok()?;
    let name = clean_name(&header.name).filter(|name| !is_junk(name))?;
    let media = if valid_media(&header.media) {
        header.media
    } else {
        String::new()
    };

    let fits = header
        .share
        .as_ref()
        .is_none_or(|share| share.fits(header.size));

    (fits && (1..=MAX_SHARE_BYTES).contains(&header.size)).then_some(SharedDriveItem {
        id,
        name,
        media,
        size: header.size,
        modified: header.modified.max(0),
        share: header.share,
    })
}

fn shared_id(name: &str) -> Option<Uuid> {
    Uuid::parse_str(name)
        .ok()
        .filter(|id| id.hyphenated().to_string() == name)
}

pub(super) fn opened(folder: &Path, id: Uuid) -> Result<File, String> {
    let path = folder.join(id.hyphenated().to_string());
    let before = std::fs::symlink_metadata(&path).map_err(|_| UNREADABLE)?;

    if !before.is_file() || before.len() > largest_file() {
        return Err(UNREADABLE.into());
    }

    let file = File::open(&path).map_err(|_| UNREADABLE)?;
    let after = file.metadata().map_err(|_| UNREADABLE)?;
    let same = after.is_file() && after.dev() == before.dev() && after.ino() == before.ino();

    if !same || after.len() > largest_file() {
        return Err(UNREADABLE.into());
    }

    Ok(file)
}

pub(super) fn reader(
    folder: &Path,
    key: &Key,
    id: Uuid,
) -> Result<(SharedDriveItem, ShareReader<File>), String> {
    let file = opened(folder, id)?;
    let (header, mut reader) = ShareReader::open(file, key, id).map_err(|_| UNREADABLE)?;
    let item = item_of(id, &header).ok_or(UNREADABLE)?;

    reader.expect_size(item.size);

    Ok((item, reader))
}

pub(super) fn listed(folder: &Path, key: &Key) -> Vec<SharedDriveItem> {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return Vec::new();
    };

    let mut ids: Vec<Uuid> = entries
        .filter_map(|entry| entry.ok())
        .filter_map(|entry| shared_id(&entry.file_name().to_string_lossy()))
        .collect();

    ids.sort();

    ids.into_iter()
        .filter_map(|id| reader(folder, key, id).ok().map(|(item, _)| item))
        .take(MAX_SHARED_ITEMS)
        .collect()
}

fn stale_partial(name: &str, modified: SystemTime, now: SystemTime) -> bool {
    let Some(id) = name.strip_suffix(PARTIAL) else {
        return false;
    };

    shared_id(id).is_some()
        && now
            .duration_since(modified)
            .is_ok_and(|age| age >= PARTIAL_LIFETIME)
}

pub(super) fn sweep_partials(folder: &Path, now: SystemTime) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };

    for entry in entries.filter_map(|entry| entry.ok()) {
        let Ok(meta) = std::fs::symlink_metadata(entry.path()) else {
            continue;
        };

        let modified = meta.modified().unwrap_or(now);

        if meta.is_file() && stale_partial(&entry.file_name().to_string_lossy(), modified, now) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

fn import_from(
    app: &AppHandle,
    folder: &Path,
    key: &Key,
    id: Uuid,
    space: Uuid,
    doc: Uuid,
) -> Result<Saved, String> {
    let vault = app.state::<Vault>();

    if !vault.access(app, |store| is_drive_file(store, space, doc))? {
        return Err(NOT_A_FILE.into());
    }

    let (item, mut reader) = reader(folder, key, id)?;

    if !item.holds(Content::File) {
        return Err(UNREADABLE.into());
    }

    store_parts(app, &vault, space, doc, &mut reader)
}

#[cfg(target_os = "ios")]
mod inbox {
    use crate::capture::share_extension_inbox::{Folder, drive_folder, drive_key, remove};

    pub fn folder_and_key() -> Result<(std::path::PathBuf, kladde_crypto::Key), String> {
        Ok((drive_folder()?, drive_key()?))
    }

    pub fn finish(id: uuid::Uuid) -> Result<(), String> {
        remove(Folder::Drive, id)
    }
}

#[cfg(not(target_os = "ios"))]
mod inbox {
    pub fn folder_and_key() -> Result<(std::path::PathBuf, kladde_crypto::Key), String> {
        Err(super::UNAVAILABLE.into())
    }

    pub fn finish(_: uuid::Uuid) -> Result<(), String> {
        Err(super::UNAVAILABLE.into())
    }
}

#[tauri::command]
pub async fn shared_drive_items() -> Result<Vec<SharedDriveItem>, String> {
    let Ok((folder, key)) = inbox::folder_and_key() else {
        return Ok(Vec::new());
    };

    tauri::async_runtime::spawn_blocking(move || {
        sweep_partials(&folder, SystemTime::now());

        listed(&folder, &key)
    })
    .await
    .map_err(|_| UNAVAILABLE.into())
}

#[tauri::command]
pub async fn drive_import_shared(
    app: AppHandle,
    id: Uuid,
    space: Uuid,
    doc: Uuid,
) -> Result<Saved, String> {
    let (folder, key) = inbox::folder_and_key()?;

    tauri::async_runtime::spawn_blocking(move || import_from(&app, &folder, &key, id, space, doc))
        .await
        .map_err(|_| UNAVAILABLE)?
}

#[tauri::command]
pub fn finish_shared_drive_item(id: Uuid) -> Result<(), String> {
    inbox::finish(id)
}

#[cfg(test)]
mod routing_tests;

#[cfg(test)]
mod tests;
