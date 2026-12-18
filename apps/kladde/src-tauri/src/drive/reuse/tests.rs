use super::{holds_in, reusable_in, valid_hash};

use crate::attachments::{encrypted_files::content_hash, part_files};
use kladde_crypto as c;
use kladde_store::{DRIVE, FILE, NOTEBOOK, Note, Store};
use std::path::PathBuf;
use uuid::Uuid;

const STORE_KEY: [u8; 32] = [3; 32];
const EMPTY_DOC: [u8; 2] = [0, 0];
const CONTENT: [u8; 1000] = [7; 1000];

struct Device {
    root: PathBuf,
    store: Store,
    space: Uuid,
}

fn note(space: Uuid, id: Uuid, kind: &str) -> Note {
    Note {
        id,
        space,
        kind: kind.into(),
        title: kind.into(),
        body: String::new(),
        parent: None,
        archived: false,
        props: "{}".into(),
        links: vec![],
        data: EMPTY_DOC.to_vec(),
        rev: 0,
    }
}

impl Device {
    fn open(root_kind: &str) -> Self {
        let root = std::env::temp_dir().join(format!("kladde-reuse-{}", Uuid::new_v4()));

        std::fs::create_dir_all(&root).unwrap();
        let mut store = Store::open(&root.join("notebook.db"), &STORE_KEY).unwrap();
        let space = Uuid::new_v4();

        store.save(&[note(space, space, root_kind)], false).unwrap();

        Self { root, store, space }
    }

    fn dir(&self) -> PathBuf {
        self.root.join("parts")
    }

    fn doc(&mut self, kind: &str) -> Uuid {
        let id = Uuid::new_v4();

        self.store
            .save(&[note(self.space, id, kind)], false)
            .unwrap();

        id
    }

    fn keep(&mut self, doc: Uuid) -> Uuid {
        let key = c::key();
        let part = Uuid::new_v4();
        let file = c::files::encrypt(&key, &CONTENT).unwrap();

        part_files::write(&self.dir(), part, &file).unwrap();
        self.store.keep_part(self.space, doc, part, &key).unwrap();

        part
    }
}

impl Drop for Device {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn hash() -> String {
    hex::encode(content_hash(&CONTENT))
}

#[test]
fn a_local_part_with_the_same_content_is_reused() {
    let mut device = Device::open(DRIVE);
    let doc = device.doc(FILE);
    let part = device.keep(doc);
    let reusable = reusable_in(
        &device.store,
        &device.dir(),
        (device.space, doc),
        part,
        &hash(),
    );

    assert_eq!(reusable, Ok(true));
}

#[test]
fn a_different_content_hash_is_not_reused() {
    let mut device = Device::open(DRIVE);
    let doc = device.doc(FILE);
    let part = device.keep(doc);
    let other = "f".repeat(64);

    assert!(!holds_in(
        &device.store,
        &device.dir(),
        (device.space, doc),
        part,
        &other
    ));
}

#[test]
fn a_part_of_another_file_or_drive_is_not_reused() {
    let mut device = Device::open(DRIVE);
    let (owner, other) = (device.doc(FILE), device.doc(FILE));
    let part = device.keep(owner);
    let dir = device.dir();

    assert!(!holds_in(
        &device.store,
        &dir,
        (device.space, other),
        part,
        &hash()
    ));
    assert!(!holds_in(
        &device.store,
        &dir,
        (Uuid::new_v4(), owner),
        part,
        &hash()
    ));
}

#[test]
fn a_missing_part_file_is_not_reused() {
    let mut device = Device::open(DRIVE);
    let doc = device.doc(FILE);
    let part = device.keep(doc);

    part_files::remove(&device.dir(), part);

    assert!(!holds_in(
        &device.store,
        &device.dir(),
        (device.space, doc),
        part,
        &hash()
    ));
}

#[test]
fn notebook_attachments_are_never_reused() {
    let mut device = Device::open(NOTEBOOK);
    let page = device.doc("page");
    let part = device.keep(page);
    let reusable = reusable_in(
        &device.store,
        &device.dir(),
        (device.space, page),
        part,
        &hash(),
    );

    assert_eq!(reusable, Ok(false));
}

#[test]
fn malformed_hashes_are_refused() {
    let mut device = Device::open(DRIVE);
    let doc = device.doc(FILE);
    let part = device.keep(doc);

    for hash in ["", "ABC", &"A".repeat(64), &"0".repeat(63), &"g".repeat(64)] {
        assert!(!valid_hash(hash));
        assert!(
            reusable_in(
                &device.store,
                &device.dir(),
                (device.space, doc),
                part,
                hash
            )
            .is_err()
        );
    }

    assert!(valid_hash(&"0a".repeat(32)));
}
