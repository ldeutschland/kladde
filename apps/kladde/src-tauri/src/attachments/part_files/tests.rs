use super::{
    GRACE, PRIVATE_FILE, PRIVATE_FOLDER, STAGING, collect, exists, path_of, read, read_span, size,
    write,
};

use crate::attachments::{scratch::Scratch, uploads::fails_one_file};
use kladde_crypto::{
    self as c,
    files::{CHUNK, File as EncryptedFile, LAYOUT_HEAD, Layout},
};

use kladde_protocol::MAX_ENCODED_ATTACHMENT;
use std::{
    collections::BTreeSet,
    fs,
    os::unix::fs::{PermissionsExt, symlink},
    path::Path,
    time::{Duration, SystemTime},
};

use uuid::Uuid;

const CONTENT: usize = c::files::CHUNK + 10;
const PERMISSION_BITS: u32 = 0o777;
const CHUNKED: usize = 2 * CHUNK + 10;
const PATTERN_PERIOD: usize = 251;

fn encrypted() -> EncryptedFile {
    c::files::encrypt(&c::key(), &[3; CONTENT]).unwrap()
}

fn mode(path: &Path) -> u32 {
    fs::metadata(path).unwrap().permissions().mode() & PERMISSION_BITS
}

fn later() -> SystemTime {
    SystemTime::now() + GRACE + Duration::from_secs(1)
}

fn written(dir: &Scratch) -> (Uuid, EncryptedFile) {
    let (id, file) = (Uuid::new_v4(), encrypted());

    write(dir.path(), id, &file).unwrap();

    (id, file)
}

#[test]
fn a_written_part_reads_back_unchanged() {
    let dir = Scratch::new();
    let (id, file) = written(&dir);

    assert!(exists(dir.path(), id));
    assert!(read(dir.path(), id).unwrap() == Some(file));
}

#[test]
fn parts_are_readable_only_by_the_app() {
    let dir = Scratch::new();
    let (id, _) = written(&dir);
    let path = path_of(dir.path(), id);

    assert_eq!(mode(&path), PRIVATE_FILE);
    assert_eq!(mode(path.parent().unwrap()), PRIVATE_FOLDER);
    assert_eq!(mode(&dir.path().join(STAGING)), PRIVATE_FOLDER);
}

#[test]
fn a_missing_part_reads_as_nothing() {
    let dir = Scratch::new();

    assert!(read(dir.path(), Uuid::new_v4()).unwrap().is_none());
    assert!(!exists(dir.path(), Uuid::new_v4()));
}

#[test]
fn rewriting_a_part_replaces_it_whole() {
    let dir = Scratch::new();
    let (id, _) = written(&dir);
    let replacement = encrypted();

    write(dir.path(), id, &replacement).unwrap();

    assert!(read(dir.path(), id).unwrap() == Some(replacement));
    assert_eq!(fs::read_dir(dir.path().join(STAGING)).unwrap().count(), 0);
}

#[test]
fn damaged_oversized_and_linked_parts_are_refused() {
    let dir = Scratch::new();
    let (damaged, _) = written(&dir);
    let (oversized, _) = written(&dir);
    let (linked, _) = written(&dir);
    let outside = dir.path().join("outside");

    fs::write(path_of(dir.path(), damaged), b"not a part").unwrap();
    fs::write(
        path_of(dir.path(), oversized),
        vec![0; MAX_ENCODED_ATTACHMENT + 1],
    )
    .unwrap();
    fs::write(&outside, b"elsewhere").unwrap();
    fs::remove_file(path_of(dir.path(), linked)).unwrap();
    symlink(&outside, path_of(dir.path(), linked)).unwrap();

    for id in [damaged, oversized, linked] {
        assert!(read(dir.path(), id).is_err());
    }

    assert!(!exists(dir.path(), linked));
}

#[test]
fn a_damaged_part_holds_up_only_its_own_file() {
    let dir = Scratch::new();
    let (damaged, _) = written(&dir);

    fs::write(path_of(dir.path(), damaged), b"not a part").unwrap();
    let problem = read(dir.path(), damaged).err().unwrap();

    assert!(fails_one_file(&problem));
}

