use crate::{
    attachments::{file_reading, ipc_file_data::FileInput},
    notebook::vault::Vault,
};

use kladde_files::names::{clean_name, numbered};
use std::{
    fs::{File, OpenOptions},
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
};

use tauri::{AppHandle, Manager, State};
use uuid::Uuid;

const DOWNLOAD_LIMIT: usize = 1024 * 1024 * 1024;
const ATTEMPTS: u32 = 1000;
const SAVE_FAILED: &str = "File could not be saved";

fn create_new(folder: &Path, name: &str) -> Result<(PathBuf, File), String> {
    for number in 0..ATTEMPTS {
        let path = folder.join(numbered(name, number));

        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => return quarantined(path, file),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => continue,
            Err(_) => return Err(SAVE_FAILED.into()),
        }
    }

    Err(SAVE_FAILED.into())
}

fn quarantined(path: PathBuf, file: File) -> Result<(PathBuf, File), String> {
    if quarantine(&path) {
        return Ok((path, file));
    }

    drop(file);
    let _ = std::fs::remove_file(&path);

    Err(SAVE_FAILED.into())
}

#[cfg(target_os = "macos")]
fn quarantine(path: &Path) -> bool {
    unsafe extern "C" {
        fn kladde_quarantine(path: *const std::ffi::c_char) -> bool;
    }

    let Some(text) = path.to_str() else {
        return false;
    };

    let Ok(text) = std::ffi::CString::new(text) else {
        return false;
    };

    unsafe { kladde_quarantine(text.as_ptr()) }
}

#[cfg(not(target_os = "macos"))]
fn quarantine(_: &Path) -> bool {
    true
}

fn write_new(folder: &Path, name: &str, data: &[u8]) -> Result<PathBuf, String> {
    let (path, mut file) = create_new(folder, name)?;

    if file.write_all(data).is_err() {
        drop(file);
        let _ = std::fs::remove_file(&path);

        return Err(SAVE_FAILED.into());
    }

    Ok(path)
}

const UNAVAILABLE: &str = "Downloads folder unavailable";

#[cfg(target_os = "ios")]
const SHARED_FOLDER: &str = "Kladde-Export";

#[cfg(target_os = "ios")]
fn folder(app: &AppHandle) -> Result<PathBuf, String> {
    let shared = app
        .path()
        .temp_dir()
        .map_err(|_| UNAVAILABLE)?
        .join(SHARED_FOLDER)
        .join(Uuid::new_v4().to_string());
    std::fs::create_dir_all(&shared).map_err(|_| UNAVAILABLE)?;

    Ok(shared)
}

#[cfg(not(target_os = "ios"))]
fn folder(app: &AppHandle) -> Result<PathBuf, String> {
    app.path().download_dir().map_err(|_| UNAVAILABLE.into())
}

#[cfg(target_os = "ios")]
pub fn discard_shared(app: &AppHandle) {
    if let Ok(temp) = app.path().temp_dir() {
        let _ = std::fs::remove_dir_all(temp.join(SHARED_FOLDER));
    }
}

pub fn create(app: &AppHandle, name: &str) -> Result<(PathBuf, File), String> {
    create_new(&folder(app)?, &clean_name(name))
}

pub fn create_in(folder: &Path, name: &str) -> Result<(PathBuf, File), String> {
    create_new(folder, &clean_name(name))
}

pub fn create_folder(app: &AppHandle, name: &str) -> Result<PathBuf, String> {
    let parent = folder(app)?;

    for number in 0..ATTEMPTS {
        let path = parent.join(numbered(name, number));

        match std::fs::create_dir(&path) {
            Ok(()) if quarantine(&path) => return Ok(path),
            Ok(()) => {
                let _ = std::fs::remove_dir(&path);

                return Err(SAVE_FAILED.into());
            }
            Err(error) if error.kind() == ErrorKind::AlreadyExists => continue,
            Err(_) => return Err(SAVE_FAILED.into()),
        }
    }

    Err(SAVE_FAILED.into())
}

pub fn shown_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

pub fn reveal(path: &Path) {
    #[cfg(target_os = "macos")]
    reveal_in_finder(path);

    #[cfg(target_os = "ios")]
    share(path);

    #[cfg(not(any(target_os = "macos", target_os = "ios")))]
    let _ = path;
}

#[cfg(target_os = "macos")]
fn reveal_in_finder(path: &Path) {
    unsafe extern "C" {
        fn kladde_reveal_in_finder(path: *const std::ffi::c_char);
    }

    if let Some(text) = path.to_str()
        && let Ok(path) = std::ffi::CString::new(text)
    {
        unsafe { kladde_reveal_in_finder(path.as_ptr()) }
    }
}

#[cfg(target_os = "ios")]
fn share(path: &Path) {
    unsafe extern "C" {
        fn kladde_share_file(path: *const std::ffi::c_char);
    }

    if let Some(text) = path.to_str()
        && let Ok(path) = std::ffi::CString::new(text)
    {
        unsafe { kladde_share_file(path.as_ptr()) }
    }
}

#[tauri::command]
pub fn save_download(app: AppHandle, name: String, data: FileInput) -> Result<String, String> {
    let data = data.bytes(DOWNLOAD_LIMIT)?;
    let path = write_new(&folder(&app)?, &clean_name(&name), &data)?;

    reveal(&path);

    Ok(shown_name(&path))
}

#[tauri::command]
pub async fn export_file(
    app: AppHandle,
    vault: State<'_, Vault>,
    space: Uuid,
    doc: Uuid,
    id: Uuid,
    name: String,
) -> Result<String, String> {
    let (path, file) = create(&app, &name)?;

    if let Err(problem) = file_reading::write_file(&app, &vault, space, doc, id, file).await {
        let _ = std::fs::remove_file(&path);

        return Err(problem);
    }

    reveal(&path);

    Ok(shown_name(&path))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_cleaned_and_numbered() {
        assert_eq!(clean_name("../a/b:c.pdf"), "_a_b_c.pdf");
        assert_eq!(clean_name("  "), "Kladde");
        assert_eq!(numbered("a.pdf", 2), "a (2).pdf");
        assert_eq!(numbered("a", 1), "a (1)");
    }

    #[test]
    fn existing_files_are_not_overwritten() {
        let folder = std::env::temp_dir().join(format!("kladde-dl-{}", std::process::id()));

        std::fs::create_dir_all(&folder).unwrap();
        let first = write_new(&folder, "x.txt", b"1").unwrap();
        let second = write_new(&folder, "x.txt", b"2").unwrap();

        assert_ne!(first, second);
        assert_eq!(std::fs::read(&first).unwrap(), b"1");
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
