use crate::{
    notebook::vault,
    platform::storage::{available_space, exclude_from_backup},
};

use kladde_crypto::files::File as EncryptedFile;
use kladde_protocol::{MAX_ENCODED_ATTACHMENT, decode_attachment, encode};
use std::{
    collections::BTreeSet,
    fs::{self, File, OpenOptions},
    io::{ErrorKind, Read, Seek, SeekFrom, Write},
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::{Path, PathBuf},
    sync::OnceLock,
    time::{Duration, SystemTime},
};

use tauri::AppHandle;
use uuid::Uuid;

const FOLDER: &str = "parts";
const STAGING: &str = "staging";
const PARTIAL: &str = ".partial";
const SHARD_CHARS: usize = 2;
const PRIVATE_FILE: u32 = 0o600;
const PRIVATE_FOLDER: u32 = 0o700;
const GRACE: Duration = Duration::from_secs(60 * 60);
const UNAVAILABLE: &str = "Attachment storage unavailable";
const WRITE_FAILED: &str = "Attachment could not be saved";
pub const INVALID_LOCAL_FILE: &str = "Invalid local file";
const READ_FAILED: &str = "Attachment could not be read";
const NO_ROOM: &str = "Not enough space on this device";
const NEW_FILE_RESERVE: u64 = 256 * 1024 * 1024;

static READY: OnceLock<PathBuf> = OnceLock::new();

pub fn folder(app: &AppHandle) -> Result<PathBuf, String> {
    if let Some(dir) = READY.get() {
        return Ok(dir.clone());
    }

    let dir = vault::folder(app)?.join(FOLDER);

    private_folder(&dir).map_err(|_| UNAVAILABLE)?;
    exclude_from_backup(&dir);

    Ok(READY.get_or_init(|| dir).clone())
}

fn private_folder(dir: &Path) -> std::io::Result<()> {
    fs::DirBuilder::new()
        .recursive(true)
        .mode(PRIVATE_FOLDER)
        .create(dir)
}

fn shard_of(dir: &Path, id: Uuid) -> PathBuf {
    let simple = id.simple().to_string();

    dir.join(&simple[..SHARD_CHARS])
}

fn path_of(dir: &Path, id: Uuid) -> PathBuf {
    shard_of(dir, id).join(id.to_string())
}

fn sync_folder(dir: &Path) {
    if let Ok(folder) = File::open(dir) {
        let _ = folder.sync_all();
    }
}

fn write_new(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(PRIVATE_FILE)
        .open(path)?;

    file.write_all(bytes)?;

    file.sync_all()
}

fn place(partial: &Path, dir: &Path, id: Uuid) -> std::io::Result<()> {
    let shard = shard_of(dir, id);

    private_folder(&shard)?;
    fs::rename(partial, path_of(dir, id))?;
    sync_folder(&shard);

    Ok(())
}

pub struct Staged {
    partial: PathBuf,
}

impl Staged {
    pub fn place(self, dir: &Path, id: Uuid) -> Result<(), String> {
        place(&self.partial, dir, id).map_err(|_| WRITE_FAILED.into())
    }
}

impl Drop for Staged {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.partial);
    }
}

pub(super) fn has_room(available: Option<u64>, incoming: u64) -> bool {
    available.is_none_or(|free| free >= incoming.saturating_add(NEW_FILE_RESERVE))
}

pub fn ensure_room(app: &AppHandle, incoming: u64) -> Result<(), String> {
    if has_room(available_space(&folder(app)?), incoming) {
        return Ok(());
    }

    Err(NO_ROOM.into())
}

pub fn stage(dir: &Path, file: &EncryptedFile) -> Result<Staged, String> {
    let bytes = encode(file).map_err(|_| WRITE_FAILED)?;

    if bytes.len() > MAX_ENCODED_ATTACHMENT {
        return Err(WRITE_FAILED.into());
    }

    let staging = dir.join(STAGING);

    private_folder(&staging).map_err(|_| WRITE_FAILED)?;
    let staged = Staged {
        partial: staging.join(format!("{}{PARTIAL}", Uuid::new_v4())),
    };

    write_new(&staged.partial, &bytes).map_err(|_| WRITE_FAILED)?;

    Ok(staged)
}

pub fn write(dir: &Path, id: Uuid, file: &EncryptedFile) -> Result<(), String> {
    stage(dir, file)?.place(dir, id)
}

