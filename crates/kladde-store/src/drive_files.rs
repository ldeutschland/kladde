use crate::{
    Error,
    parts::{FILES, file_id, listed_parts, opened},
};

use serde::Serialize;
use std::collections::{BTreeSet, HashMap};
use uuid::Uuid;
use yrs::{Any, Map, Out, Transact};

pub const PART_BYTES: u64 = 8 * 1024 * 1024;
pub const MAX_REVISION_PARTS: usize = 2048;
pub const MAX_REVISIONS: usize = 64;
pub const MAX_LISTED_PARTS: usize = 16_384;
pub const MAX_NAME_CHARS: usize = 255;
const MAX_TYPE_BYTES: usize = 127;
const HASH_CHARS: usize = 64;
const MAX_TIME_MS: i64 = 32_503_680_000_000;
const BIDI_CONTROLS: [(char, char); 2] = [('\u{202A}', '\u{202E}'), ('\u{2066}', '\u{2069}')];

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Revision {
    pub id: Uuid,
    pub name: String,
    #[serde(rename = "type")]
    pub media: String,
    pub size: u64,
    pub parts: Vec<Uuid>,
    pub base: Option<Uuid>,
    pub at: i64,
    pub modified: i64,
    pub dropped: bool,
}

#[derive(Debug, Default, PartialEq, Eq, Serialize)]
pub struct FileState {
    pub current: Option<Uuid>,
    pub heads: Vec<Uuid>,
    pub revisions: Vec<Revision>,
}

pub(crate) type Fields = HashMap<String, Any>;

pub(crate) fn number(fields: &Fields, key: &str) -> Option<i64> {
    match fields.get(key) {
        Some(Any::Number(value)) => value.as_i64(),
        _ => None,
    }
}

fn text<'a>(fields: &'a Fields, key: &str) -> Option<&'a str> {
    match fields.get(key) {
        Some(Any::String(value)) => Some(value),
        _ => None,
    }
}

fn is_hidden(c: char) -> bool {
    c.is_control()
        || BIDI_CONTROLS
            .iter()
            .any(|(from, to)| (*from..=*to).contains(&c))
}

fn name_of(fields: &Fields) -> Result<String, Error> {
    let name = text(fields, "name").ok_or(Error::Invalid)?;
    let chars = name.chars().count();

    if chars == 0 || chars > MAX_NAME_CHARS || name.contains('/') || name.chars().any(is_hidden) {
        return Err(Error::Invalid);
    }

    Ok(name.to_string())
}

fn is_media_word(word: &str) -> bool {
    !word.is_empty()
        && word
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"+-.".contains(&b))
}

fn media_of(fields: &Fields) -> Result<String, Error> {
    let media = text(fields, "type").unwrap_or_default();

    if media.is_empty() {
        return Ok(String::new());
    }

    let valid = media.len() <= MAX_TYPE_BYTES
        && media
            .split_once('/')
            .is_some_and(|(top, sub)| is_media_word(top) && is_media_word(sub));

    if !valid {
        return Err(Error::Invalid);
    }

    Ok(media.to_string())
}

fn size_of(fields: &Fields, parts: usize) -> Result<u64, Error> {
    let size = number(fields, "size")
        .and_then(|size| u64::try_from(size).ok())
        .ok_or(Error::Invalid)?;
    let full = parts as u64 * PART_BYTES;
    let fits = size <= full && (size > full - PART_BYTES || (parts == 1 && size == 0));

    if !fits {
        return Err(Error::Invalid);
    }

    Ok(size)
}

fn check_hashes(fields: &Fields, parts: usize) -> Result<(), Error> {
    let Some(Any::Array(hashes)) = fields.get("sha256") else {
        return Err(Error::Invalid);
    };

    let valid = hashes.len() == parts
        && hashes.iter().all(|hash| {
            matches!(hash, Any::String(hex) if hex.len() == HASH_CHARS
                && hex.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)))
        });

    if !valid {
        return Err(Error::Invalid);
    }

    Ok(())
}

fn time_of(fields: &Fields, key: &str) -> Result<i64, Error> {
    number(fields, key)
        .filter(|time| (0..=MAX_TIME_MS).contains(time))
        .ok_or(Error::Invalid)
}

fn base_of(fields: &Fields, id: Uuid) -> Result<Option<Uuid>, Error> {
    let Some(value) = fields.get("base") else {
        return Ok(None);
    };

    let base = match value {
        Any::Null => return Ok(None),
        Any::String(text) => file_id(text)?,
        _ => return Err(Error::Invalid),
    };

    if base == id {
        return Err(Error::Invalid);
    }

    Ok(Some(base))
}

fn revision_of(key: &str, value: &Out) -> Result<Revision, Error> {
    let id = file_id(key)?;
    let Out::Any(Any::Map(fields)) = value else {
        return Err(Error::Invalid);
    };

    let parts = listed_parts(value)?.ok_or(Error::Invalid)?;

    if parts.len() > MAX_REVISION_PARTS {
        return Err(Error::Invalid);
    }

    check_hashes(fields, parts.len())?;

    Ok(Revision {
        id,
        name: name_of(fields)?,
        media: media_of(fields)?,
        size: size_of(fields, parts.len())?,
        base: base_of(fields, id)?,
        at: time_of(fields, "at")?,
        modified: time_of(fields, "modified")?,
        dropped: matches!(fields.get("dropped"), Some(Any::Bool(true))),
        parts,
    })
}

pub(crate) fn revisions_of(data: &[u8]) -> Result<Vec<Revision>, Error> {
    let (doc, files) = opened(data, FILES)?;
    let tx = doc.transact();

    if files.len(&tx) as usize > MAX_REVISIONS {
        return Err(Error::Invalid);
    }

    let revisions = files
        .iter(&tx)
        .map(|(key, value)| revision_of(key, &value))
        .collect::<Result<Vec<_>, _>>()?;
    let parts: usize = revisions.iter().map(|revision| revision.parts.len()).sum();

    if parts > MAX_LISTED_PARTS {
        return Err(Error::Invalid);
    }

    Ok(revisions)
}

pub fn heads_of(revisions: &[Revision]) -> Vec<Uuid> {
    let superseded: BTreeSet<Uuid> = revisions.iter().filter_map(|r| r.base).collect();

    revisions
        .iter()
        .filter(|revision| !revision.dropped && !superseded.contains(&revision.id))
        .map(|revision| revision.id)
        .collect()
}

fn current_of(revisions: &[Revision], heads: &[Uuid]) -> Option<Uuid> {
    revisions
        .iter()
        .filter(|revision| heads.contains(&revision.id))
        .max_by_key(|revision| (revision.at, revision.id))
        .map(|revision| revision.id)
}

pub fn file_state(data: &[u8]) -> Result<FileState, Error> {
    let mut revisions = revisions_of(data)?;

    revisions.sort_by_key(|revision| std::cmp::Reverse((revision.at, revision.id)));
    let heads = heads_of(&revisions);

    Ok(FileState {
        current: current_of(&revisions, &heads),
        heads,
        revisions,
    })
}

pub(crate) fn check_file(data: &[u8]) -> Result<(), Error> {
    revisions_of(data).map(drop)
}
