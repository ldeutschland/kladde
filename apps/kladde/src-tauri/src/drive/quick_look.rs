use super::checked_file;
use crate::{
    attachments::{
        file_reading::{self, FileReadError, is_offline, parts_of},
        text_and_previews::THUMBNAIL_EDGE,
    },
    notebook::vault::Vault,
    platform::storage::exclude_from_backup,
};

use kladde_files::names::clean_name;
use std::{
    fs::OpenOptions,
    path::{Path, PathBuf},
};

use tauri::{AppHandle, Manager, State};
use uuid::Uuid;

#[cfg(unix)]
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};

const FOLDER: &str = "drive-previews.noindex";
const MAX_PREVIEW_PARTS: usize = 64;
const MAX_THUMBNAIL_PARTS: usize = 8;
const MAX_NAME_BYTES: usize = 1024;
const PRIVATE_FOLDER: u32 = 0o700;
const PRIVATE_FILE: u32 = 0o600;
const UNAVAILABLE: &str = "Preview unavailable";
const TOO_LARGE: &str = "File too large for a preview";
const QUICK_LOOK: &[&str] = &[
    "doc", "docx", "heic", "heif", "key", "mov", "numbers", "odp", "ods", "odt", "pages", "ppt",
    "pptx", "psd", "rtf", "tif", "tiff", "xls", "xlsx", "zip",
];

fn copy_name(name: &str) -> Option<String> {
    let (stem, extension) = name.rsplit_once('.')?;
    let extension = extension.to_ascii_lowercase();
    let shown = QUICK_LOOK.contains(&extension.as_str());

    if name.len() > MAX_NAME_BYTES || stem.is_empty() || !shown {
        return None;
    }

    Some(format!("{}.{extension}", clean_name(stem)))
}

pub(super) fn quick_lookable(name: &str) -> bool {
    copy_name(name).is_some()
}

fn previews_folder(app: &AppHandle) -> Result<PathBuf, String> {
    let cache = app.path().app_cache_dir().map_err(|_| UNAVAILABLE)?;

    Ok(cache.join(FOLDER))
}

pub fn sweep(app: &AppHandle) {
    if let Ok(folder) = previews_folder(app) {
        let _ = std::fs::remove_dir_all(folder);
    }
}

fn private_folder(path: &Path) -> Result<(), String> {
    let mut builder = std::fs::DirBuilder::new();

    #[cfg(unix)]
    builder.mode(PRIVATE_FOLDER);

    builder
        .recursive(true)
        .create(path)
        .map_err(|_| UNAVAILABLE.into())
}

fn private_file(path: &Path) -> Result<std::fs::File, String> {
    let mut options = OpenOptions::new();

    #[cfg(unix)]
    options.mode(PRIVATE_FILE);

    options
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|_| UNAVAILABLE.into())
}

fn fits(
    app: &AppHandle,
    vault: &Vault,
    space: Uuid,
    doc: Uuid,
    file: Uuid,
    max: usize,
) -> Result<bool, String> {
    let parts = parts_of(app, vault, space, doc, file).map_err(FileReadError::reason)?;

    Ok(parts.len() <= max)
}

struct PlainCopy {
    folder: PathBuf,
    path: PathBuf,
}

async fn plain_copy(
    app: &AppHandle,
    vault: &Vault,
    space: Uuid,
    doc: Uuid,
    file: Uuid,
    copy_name: &str,
) -> Result<PlainCopy, String> {
    let root = previews_folder(app)?;

    private_folder(&root)?;
    exclude_from_backup(&root);
    let folder = root.join(Uuid::new_v4().to_string());

    private_folder(&folder)?;
    let path = folder.join(copy_name);
    let written = match private_file(&path) {
        Ok(out) => file_reading::write_file(app, vault, space, doc, file, out).await,
        Err(problem) => Err(problem),
    };

    if let Err(problem) = written {
        let _ = std::fs::remove_dir_all(&folder);

        return Err(problem);
    }

    Ok(PlainCopy { folder, path })
}

fn allowed(
    app: &AppHandle,
    vault: &Vault,
    space: Uuid,
    doc: Uuid,
    name: &str,
) -> Result<String, String> {
    checked_file(app, vault, space, doc)?;

    copy_name(name).ok_or_else(|| UNAVAILABLE.into())
}

#[tauri::command]
pub async fn drive_quick_look(
    app: AppHandle,
    vault: State<'_, Vault>,
    space: Uuid,
    doc: Uuid,
    file: Uuid,
    name: String,
) -> Result<(), String> {
    let copy_name = allowed(&app, &vault, space, doc, &name)?;

    if !fits(&app, &vault, space, doc, file, MAX_PREVIEW_PARTS)? {
        return Err(TOO_LARGE.into());
    }

    let copy = plain_copy(&app, &vault, space, doc, file, &copy_name).await?;

    if native::show(&copy.path, &copy.folder, &clean_name(&name)) {
        return Ok(());
    }

    let _ = std::fs::remove_dir_all(&copy.folder);

    Err(UNAVAILABLE.into())
}

