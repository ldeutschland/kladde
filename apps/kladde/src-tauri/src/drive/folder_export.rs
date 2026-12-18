use super::is_drive_file;
use crate::{
    attachments::{downloads_folder, file_reading},
    notebook::vault::Vault,
};

use kladde_files::names::clean_name;
use serde::Deserialize;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, State};
use uuid::Uuid;

const MAX_ENTRIES: usize = 10_000;
const MAX_DEPTH: usize = 32;
const MAX_NAME_BYTES: usize = 1024;
const TOO_MANY: &str = "Too many files";
const NOT_A_FILE: &str = "Not a Drive file";
const SAVE_FAILED: &str = "File could not be saved";
const BUNDLES: &[&str] = &[
    "action",
    "app",
    "appex",
    "bundle",
    "framework",
    "kext",
    "mdimporter",
    "pkg",
    "plugin",
    "prefpane",
    "qlgenerator",
    "saver",
    "workflow",
    "xpc",
];

#[derive(Deserialize)]
pub struct ExportFile {
    name: String,
    doc: Uuid,
    revision: Uuid,
}

#[derive(Deserialize)]
pub struct ExportEntry {
    folders: Vec<String>,
    file: Option<ExportFile>,
}

pub(super) fn folder_name(name: &str) -> String {
    let cleaned = clean_name(name);
    let bundle = Path::new(&cleaned)
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| BUNDLES.contains(&extension.to_ascii_lowercase().as_str()));

    if bundle { cleaned + "_" } else { cleaned }
}

fn name_fits(name: &str) -> bool {
    name.len() <= MAX_NAME_BYTES
}

pub(super) fn checked(entries: &[ExportEntry]) -> Result<(), String> {
    let fits = entries.len() <= MAX_ENTRIES
        && entries.iter().all(|entry| {
            entry.folders.len() <= MAX_DEPTH
                && entry.folders.iter().all(|name| name_fits(name))
                && entry.file.as_ref().is_none_or(|file| name_fits(&file.name))
        });

    if fits { Ok(()) } else { Err(TOO_MANY.into()) }
}

pub(super) fn folder_path(root: &Path, folders: &[String]) -> PathBuf {
    folders.iter().fold(root.to_path_buf(), |path, name| {
        path.join(folder_name(name))
    })
}

fn all_drive_files(
    app: &AppHandle,
    vault: &Vault,
    space: Uuid,
    entries: &[ExportEntry],
) -> Result<(), String> {
    let docs: Vec<Uuid> = entries
        .iter()
        .filter_map(|entry| entry.file.as_ref().map(|file| file.doc))
        .collect();
    let all = vault.access(app, |store| {
        for doc in &docs {
            if !is_drive_file(store, space, *doc)? {
                return Ok(false);
            }
        }

        Ok(true)
    })?;

    if all { Ok(()) } else { Err(NOT_A_FILE.into()) }
}

async fn write_entries(
    app: &AppHandle,
    vault: &Vault,
    space: Uuid,
    root: &Path,
    entries: &[ExportEntry],
) -> Result<(), String> {
    for entry in entries {
        std::fs::create_dir_all(folder_path(root, &entry.folders)).map_err(|_| SAVE_FAILED)?;
    }

    for entry in entries {
        let Some(file) = &entry.file else {
            continue;
        };

        let folder = folder_path(root, &entry.folders);
        let (_, out) = downloads_folder::create_in(&folder, &file.name)?;

        file_reading::write_file(app, vault, space, file.doc, file.revision, out).await?;
    }

    Ok(())
}

#[tauri::command]
pub async fn drive_export_folder(
    app: AppHandle,
    vault: State<'_, Vault>,
    space: Uuid,
    name: String,
    entries: Vec<ExportEntry>,
) -> Result<String, String> {
    checked(&entries)?;

    if !name_fits(&name) {
        return Err(TOO_MANY.into());
    }

    all_drive_files(&app, &vault, space, &entries)?;
    let root = downloads_folder::create_folder(&app, &folder_name(&name))?;

    if let Err(problem) = write_entries(&app, &vault, space, &root, &entries).await {
        let _ = std::fs::remove_dir_all(&root);

        return Err(problem);
    }

    downloads_folder::reveal(&root);

    Ok(downloads_folder::shown_name(&root))
}
