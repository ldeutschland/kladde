use super::{
    Found, MAX_IMPORT_FILES, TOO_LARGE, UNAVAILABLE, is_junk, max_file_bytes, modified_ms, name_of,
    source_of,
};

use std::{
    fs::Metadata,
    path::{Path, PathBuf},
};

pub const MAX_IMPORT_DEPTH: usize = 32;
const TOO_MANY: &str = "Too many files";

fn add_file(
    path: &Path,
    meta: &Metadata,
    folders: &[String],
    found: &mut Vec<Found>,
) -> Result<(), String> {
    let Some(name) = name_of(path).filter(|name| !is_junk(name)) else {
        return Ok(());
    };

    if meta.len() > max_file_bytes() {
        return Err(TOO_LARGE.into());
    }

    if found.len() >= MAX_IMPORT_FILES {
        return Err(TOO_MANY.into());
    }

    found.push(Found {
        source: source_of(path, meta, false),
        name,
        folders: folders.to_vec(),
        modified: modified_ms(meta),
    });

    Ok(())
}

fn walk(path: &Path, folders: &[String], found: &mut Vec<Found>) -> Result<(), String> {
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return Ok(());
    };

    if meta.is_file() {
        return add_file(path, &meta, folders, found);
    }

    if !meta.is_dir() {
        return Ok(());
    }

    let Some(name) = name_of(path).filter(|name| !is_junk(name)) else {
        return Ok(());
    };

    if folders.len() >= MAX_IMPORT_DEPTH {
        return Err(TOO_MANY.into());
    }

    let inside = [folders, &[name]].concat();
    let mut children: Vec<PathBuf> = std::fs::read_dir(path)
        .map_err(|_| UNAVAILABLE)?
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .collect();

    children.sort();

    for child in children {
        walk(&child, &inside, found)?;
    }

    Ok(())
}

pub(super) fn gather(paths: &[PathBuf]) -> Result<Vec<Found>, String> {
    let mut found = Vec::new();

    for path in paths {
        walk(path, &[], &mut found)?;
    }

    Ok(found)
}
