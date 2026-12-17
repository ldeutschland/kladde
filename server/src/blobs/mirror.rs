use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
};

use uuid::Uuid;

const SHELF_NAME_LENGTH: usize = 2;
const UNFINISHED_COPY: &str = "copying";

#[derive(Debug, Default, PartialEq)]
pub struct Mirrored {
    pub copied: u64,
    pub copied_bytes: u64,
    pub removed: u64,
    pub unchanged: u64,
}

type Files = BTreeMap<PathBuf, u64>;

fn named_as_id(name: &std::ffi::OsStr) -> bool {
    name.to_str()
        .is_some_and(|name| name.parse::<Uuid>().is_ok())
}

fn named_as_shelf(name: &std::ffi::OsStr) -> bool {
    name.to_str().is_some_and(|name| {
        name.len() == SHELF_NAME_LENGTH && name.bytes().all(|b| b.is_ascii_hexdigit())
    })
}

fn entries(directory: &Path) -> io::Result<Vec<fs::DirEntry>> {
    match fs::read_dir(directory) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        entries => entries?.collect(),
    }
}

fn add_blobs(found: &mut Files, directory: &Path, prefix: &Path) -> io::Result<()> {
    for entry in entries(directory)? {
        if named_as_id(&entry.file_name()) && entry.file_type()?.is_file() {
            found.insert(prefix.join(entry.file_name()), entry.metadata()?.len());
        }
    }

    Ok(())
}

pub(crate) fn account_blobs(account: &Path) -> io::Result<Files> {
    let mut found = Files::new();

    add_blobs(&mut found, account, Path::new(""))?;

    for entry in entries(account)? {
        if named_as_shelf(&entry.file_name()) && entry.file_type()?.is_dir() {
            add_blobs(&mut found, &entry.path(), Path::new(&entry.file_name()))?;
        }
    }

    Ok(found)
}

fn accounts(root: &Path) -> io::Result<Vec<std::ffi::OsString>> {
    let mut found = Vec::new();

    for entry in entries(root)? {
        if named_as_id(&entry.file_name()) && entry.file_type()?.is_dir() {
            found.push(entry.file_name());
        }
    }

    Ok(found)
}

fn copy_whole(from: &Path, to: &Path) -> io::Result<Option<u64>> {
    if let Some(parent) = to.parent() {
        fs::create_dir_all(parent)?;
    }

    let unfinished = to.with_extension(UNFINISHED_COPY);
    let bytes = match fs::copy(from, &unfinished) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        copied => copied?,
    };

    fs::File::open(&unfinished)?.sync_all()?;
    fs::rename(&unfinished, to)?;

    Ok(Some(bytes))
}

fn remove_emptied(account: &Path) {
    for entry in entries(account).unwrap_or_default() {
        if named_as_shelf(&entry.file_name()) {
            let _ = fs::remove_dir(entry.path());
        }
    }

    let _ = fs::remove_dir(account);
}

fn mirror_account(from: &Path, to: &Path, done: &mut Mirrored) -> io::Result<()> {
    let source = account_blobs(from)?;
    let target = account_blobs(to)?;

    for (blob, size) in &source {
        if target.get(blob) == Some(size) {
            done.unchanged += 1;

            continue;
        }

        if let Some(bytes) = copy_whole(&from.join(blob), &to.join(blob))? {
            done.copied += 1;
            done.copied_bytes += bytes;
        }
    }

    for blob in target.keys().filter(|blob| !source.contains_key(*blob)) {
        fs::remove_file(to.join(blob))?;
        done.removed += 1;
    }

    if source.is_empty() {
        remove_emptied(to);
    }

    Ok(())
}

pub fn mirror(from: &Path, to: &Path) -> io::Result<Mirrored> {
    if !from.is_dir() {
        return Err(io::ErrorKind::NotFound.into());
    }

    fs::create_dir_all(to)?;
    let mut done = Mirrored::default();
    let kept = accounts(from)?;

    for account in &kept {
        mirror_account(&from.join(account), &to.join(account), &mut done)?;
    }

    for account in accounts(to)?.iter().filter(|a| !kept.contains(a)) {
        mirror_account(&from.join(account), &to.join(account), &mut done)?;
    }

    Ok(done)
}

pub fn mirrored_line(done: &Mirrored) -> String {
    format!(
        "mirrored copied={} copied_bytes={} removed={} unchanged={}",
        done.copied, done.copied_bytes, done.removed, done.unchanged
    )
}
