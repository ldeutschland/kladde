use super::{clear, discard_incoming, incoming, outgoing, prepare};
use std::{
    fs::{self, File},
    os::unix::fs::{PermissionsExt, symlink},
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

use uuid::Uuid;

const OLD: Duration = Duration::from_secs(2 * 60 * 60);
const PERMISSION_BITS: u32 = 0o777;

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("kladde-finder-test-{}", Uuid::new_v4()));

        fs::create_dir_all(&dir).unwrap();
        prepare(&dir).unwrap();

        Self(dir)
    }

    fn hand(&self, bytes: &[u8]) -> Uuid {
        let token = Uuid::new_v4();
        let folder = self.0.join("in").join(token.to_string());

        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("content"), bytes).unwrap();

        token
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn mode(path: &Path) -> u32 {
    fs::symlink_metadata(path).unwrap().permissions().mode() & PERMISSION_BITS
}

fn age(path: &Path) {
    let old = SystemTime::now() - OLD;

    File::open(path).unwrap().set_modified(old).unwrap();
}

#[test]
fn the_exchange_folders_are_private() {
    let scratch = Scratch::new();

    assert_eq!(mode(&scratch.0.join("in")), 0o700);
    assert_eq!(mode(&scratch.0.join("out")), 0o700);
}

#[test]
fn a_handed_file_is_taken_with_the_given_name_and_time() {
    let scratch = Scratch::new();
    let token = scratch.hand(b"hello");
    let found = incoming(&scratch.0, token, "Brief.txt", 1_700_000_000_000).unwrap();

    assert_eq!(found.name, "Brief.txt");
    assert_eq!(found.modified, 1_700_000_000_000);
    assert_eq!(found.source.size, 5);
    assert!(found.source.private);
}

#[test]
fn a_file_without_a_time_keeps_its_own() {
    let scratch = Scratch::new();
    let token = scratch.hand(b"hello");
    let found = incoming(&scratch.0, token, "Brief.txt", 0).unwrap();

    assert!(found.modified > 0);
}

#[test]
fn an_unknown_token_is_refused() {
    let scratch = Scratch::new();

    assert!(incoming(&scratch.0, Uuid::new_v4(), "a.txt", 0).is_err());
}

#[test]
fn a_link_in_place_of_the_file_is_refused() {
    let scratch = Scratch::new();
    let secret = scratch.0.join("secret");
    let token = Uuid::new_v4();
    let folder = scratch.0.join("in").join(token.to_string());

    fs::write(&secret, b"private").unwrap();
    fs::create_dir_all(&folder).unwrap();
    symlink(&secret, folder.join("content")).unwrap();

    assert!(incoming(&scratch.0, token, "a.txt", 0).is_err());
}

#[test]
fn a_link_in_place_of_the_folder_is_refused() {
    let scratch = Scratch::new();
    let elsewhere = scratch.0.join("elsewhere");
    let token = Uuid::new_v4();

    fs::create_dir_all(&elsewhere).unwrap();
    fs::write(elsewhere.join("content"), b"private").unwrap();
    symlink(&elsewhere, scratch.0.join("in").join(token.to_string())).unwrap();

    assert!(incoming(&scratch.0, token, "a.txt", 0).is_err());
}

#[test]
fn a_discarded_file_is_gone() {
    let scratch = Scratch::new();
    let token = scratch.hand(b"hello");

    discard_incoming(&scratch.0, token);

    assert!(incoming(&scratch.0, token, "a.txt", 0).is_err());
}

#[test]
fn an_outgoing_file_is_private_and_new() {
    let scratch = Scratch::new();
    let (token, path, _file) = outgoing(&scratch.0).unwrap();

    assert_eq!(path, scratch.0.join("out").join(token.to_string()));
    assert_eq!(mode(&path), 0o600);
}

#[test]
fn stale_files_are_swept_and_fresh_ones_kept() {
    let scratch = Scratch::new();
    let fresh = scratch.hand(b"new");
    let stale = scratch.hand(b"old");
    let (_, left_over, _file) = outgoing(&scratch.0).unwrap();

    age(&scratch.0.join("in").join(stale.to_string()));
    age(&left_over);
    prepare(&scratch.0).unwrap();

    assert!(incoming(&scratch.0, fresh, "a.txt", 0).is_ok());
    assert!(incoming(&scratch.0, stale, "a.txt", 0).is_err());
    assert!(!left_over.exists());
}

#[test]
fn clearing_leaves_no_handed_files_behind() {
    let scratch = Scratch::new();
    let other = scratch.0.join("kept");

    scratch.hand(b"eins");
    outgoing(&scratch.0).unwrap();
    fs::write(&other, b"zwei").unwrap();
    clear(&scratch.0);

    assert!(!scratch.0.join("in").exists());
    assert!(!scratch.0.join("out").exists());
    assert!(other.exists());
}