#[test]
fn collecting_keeps_referenced_and_recent_parts() {
    let dir = Scratch::new();
    let (kept, _) = written(&dir);
    let (orphan, _) = written(&dir);
    let kept_ids = BTreeSet::from([kept]);

    collect(dir.path(), &kept_ids, SystemTime::now());
    assert!(exists(dir.path(), orphan));

    collect(dir.path(), &kept_ids, later());
    assert!(exists(dir.path(), kept));
    assert!(!exists(dir.path(), orphan));
}

#[test]
fn collecting_clears_abandoned_writes_and_ignores_strangers() {
    let dir = Scratch::new();
    let (id, _) = written(&dir);
    let partial = dir.path().join(STAGING).join("abandoned.partial");
    let stranger = path_of(dir.path(), id).with_file_name("notes.txt");

    fs::write(&partial, b"half").unwrap();
    fs::write(&stranger, b"kept").unwrap();

    collect(dir.path(), &BTreeSet::from([id]), later());

    assert!(!partial.exists());
    assert!(stranger.exists());
    assert!(exists(dir.path(), id));
}

fn chunked_plain() -> Vec<u8> {
    (0..CHUNKED).map(|at| (at % PATTERN_PERIOD) as u8).collect()
}

fn opened_chunk(
    dir: &Path,
    id: Uuid,
    key: &c::Key,
    layout: &Layout,
    index: usize,
) -> Option<Vec<u8>> {
    let span = layout.span(index)?;
    let sealed = read_span(dir, id, span.offset, span.length).unwrap()?;
    let opened = layout.opened(key, index, &sealed).ok()?;

    Some(opened.to_vec())
}

#[test]
fn each_chunk_of_a_stored_part_is_read_and_decrypted_on_its_own() {
    let dir = Scratch::new();
    let (id, key, plain) = (Uuid::new_v4(), c::key(), chunked_plain());

    write(dir.path(), id, &c::files::encrypt(&key, &plain).unwrap()).unwrap();

    let head = read_span(dir.path(), id, 0, LAYOUT_HEAD).unwrap().unwrap();
    let layout = Layout::of(&head).unwrap();
    let stored = size(dir.path(), id).unwrap();

    assert_eq!(layout.plain_length(stored), Some(CHUNKED));

    for (index, expected) in plain.chunks(CHUNK).enumerate().rev() {
        let opened = opened_chunk(dir.path(), id, &key, &layout, index);

        assert_eq!(opened.as_deref(), Some(expected), "{index}");
    }

    assert!(opened_chunk(dir.path(), id, &key, &layout, layout.chunks()).is_none());
    assert!(
        read_span(dir.path(), id, stored, CHUNK)
            .unwrap()
            .unwrap()
            .is_empty()
    );
}

#[test]
fn a_damaged_chunk_on_disk_fails_alone() {
    let dir = Scratch::new();
    let (id, key, plain) = (Uuid::new_v4(), c::key(), chunked_plain());

    write(dir.path(), id, &c::files::encrypt(&key, &plain).unwrap()).unwrap();

    let head = read_span(dir.path(), id, 0, LAYOUT_HEAD).unwrap().unwrap();
    let layout = Layout::of(&head).unwrap();
    let middle = layout.span(1).unwrap();
    let path = path_of(dir.path(), id);
    let mut bytes = fs::read(&path).unwrap();
    let damaged_at = middle.offset as usize + middle.length / 2;

    bytes[damaged_at] ^= 1;
    fs::write(&path, bytes).unwrap();

    let expected: Vec<&[u8]> = plain.chunks(CHUNK).collect();

    assert_eq!(opened_chunk(dir.path(), id, &key, &layout, 1), None);
    assert_eq!(
        opened_chunk(dir.path(), id, &key, &layout, 0).as_deref(),
        Some(expected[0])
    );
    assert_eq!(
        opened_chunk(dir.path(), id, &key, &layout, 2).as_deref(),
        Some(expected[2])
    );
}