#[tauri::command]
pub async fn drive_quick_look_thumbnail(
    app: AppHandle,
    vault: State<'_, Vault>,
    space: Uuid,
    doc: Uuid,
    file: Uuid,
    name: String,
) -> Result<Option<(usize, String)>, String> {
    let copy_name = allowed(&app, &vault, space, doc, &name)?;

    if !native::AVAILABLE || !fits(&app, &vault, space, doc, file, MAX_THUMBNAIL_PARTS)? {
        return Ok(None);
    }

    if !is_offline(&app, &vault, space, doc, file).map_err(FileReadError::reason)? {
        return Ok(None);
    }

    let copy = plain_copy(&app, &vault, space, doc, file, &copy_name).await?;
    let thumbnail = tauri::async_runtime::spawn_blocking(move || {
        let made = native::thumbnail(&copy.path, THUMBNAIL_EDGE);
        let _ = std::fs::remove_dir_all(&copy.folder);

        made
    })
    .await
    .map_err(|_| UNAVAILABLE)?;

    Ok(thumbnail.map(|jpeg| (1, jpeg)))
}

fn written_copy(app: &AppHandle, copy_name: &str, bytes: &[u8]) -> Result<PlainCopy, String> {
    use std::io::Write;

    let root = previews_folder(app)?;

    private_folder(&root)?;
    exclude_from_backup(&root);
    let folder = root.join(Uuid::new_v4().to_string());

    private_folder(&folder)?;
    let path = folder.join(copy_name);
    let written = private_file(&path).and_then(|mut out| {
        out.write_all(bytes)
            .and_then(|()| out.flush())
            .map_err(|_| UNAVAILABLE.to_string())
    });

    if let Err(problem) = written {
        let _ = std::fs::remove_dir_all(&folder);

        return Err(problem);
    }

    Ok(PlainCopy { folder, path })
}

pub(super) fn thumbnail_of_bytes(
    app: &AppHandle,
    name: &str,
    bytes: &[u8],
    edge: usize,
) -> Option<Vec<u8>> {
    use base64::{Engine, engine::general_purpose::STANDARD};

    if !native::AVAILABLE || !quick_lookable(name) {
        return None;
    }

    let copy = written_copy(app, &copy_name(name)?, bytes).ok()?;
    let made = native::thumbnail(&copy.path, edge);
    let _ = std::fs::remove_dir_all(&copy.folder);

    STANDARD.decode(made?).ok()
}

#[cfg(target_os = "macos")]
mod native {
    use std::{
        ffi::{CString, c_char, c_void},
        path::Path,
    };

    pub const AVAILABLE: bool = true;

    type Copy = unsafe extern "C" fn(*mut c_void, *const u8, usize);

    unsafe extern "C" {
        fn kladde_quicklook_thumbnail(
            path: *const c_char,
            edge: usize,
            result: *mut c_void,
            copy: Copy,
        ) -> bool;

        fn kladde_quicklook_show(
            path: *const c_char,
            folder: *const c_char,
            title: *const c_char,
        ) -> bool;
    }

    unsafe extern "C" fn copy(result: *mut c_void, data: *const u8, len: usize) {
        use base64::{Engine, engine::general_purpose::STANDARD};

        if !data.is_null() && len > 0 {
            let jpeg = unsafe { std::slice::from_raw_parts(data, len) };

            STANDARD.encode_string(jpeg, unsafe { &mut *result.cast::<String>() });
        }
    }

    fn c_text(text: &str) -> Option<CString> {
        CString::new(text).ok()
    }

    fn c_path(path: &Path) -> Option<CString> {
        c_text(path.to_str()?)
    }

    pub fn thumbnail(path: &Path, edge: usize) -> Option<String> {
        let path = c_path(path)?;
        let mut jpeg = String::new();
        let made = unsafe {
            kladde_quicklook_thumbnail(path.as_ptr(), edge, (&raw mut jpeg).cast(), copy)
        };

        (made && !jpeg.is_empty()).then_some(jpeg)
    }

    pub fn show(path: &Path, folder: &Path, title: &str) -> bool {
        let (Some(path), Some(folder), Some(title)) = (c_path(path), c_path(folder), c_text(title))
        else {
            return false;
        };

        unsafe { kladde_quicklook_show(path.as_ptr(), folder.as_ptr(), title.as_ptr()) }
    }
}

#[cfg(target_os = "ios")]
mod native {
    use std::{
        ffi::{CString, c_char},
        path::Path,
    };

    pub const AVAILABLE: bool = false;

    unsafe extern "C" {
        fn kladde_quicklook_show(
            path: *const c_char,
            folder: *const c_char,
            title: *const c_char,
        ) -> bool;
    }

    fn c_text(text: &str) -> Option<CString> {
        CString::new(text).ok()
    }

    pub fn thumbnail(_: &Path, _: usize) -> Option<String> {
        None
    }

    pub fn show(path: &Path, folder: &Path, title: &str) -> bool {
        let (Some(path), Some(folder), Some(title)) = (
            path.to_str().and_then(c_text),
            folder.to_str().and_then(c_text),
            c_text(title),
        ) else {
            return false;
        };

        unsafe { kladde_quicklook_show(path.as_ptr(), folder.as_ptr(), title.as_ptr()) }
    }
}

#[cfg(not(any(target_os = "macos", target_os = "ios")))]
mod native {
    use std::path::Path;

    pub const AVAILABLE: bool = false;

    pub fn thumbnail(_: &Path, _: usize) -> Option<String> {
        None
    }

    pub fn show(_: &Path, _: &Path, _: &str) -> bool {
        false
    }
}

#[cfg(test)]
mod tests;
