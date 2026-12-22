use super::{
    is_drive_file,
    reuse::{Reuser, after_reuse, base_parts},
};

use crate::{
    attachments::{
        encrypted_files::{Saved, content_hash, store_new, store_parts, store_parts_reusing},
        part_files,
    },
    notebook::vault::Vault,
};

use kladde_store::{MAX_REVISION_PARTS, PART_BYTES};
use serde::Serialize;
use std::{
    cell::Cell,
    collections::BTreeMap,
    fs::{File, Metadata},
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    sync::Mutex,
    time::{Duration, Instant, UNIX_EPOCH},
};

use tauri::{AppHandle, Manager};
use uuid::Uuid;

pub const MAX_IMPORT_FILES: usize = 10_000;
const MAX_NAME_CHARS: usize = 255;
const MAX_TYPE_BYTES: usize = 127;
const PICK_LIFETIME: Duration = Duration::from_secs(60 * 60);
const PRIVATE_FOLDER: &str = "kladde-import";
const JUNK: [&str; 3] = [".ds_store", "thumbs.db", "desktop.ini"];
const EXPIRED: &str = "Picked file expired";
const CHANGED: &str = "Picked file changed";
const TOO_LARGE: &str = "File too large";
const NOT_A_FILE: &str = "Not a Drive file";
const UNAVAILABLE: &str = "Import unavailable";

static PICKED: Mutex<BTreeMap<Uuid, Source>> = Mutex::new(BTreeMap::new());

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Source {
    pub path: PathBuf,
    pub private: bool,
    pub dev: u64,
    pub ino: u64,
    pub size: u64,
    pub picked: Instant,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Picked {
    pub token: Uuid,
    pub name: String,
    #[serde(rename = "type")]
    pub media: String,
    pub size: u64,
    pub modified: i64,
    pub folders: Vec<String>,
}

pub(super) struct Found {
    pub source: Source,
    pub name: String,
    pub folders: Vec<String>,
    pub modified: i64,
}

pub fn max_file_bytes() -> u64 {
    MAX_REVISION_PARTS as u64 * PART_BYTES
}

pub(super) fn is_junk(name: &str) -> bool {
    let lower = name.to_lowercase();

    lower.starts_with("._") || JUNK.contains(&lower.as_str())
}

pub(super) fn clean_name(name: &str) -> Option<String> {
    let kept: String = name
        .chars()
        .filter(|c| !c.is_control())
        .take(MAX_NAME_CHARS)
        .collect();

    (!kept.trim().is_empty()).then_some(kept)
}

pub(super) fn valid_media(media: &str) -> bool {
    let mut halves = media.split('/');
    let allowed = |part: &str| {
        !part.is_empty()
            && part
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || ".+-".contains(c))
    };

    media.len() <= MAX_TYPE_BYTES
        && halves.next().is_some_and(allowed)
        && halves.next().is_some_and(allowed)
        && halves.next().is_none()
}

pub(super) fn modified_ms(meta: &Metadata) -> i64 {
    meta.modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |since| since.as_millis() as i64)
}

#[derive(Serialize)]
pub struct Picks {
    files: Vec<Picked>,
    missed: usize,
}

pub(super) fn source_of(path: &Path, meta: &Metadata, private: bool) -> Source {
    Source {
        path: path.to_path_buf(),
        private,
        dev: meta.dev(),
        ino: meta.ino(),
        size: meta.len(),
        picked: Instant::now(),
    }
}

fn name_of(path: &Path) -> Option<String> {
    clean_name(&path.file_name()?.to_string_lossy())
}

pub(super) fn remember(
    found: Vec<Found>,
    media: impl Fn(&str) -> String,
) -> Result<Vec<Picked>, String> {
    let mut picked = PICKED.lock().map_err(|_| UNAVAILABLE)?;
    let now = Instant::now();

    picked.retain(|_, source| {
        let fresh = now.duration_since(source.picked) < PICK_LIFETIME;

        if !fresh {
            discard(source);
        }

        fresh
    });

    Ok(found
        .into_iter()
        .map(|item| {
            let token = Uuid::new_v4();
            let shown = Picked {
                token,
                media: media(&item.name),
                size: item.source.size,
                modified: item.modified,
                folders: item.folders,
                name: item.name,
            };

            picked.insert(token, item.source);

            shown
        })
        .collect())
}

