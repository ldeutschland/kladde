use crate::{
    drive::import::{Found, max_file_bytes, modified_ms, source_of},
    platform::storage::exclude_from_backup,
};

use std::{
    fs::{self, DirBuilder, File, OpenOptions},
    io::ErrorKind,
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

use uuid::Uuid;

const INCOMING: &str = "in";
const OUTGOING: &str = "out";
const CONTENT: &str = "content";
const PRIVATE_FOLDER: u32 = 0o700;
const PRIVATE_FILE: u32 = 0o600;
const STALE_AFTER: Duration = Duration::from_secs(60 * 60);
const UNAVAILABLE: &str = "Finder exchange unavailable";
const MISSING: &str = "Handed file missing";
const TOO_LARGE: &str = "File too large";

fn private_folder(path: &Path) -> Result<(), String> {
    match DirBuilder::new().mode(PRIVATE_FOLDER).create(path) {
        Ok(()) => {}
        Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
        Err(_) => return Err(UNAVAILABLE.into()),
    }

    let meta = fs::symlink_metadata(path).map_err(|_| UNAVAILABLE)?;

    if !meta.is_dir() {
        return Err(UNAVAILABLE.into());
    }

    exclude_from_backup(path);

    Ok(())
}

fn is_stale(path: &Path, now: SystemTime) -> bool {
    fs::symlink_metadata(path)
        .and_then(|meta| meta.modified())
        .ok()
        .and_then(|modified| now.duration_since(modified).ok())
        .is_some_and(|age| age >= STALE_AFTER)
}

fn remove(path: &Path) {
    let is_folder = fs::symlink_metadata(path).is_ok_and(|meta| meta.is_dir());

    let _ = if is_folder {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    };
}

fn sweep(folder: &Path) {
    let Ok(entries) = fs::read_dir(folder) else {
        return;
    };

    let now = SystemTime::now();

    for path in entries.filter_map(|entry| entry.ok().map(|entry| entry.path())) {
        if is_stale(&path, now) {
            remove(&path);
        }
    }
}

pub fn prepare(root: &Path) -> Result<(), String> {
    for name in [INCOMING, OUTGOING] {
        let folder = root.join(name);

        private_folder(&folder)?;
        sweep(&folder);
    }

    Ok(())
}

pub fn clear(root: &Path) {
    for name in [INCOMING, OUTGOING] {
        remove(&root.join(name));
    }
}

fn incoming_folder(root: &Path, token: Uuid) -> PathBuf {
    root.join(INCOMING).join(token.to_string())
}

pub fn incoming(root: &Path, token: Uuid, name: &str, modified: i64) -> Result<Found, String> {
    let folder = incoming_folder(root, token);
    let path = folder.join(CONTENT);
    let holder = fs::symlink_metadata(&folder).map_err(|_| MISSING)?;
    let meta = fs::symlink_metadata(&path).map_err(|_| MISSING)?;

    if !holder.is_dir() || !meta.is_file() {
        return Err(MISSING.into());
    }

    if meta.len() > max_file_bytes() {
        remove(&folder);

        return Err(TOO_LARGE.into());
    }

    Ok(Found {
        source: source_of(&path, &meta, true),
        name: name.to_string(),
        folders: Vec::new(),
        modified: if modified > 0 {
            modified
        } else {
            modified_ms(&meta)
        },
    })
}

pub fn discard_incoming(root: &Path, token: Uuid) {
    remove(&incoming_folder(root, token));
}

pub fn outgoing(root: &Path) -> Result<(Uuid, PathBuf, File), String> {
    let token = Uuid::new_v4();
    let path = root.join(OUTGOING).join(token.to_string());
    let file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(PRIVATE_FILE)
        .open(&path)
        .map_err(|_| UNAVAILABLE)?;

    Ok((token, path, file))
}

#[cfg(test)]
mod tests;
