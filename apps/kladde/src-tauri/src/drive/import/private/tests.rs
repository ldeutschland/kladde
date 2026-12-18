use super::{abandon, prepared_root, privately_picked};
use crate::drive::import::{Found, remember, source_of};

use std::{
    fs,
    os::unix::fs::{PermissionsExt, symlink},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use uuid::Uuid;

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("kladde-private-test-{}", Uuid::new_v4()));

        fs::create_dir_all(&dir).unwrap();

        Self(dir)
    }

    fn root(&self) -> PathBuf {
        prepared_root(&self.0.join("import")).unwrap()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn place(root: &Path, name: &str, bytes: &[u8]) -> PathBuf {
    let folder = root.join(Uuid::new_v4().to_string());

    fs::create_dir(&folder).unwrap();
    fs::write(folder.join(name), bytes).unwrap();

    folder.join(name)
}

fn shown(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn mode(path: &Path) -> u32 {
    fs::metadata(path).unwrap().permissions().mode() & 0o777
}

#[test]
fn the_private_folder_is_made_private_and_never_a_link() {
    let scratch = Scratch::new();
    let wide = scratch.0.join("wide");

    fs::create_dir(&wide).unwrap();
    fs::set_permissions(&wide, fs::Permissions::from_mode(0o755)).unwrap();

    assert_eq!(mode(&scratch.root()), 0o700);
    assert_eq!(mode(&prepared_root(&wide).unwrap()), 0o700);

    fs::write(scratch.0.join("plain"), b"x").unwrap();
    symlink(&wide, scratch.0.join("link")).unwrap();

    assert!(prepared_root(&scratch.0.join("plain")).is_err());
    assert!(prepared_root(&scratch.0.join("link")).is_err());
}

#[test]
fn a_reported_copy_inside_its_own_folder_is_taken() {
    let scratch = Scratch::new();
    let root = scratch.root();
    let path = place(&root, "Urlaub.mov", b"film");
    let found = privately_picked(&root, &[shown(&path), shown(&path)]);

    assert_eq!(found.len(), 1);
    assert_eq!(found[0].name, "Urlaub.mov");
    assert!(found[0].source.private);
    assert_eq!(found[0].source.size, 4);
    assert!(found[0].folders.is_empty());
}

#[test]
fn reports_outside_the_private_folder_are_ignored_and_left_alone() {
    let scratch = Scratch::new();
    let root = scratch.root();
    let outside = scratch.0.join("elsewhere/one");

    fs::create_dir_all(&outside).unwrap();
    fs::write(outside.join("secret.txt"), b"x").unwrap();
    fs::write(root.join("loose.txt"), b"x").unwrap();

    let escaping = root.join("a/../../elsewhere/one/secret.txt");
    let reported = [
        shown(&outside.join("secret.txt")),
        shown(&escaping),
        shown(&root.join("loose.txt")),
        "relative/name.txt".to_string(),
        String::new(),
    ];

    assert!(privately_picked(&root, &reported).is_empty());
    assert!(outside.join("secret.txt").exists());
    assert!(root.join("loose.txt").exists());
}

#[test]
fn links_folders_and_junk_inside_the_private_folder_are_removed() {
    let scratch = Scratch::new();
    let root = scratch.root();
    let target = scratch.0.join("target.txt");
    let linked = place(&root, "real.txt", b"x");
    let junk = place(&root, ".DS_Store", b"x");
    let folder = root.join(Uuid::new_v4().to_string()).join("inner");

    fs::write(&target, b"x").unwrap();
    fs::remove_file(&linked).unwrap();
    symlink(&target, &linked).unwrap();
    fs::create_dir_all(&folder).unwrap();

    let reported = [shown(&linked), shown(&junk), shown(&folder)];

    assert!(privately_picked(&root, &reported).is_empty());
    assert!(!linked.parent().unwrap().exists());
    assert!(!junk.parent().unwrap().exists());
    assert!(!folder.parent().unwrap().exists());
    assert!(target.exists());
}

#[test]
fn abandoned_picks_are_deleted_at_once() {
    let scratch = Scratch::new();
    let root = scratch.root();
    let path = place(&root, "Scan.pdf", b"pdf");

    abandon(&root, &[shown(&path)]);

    assert!(!path.parent().unwrap().exists());
    assert!(root.exists());
}

#[test]
fn expired_private_picks_are_deleted_on_the_next_pick() {
    let scratch = Scratch::new();
    let root = scratch.root();
    let path = place(&root, "Foto.heic", b"bild");
    let meta = fs::symlink_metadata(&path).unwrap();
    let mut source = source_of(&path, &meta, true);

    source.picked = Instant::now()
        .checked_sub(Duration::from_secs(2 * 60 * 60))
        .unwrap();

    let stale = Found {
        source,
        name: "Foto.heic".into(),
        folders: Vec::new(),
        modified: 0,
    };

    remember(vec![stale], |_| String::new()).unwrap();
    remember(Vec::new(), |_| String::new()).unwrap();

    assert!(!path.exists());
}