pub(super) fn take(token: Uuid) -> Result<Source, String> {
    let source = PICKED
        .lock()
        .map_err(|_| UNAVAILABLE)?
        .remove(&token)
        .ok_or(EXPIRED)?;

    if source.picked.elapsed() >= PICK_LIFETIME {
        discard(&source);

        return Err(EXPIRED.into());
    }

    Ok(source)
}

fn renew_waiting() {
    let Ok(mut picked) = PICKED.lock() else {
        return;
    };

    for source in picked.values_mut() {
        source.picked = Instant::now();
    }
}

pub(super) fn opened(source: &Source) -> Result<File, String> {
    let before = std::fs::symlink_metadata(&source.path).map_err(|_| CHANGED)?;
    let same =
        |meta: &Metadata| meta.is_file() && meta.dev() == source.dev && meta.ino() == source.ino;

    if !same(&before) {
        return Err(CHANGED.into());
    }

    let file = File::open(&source.path).map_err(|_| CHANGED)?;
    let after = file.metadata().map_err(|_| CHANGED)?;

    if !same(&after) {
        return Err(CHANGED.into());
    }

    if after.len() > max_file_bytes() {
        return Err(TOO_LARGE.into());
    }

    Ok(file)
}

struct Capped {
    file: File,
    left: u64,
}

impl std::io::Read for Capped {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        let read = self.file.read(buffer)?;
        let left = self.left.checked_sub(read as u64);

        self.left = left.ok_or_else(|| std::io::Error::other(TOO_LARGE))?;

        Ok(read)
    }
}

pub(super) fn discard(source: &Source) {
    if !source.private {
        return;
    }

    let _ = std::fs::remove_file(&source.path);

    if let Some(folder) = source.path.parent() {
        let _ = std::fs::remove_dir(folder);
    }
}

pub fn private_root() -> PathBuf {
    std::env::temp_dir().join(PRIVATE_FOLDER)
}

pub fn sweep() {
    let _ = std::fs::remove_dir_all(private_root());
}

pub(super) fn extension_media(name: &str) -> String {
    let extension = Path::new(name)
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or_default();
    let media = crate::platform::storage::media_type(extension).unwrap_or_default();

    if valid_media(&media) {
        media
    } else {
        String::new()
    }
}

fn store_reusing(
    app: &AppHandle,
    vault: &Vault,
    file: &mut impl std::io::Read,
    (space, doc): (Uuid, Uuid),
    base: Uuid,
) -> Result<Saved, String> {
    let listed = base_parts(app, vault, space, doc, base)?;
    let reuser = Reuser {
        app,
        vault,
        space,
        doc,
        base: &listed,
        reused: Cell::new(Vec::new()),
    };

    let saved = reuser.with(|reuse| store_parts_reusing(app, vault, space, doc, file, reuse))?;
    let reused = reuser.reused.take();

    if !reused.is_empty() {
        after_reuse(app, vault, space, &reused);
    }

    Ok(saved)
}

fn import_from(
    app: &AppHandle,
    vault: &Vault,
    source: &Source,
    (space, doc): (Uuid, Uuid),
    base: Option<Uuid>,
) -> Result<Saved, String> {
    if !vault.access(app, |store| is_drive_file(store, space, doc))? {
        return Err(NOT_A_FILE.into());
    }

    if base.is_none() {
        part_files::ensure_room(app, source.size)?;
    }

    let mut file = Capped {
        file: opened(source)?,
        left: max_file_bytes(),
    };

    let saved = match base {
        Some(base) => store_reusing(app, vault, &mut file, (space, doc), base),
        None => store_parts(app, vault, space, doc, &mut file),
    }?;

    with_a_part(app, vault, (space, doc), saved)
}

fn with_a_part(
    app: &AppHandle,
    vault: &Vault,
    (space, doc): (Uuid, Uuid),
    mut saved: Saved,
) -> Result<Saved, String> {
    if !saved.parts.is_empty() {
        return Ok(saved);
    }

    saved.sha256.push(hex::encode(content_hash(&[])));
    saved.parts.push(store_new(app, vault, space, doc, &[])?);

    Ok(saved)
}

fn import(
    app: &AppHandle,
    token: Uuid,
    (space, doc): (Uuid, Uuid),
    base: Option<Uuid>,
) -> Result<Saved, String> {
    let vault = app.state::<Vault>();
    let source = take(token)?;
    let outcome = import_from(app, &vault, &source, (space, doc), base);

    discard(&source);
    renew_waiting();

    outcome
}

