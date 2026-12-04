use super::{GRACE, PRIVATE_FILE, PRIVATE_FOLDER, STAGING, collect, exists, path_of, read, write};
use crate::attachments::scratch::Scratch;
use kladde_crypto::{self as c, files::File as EncryptedFile};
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
