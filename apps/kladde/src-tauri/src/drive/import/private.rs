use super::{
    Found, MAX_IMPORT_FILES, UNAVAILABLE, discard, is_junk, max_file_bytes, modified_ms, name_of,
    source_of,
};

use crate::platform::storage::exclude_from_backup;

use std::{
    fs::{self, DirBuilder, Permissions},
    io::ErrorKind,
    os::unix::fs::{DirBuilderExt, PermissionsExt},
    path::{Path, PathBuf},
};

const PRIVATE_MODE: u32 = 0o700;

pub fn prepared_root(root: &Path) -> Result<PathBuf, String> {
    match DirBuilder::new().mode(PRIVATE_MODE).create(root) {
        Ok(()) => {}
        Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
        Err(_) => return Err(UNAVAILABLE.into()),
    }

    let meta = fs::symlink_metadata(root).map_err(|_| UNAVAILABLE)?;

    if !meta.is_dir() {
        return Err(UNAVAILABLE.into());
    }

    fs::set_permissions(root, Permissions::from_mode(PRIVATE_MODE)).map_err(|_| UNAVAILABLE)?;
    exclude_from_backup(root);

    root.canonicalize().map_err(|_| UNAVAILABLE.into())
}

fn placed(root: &Path, reported: &Path) -> Option<PathBuf> {
    let name = reported.file_name()?;
    let folder = reported.parent()?.canonicalize().ok()?;

    (folder.parent() == Some(root)).then(|| folder.join(name))
}

fn private_file(path: &Path) -> Option<Found> {
    let folder = fs::symlink_metadata(path.parent()?).ok()?;
    let meta = fs::symlink_metadata(path).ok()?;
    let name = name_of(path).filter(|name| !is_junk(name))?;
    let usable = folder.is_dir() && meta.is_file() && meta.len() <= max_file_bytes();

    usable.then(|| Found {
        source: source_of(path, &meta, true),
        name,
        folders: Vec::new(),
        modified: modified_ms(&meta),
    })
}

fn drop_place(path: &Path) {
    if let Some(folder) = path.parent() {
        let _ = fs::remove_dir_all(folder);
    }
}

pub fn privately_picked(root: &Path, reported: &[String]) -> Vec<Found> {
    let mut found: Vec<Found> = Vec::new();

    for path in reported
        .iter()
        .filter_map(|path| placed(root, Path::new(path)))
    {
        if found.iter().any(|item| item.source.path == path) {
            continue;
        }

        match private_file(&path) {
            Some(item) if found.len() < MAX_IMPORT_FILES => found.push(item),
            _ => drop_place(&path),
        }
    }

    found
}

pub fn abandon(root: &Path, reported: &[String]) {
    for item in privately_picked(root, reported) {
        discard(&item.source);
    }
}

#[cfg(test)]
mod tests;
