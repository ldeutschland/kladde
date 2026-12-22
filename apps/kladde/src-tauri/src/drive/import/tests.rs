use super::{
    Capped, Source, TOO_LARGE, clean_name, discard, gather, is_junk, opened, remember,
    renew_waiting, take, valid_media, walking::MAX_IMPORT_DEPTH,
};

use std::{
    fs::{self, OpenOptions},
    io::{Read, Write},
    os::unix::fs::{MetadataExt, symlink},
    path::{Path, PathBuf},
    time::Instant,
};

use uuid::Uuid;

const LIMIT_BYTES: usize = 8;

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("kladde-import-test-{}", Uuid::new_v4()));

        fs::create_dir_all(&dir).unwrap();

        Self(dir)
    }

    fn file(&self, relative: &str, bytes: &[u8]) -> PathBuf {
        let path = self.0.join(relative);

        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, bytes).unwrap();

        path
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn source(path: &Path, private: bool) -> Source {
    let meta = fs::symlink_metadata(path).unwrap();

    Source {
        path: path.to_path_buf(),
        private,
        dev: meta.dev(),
        ino: meta.ino(),
        size: meta.len(),
        picked: Instant::now(),
    }
}

#[test]
fn junk_and_hidden_controls_are_dropped() {
    assert!(is_junk(".DS_Store"));
    assert!(is_junk("._Foto.jpg"));
    assert!(is_junk("Thumbs.db"));
    assert!(!is_junk("Bericht.pdf"));
    assert_eq!(clean_name("a\u{0}b\nc.txt").as_deref(), Some("abc.txt"));
    assert_eq!(clean_name("  "), None);
    assert_eq!(clean_name(&"x".repeat(400)).unwrap().chars().count(), 255);
}

#[test]
fn only_plain_media_types_are_kept() {
    assert!(valid_media("image/jpeg"));
    assert!(valid_media("application/vnd.ms-excel"));
    assert!(!valid_media("Image/JPEG"));
    assert!(!valid_media("text/html; charset=utf-8"));
    assert!(!valid_media("text"));
    assert!(!valid_media("a/b/c"));
}

#[test]
fn a_picked_folder_keeps_its_structure_and_skips_links_and_junk() {
    let scratch = Scratch::new();
    let root = scratch.0.join("Reise");

    scratch.file("Reise/Plan.txt", b"eins");
    scratch.file("Reise/Tag 1/Foto.jpg", b"zwei");
    scratch.file("Reise/.DS_Store", b"x");
    scratch.file("outside.txt", b"secret");
    symlink(scratch.0.join("outside.txt"), root.join("link.txt")).unwrap();
    symlink(&scratch.0, root.join("loop")).unwrap();

    let found = gather(std::slice::from_ref(&root)).unwrap();
    let shown: Vec<(Vec<String>, String)> = found
        .iter()
        .map(|item| (item.folders.clone(), item.name.clone()))
        .collect();

    assert_eq!(
        shown,
        vec![
            (vec!["Reise".to_string()], "Plan.txt".to_string()),
            (
                vec!["Reise".to_string(), "Tag 1".to_string()],
                "Foto.jpg".to_string()
            ),
        ]
    );
}

#[test]
fn folders_deeper_than_the_limit_are_refused() {
    let scratch = Scratch::new();
    let deep: Vec<String> = (0..=MAX_IMPORT_DEPTH)
        .map(|depth| depth.to_string())
        .collect();

    scratch.file(&(deep.join("/") + "/x.txt"), b"x");

    assert!(gather(&[scratch.0.join("0")]).is_err());
}

#[test]
fn a_token_is_used_once() {
    let scratch = Scratch::new();
    let path = scratch.file("a.txt", b"a");
    let found = gather(std::slice::from_ref(&path)).unwrap();
    let picked = remember(found, |_| "text/plain".to_string()).unwrap();

    assert_eq!(picked[0].media, "text/plain");
    assert_eq!(picked[0].size, 1);
    assert_eq!(take(picked[0].token).unwrap().path, path);
    assert!(take(picked[0].token).is_err());
    assert!(take(Uuid::new_v4()).is_err());
}

#[test]
fn files_still_waiting_start_their_hour_anew_after_each_import() {
    let scratch = Scratch::new();
    let path = scratch.file("a.txt", b"a");
    let found = gather(std::slice::from_ref(&path)).unwrap();
    let picked = remember(found, |_| "text/plain".to_string()).unwrap();
    let imported = Instant::now();

    renew_waiting();

    assert!(take(picked[0].token).unwrap().picked >= imported);
}

#[test]
fn a_file_swapped_after_picking_is_refused() {
    let scratch = Scratch::new();
    let path = scratch.file("a.txt", b"original");
    let picked = source(&path, false);

    assert!(opened(&picked).is_ok());

    fs::remove_file(&path).unwrap();
    scratch.file("a.txt", b"replaced");

    assert!(opened(&picked).is_err());

    fs::remove_file(&path).unwrap();
    symlink(scratch.0.join("missing"), &path).unwrap();

    assert!(opened(&picked).is_err());
}

#[test]
fn private_copies_are_removed_and_picked_originals_stay() {
    let scratch = Scratch::new();
    let private = scratch.file("private/one/a.txt", b"a");
    let original = scratch.file("b.txt", b"b");

    discard(&source(&private, true));
    discard(&source(&original, false));

    assert!(!private.exists() && !scratch.0.join("private/one").exists());
    assert!(original.exists());
}

#[test]
fn file_types_come_from_the_system() {
    use crate::platform::storage::media_type;

    assert_eq!(media_type("pdf").as_deref(), Some("application/pdf"));
    assert_eq!(media_type("jpg").as_deref(), Some("image/jpeg"));
    assert_eq!(media_type(""), None);
}

fn capped(path: &Path) -> Capped {
    Capped {
        file: fs::File::open(path).unwrap(),
        left: LIMIT_BYTES as u64,
    }
}

#[test]
fn a_file_is_read_whole_up_to_the_size_limit() {
    let scratch = Scratch::new();
    let path = scratch.file("a.bin", &[7; LIMIT_BYTES]);
    let mut read = Vec::new();

    capped(&path).read_to_end(&mut read).unwrap();

    assert_eq!(read, [7; LIMIT_BYTES]);
}

#[test]
fn a_file_that_grows_while_it_is_read_is_refused_at_the_size_limit() {
    let scratch = Scratch::new();
    let path = scratch.file("a.bin", &[7; LIMIT_BYTES]);
    let mut reader = capped(&path);
    let mut first = [0; LIMIT_BYTES];

    reader.read_exact(&mut first).unwrap();
    OpenOptions::new()
        .append(true)
        .open(&path)
        .unwrap()
        .write_all(&[8])
        .unwrap();

    let refused = reader.read_to_end(&mut Vec::new()).unwrap_err();

    assert_eq!(refused.to_string(), TOO_LARGE);
}
