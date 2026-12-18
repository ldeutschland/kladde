use super::linked_in;

use kladde_store::{DRIVE, FILE, NOTEBOOK, Note, Store};
use std::path::PathBuf;
use uuid::Uuid;

const STORE_KEY: [u8; 32] = [8; 32];
const EMPTY_DOC: [u8; 2] = [0, 0];

fn note(space: Uuid, id: Uuid, kind: &str, links: Vec<Uuid>) -> Note {
    Note {
        id,
        space,
        kind: kind.into(),
        title: format!("{kind} title"),
        body: String::new(),
        parent: None,
        archived: false,
        props: "{}".into(),
        links,
        data: EMPTY_DOC.to_vec(),
        rev: 0,
    }
}

struct Device {
    root: PathBuf,
    store: Store,
}

impl Drop for Device {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn device() -> Device {
    let root = std::env::temp_dir().join(format!("kladde-links-{}", Uuid::new_v4()));

    std::fs::create_dir_all(&root).unwrap();
    let store = Store::open(&root.join("notebook.db"), &STORE_KEY).unwrap();

    Device { root, store }
}

#[test]
fn pages_linking_a_drive_file_are_listed_with_their_notebook() {
    let mut device = device();
    let (drive, file, notebook, page, other) = (
        Uuid::new_v4(),
        Uuid::new_v4(),
        Uuid::new_v4(),
        Uuid::new_v4(),
        Uuid::new_v4(),
    );
    let store = &mut device.store;

    store
        .save(&[note(drive, drive, DRIVE, vec![])], false)
        .unwrap();
    store
        .save(&[note(drive, file, FILE, vec![])], false)
        .unwrap();
    store
        .save(&[note(notebook, notebook, NOTEBOOK, vec![])], false)
        .unwrap();
    store
        .save(&[note(notebook, page, "page", vec![file])], false)
        .unwrap();
    store
        .save(&[note(notebook, other, "page", vec![])], false)
        .unwrap();

    let found = linked_in(store, drive, file).unwrap();

    assert_eq!(found.len(), 1);
    assert_eq!((found[0].id, found[0].space), (page, notebook));
    assert_eq!(found[0].title, "page title");
}

#[test]
fn only_drive_files_are_asked_about() {
    let mut device = device();
    let (notebook, page) = (Uuid::new_v4(), Uuid::new_v4());
    let store = &mut device.store;

    store
        .save(&[note(notebook, notebook, NOTEBOOK, vec![])], false)
        .unwrap();
    store
        .save(&[note(notebook, page, "page", vec![])], false)
        .unwrap();

    assert!(linked_in(store, notebook, page).is_err());
}