#[cfg(target_os = "macos")]
mod panel {
    use std::{
        ffi::{CStr, c_char},
        sync::Mutex,
    };

    use tokio::sync::oneshot;

    type Picked = extern "C" fn(*const c_char);

    unsafe extern "C" {
        fn kladde_pick_files(folders: bool, done: Picked);
    }

    static WAITING: Mutex<Option<oneshot::Sender<Vec<String>>>> = Mutex::new(None);

    extern "C" fn picked(json: *const c_char) {
        let paths = if json.is_null() {
            Vec::new()
        } else {
            let text = unsafe { CStr::from_ptr(json) }.to_string_lossy();

            serde_json::from_str::<Vec<String>>(&text).unwrap_or_default()
        };

        if let Some(waiting) = WAITING.lock().ok().and_then(|mut slot| slot.take()) {
            let _ = waiting.send(paths);
        }
    }

    pub async fn pick(app: &tauri::AppHandle, folders: bool) -> Result<Vec<String>, String> {
        let (send, receive) = oneshot::channel();

        WAITING
            .lock()
            .map_err(|_| super::UNAVAILABLE)?
            .replace(send);
        app.run_on_main_thread(move || unsafe { kladde_pick_files(folders, picked) })
            .map_err(|_| super::UNAVAILABLE)?;

        receive.await.map_err(|_| super::UNAVAILABLE.into())
    }
}

#[cfg(any(target_os = "ios", test))]
mod private;

#[cfg(any(target_os = "macos", test))]
mod walking;

#[cfg(any(target_os = "macos", test))]
use walking::gather;

#[cfg(target_os = "ios")]
mod phone;

#[cfg(target_os = "macos")]
async fn picked_files(app: &AppHandle, folders: bool) -> Result<Picks, String> {
    let paths: Vec<PathBuf> = panel::pick(app, folders)
        .await?
        .into_iter()
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .collect();
    let found = tauri::async_runtime::spawn_blocking(move || gather(&paths))
        .await
        .map_err(|_| UNAVAILABLE)??;

    Ok(Picks {
        files: remember(found, extension_media)?,
        missed: 0,
    })
}

#[cfg(target_os = "ios")]
async fn picked_files(_: &AppHandle, folders: bool) -> Result<Picks, String> {
    if folders {
        return Err(UNAVAILABLE.into());
    }

    phone::pick(phone::Sheet::Documents).await
}

#[cfg(not(any(target_os = "macos", target_os = "ios")))]
async fn picked_files(_: &AppHandle, _: bool) -> Result<Picks, String> {
    Err(UNAVAILABLE.into())
}

#[tauri::command]
pub async fn drive_pick_files(app: AppHandle, folders: bool) -> Result<Picks, String> {
    picked_files(&app, folders).await
}

#[cfg(target_os = "ios")]
#[tauri::command]
pub async fn drive_pick_photos() -> Result<Picks, String> {
    phone::pick(phone::Sheet::Photos).await
}

#[cfg(not(target_os = "ios"))]
#[tauri::command]
pub async fn drive_pick_photos() -> Result<Picks, String> {
    Err(UNAVAILABLE.into())
}

#[cfg(target_os = "ios")]
#[tauri::command]
pub async fn drive_scan_document() -> Result<Picks, String> {
    phone::pick(phone::Sheet::Scan).await
}

#[cfg(not(target_os = "ios"))]
#[tauri::command]
pub async fn drive_scan_document() -> Result<Picks, String> {
    Err(UNAVAILABLE.into())
}

#[cfg(target_os = "ios")]
#[tauri::command]
pub fn drive_can_scan() -> bool {
    phone::can_scan()
}

#[cfg(not(target_os = "ios"))]
#[tauri::command]
pub fn drive_can_scan() -> bool {
    false
}

#[tauri::command]
pub async fn drive_import(
    app: AppHandle,
    token: Uuid,
    space: Uuid,
    doc: Uuid,
    base: Option<Uuid>,
) -> Result<Saved, String> {
    tauri::async_runtime::spawn_blocking(move || import(&app, token, (space, doc), base))
        .await
        .map_err(|_| UNAVAILABLE)?
}

#[tauri::command]
pub fn drive_discard_picked(tokens: Vec<Uuid>) -> Result<(), String> {
    for token in tokens {
        if let Ok(source) = take(token) {
            discard(&source);
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests;