fn is_regular(path: &Path) -> std::io::Result<bool> {
    Ok(fs::symlink_metadata(path)?.is_file())
}

pub fn size(dir: &Path, id: Uuid) -> Option<u64> {
    fs::symlink_metadata(path_of(dir, id))
        .ok()
        .filter(|found| found.is_file())
        .map(|found| found.len())
}

pub fn remove(dir: &Path, id: Uuid) {
    let _ = fs::remove_file(path_of(dir, id));
}

pub fn exists(dir: &Path, id: Uuid) -> bool {
    is_regular(&path_of(dir, id)).unwrap_or(false)
}

fn is_readable(path: &Path) -> Result<bool, String> {
    match is_regular(path) {
        Ok(true) => Ok(true),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
        _ => Err(READ_FAILED.into()),
    }
}

fn read_limited(path: &Path) -> Result<Option<Vec<u8>>, String> {
    if !is_readable(path)? {
        return Ok(None);
    }

    let limit = MAX_ENCODED_ATTACHMENT as u64 + 1;
    let file = File::open(path).map_err(|_| READ_FAILED)?;
    let expected = file.metadata().map_or(0, |found| found.len().min(limit));
    let mut bytes = Vec::with_capacity(usize::try_from(expected).unwrap_or(0));

    file.take(limit)
        .read_to_end(&mut bytes)
        .map_err(|_| READ_FAILED)?;

    if bytes.len() > MAX_ENCODED_ATTACHMENT {
        return Err(READ_FAILED.into());
    }

    Ok(Some(bytes))
}

pub fn read_span(
    dir: &Path,
    id: Uuid,
    offset: u64,
    length: usize,
) -> Result<Option<Vec<u8>>, String> {
    let path = path_of(dir, id);

    if length > MAX_ENCODED_ATTACHMENT {
        return Err(READ_FAILED.into());
    }

    if !is_readable(&path)? {
        return Ok(None);
    }

    let mut file = File::open(&path).map_err(|_| READ_FAILED)?;
    let mut bytes = Vec::with_capacity(length);

    file.seek(SeekFrom::Start(offset))
        .map_err(|_| READ_FAILED)?;
    file.take(length as u64)
        .read_to_end(&mut bytes)
        .map_err(|_| READ_FAILED)?;

    Ok(Some(bytes))
}

pub fn read(dir: &Path, id: Uuid) -> Result<Option<EncryptedFile>, String> {
    let Some(bytes) = read_limited(&path_of(dir, id))? else {
        return Ok(None);
    };

    decode_attachment(&bytes)
        .map(Some)
        .map_err(|_| INVALID_LOCAL_FILE.into())
}

fn is_stale(path: &Path, now: SystemTime) -> bool {
    fs::symlink_metadata(path)
        .and_then(|found| found.modified())
        .is_ok_and(|modified| now.duration_since(modified).is_ok_and(|age| age >= GRACE))
}

fn stored_in(shard: &Path) -> Vec<(Uuid, PathBuf)> {
    let Ok(entries) = fs::read_dir(shard) else {
        return Vec::new();
    };

    entries
        .flatten()
        .filter_map(|entry| {
            let id: Uuid = entry.file_name().to_str()?.parse().ok()?;

            (shard_of(shard.parent()?, id) == shard).then(|| (id, entry.path()))
        })
        .collect()
}

fn shards(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };

    entries
        .flatten()
        .filter(|entry| {
            let name = entry.file_name();
            let name = name.to_string_lossy();

            name.len() == SHARD_CHARS && name.bytes().all(|b| b.is_ascii_hexdigit())
        })
        .map(|entry| entry.path())
        .collect()
}

fn remove_stale_partials(dir: &Path, now: SystemTime) {
    let Ok(entries) = fs::read_dir(dir.join(STAGING)) else {
        return;
    };

    for entry in entries.flatten() {
        let path = entry.path();
        let partial = entry.file_name().to_string_lossy().ends_with(PARTIAL);

        if partial && is_stale(&path, now) {
            let _ = fs::remove_file(path);
        }
    }
}

pub fn collect(dir: &Path, kept: &BTreeSet<Uuid>, now: SystemTime) {
    remove_stale_partials(dir, now);

    for shard in shards(dir) {
        for (id, path) in stored_in(&shard) {
            if !kept.contains(&id) && is_stale(&path, now) {
                let _ = fs::remove_file(path);
            }
        }
    }
}

#[cfg(test)]
mod tests;
