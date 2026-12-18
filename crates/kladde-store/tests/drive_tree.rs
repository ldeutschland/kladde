use kladde_store::{DRIVE, DriveEntry, FILE, FOLDER, Note, Store};
use std::collections::HashMap;
use tempfile::TempDir;
use uuid::Uuid;
use yrs::{Any, Doc, Map, ReadTxn, StateVector, Transact};

const KEY: [u8; 32] = [9; 32];
const HASH: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
const NOW_MS: i64 = 1_760_000_000_000;
const SIZE: u64 = 4096;

struct Drive {
    _dir: TempDir,
    store: Store,
    space: Uuid,
}

fn state_of(doc: &Doc) -> Vec<u8> {
    doc.transact()
        .encode_state_as_update_v1(&StateVector::default())
}

fn note(space: Uuid, id: Uuid, kind: &str, title: &str, parent: Option<Uuid>) -> Note {
    Note {
        id,
        space,
        kind: kind.into(),
        title: title.into(),
        body: String::new(),
        parent,
        archived: false,
        props: "{}".into(),
        links: vec![],
        data: state_of(&Doc::new()),
        rev: 0,
    }
}

fn revision(name: &str) -> Any {
    Any::from(HashMap::from([
        ("name".to_string(), Any::from(name)),
        ("type".to_string(), Any::from("text/plain")),
        ("size".to_string(), Any::from(SIZE as f64)),
        (
            "parts".to_string(),
            Any::from(vec![Any::from(Uuid::new_v4().to_string())]),
        ),
        ("sha256".to_string(), Any::from(vec![Any::from(HASH)])),
        ("at".to_string(), Any::from(NOW_MS as f64)),
        ("modified".to_string(), Any::from(NOW_MS as f64)),
        ("base".to_string(), Any::Null),
    ]))
}

fn with_revision(id: Uuid, name: &str) -> Vec<u8> {
    let doc = Doc::new();
    let files = doc.get_or_insert_map("files");

    files.insert(&mut doc.transact_mut(), id.to_string(), revision(name));

    state_of(&doc)
}

impl Drive {
    fn open() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(&dir.path().join("notebook.db"), &KEY).unwrap();
        let space = Uuid::new_v4();

        store
            .save(&[note(space, space, DRIVE, "Drive", None)], false)
            .unwrap();

        Self {
            _dir: dir,
            store,
            space,
        }
    }

    fn folder(&mut self, name: &str, parent: Option<Uuid>) -> Uuid {
        let id = Uuid::new_v4();

        self.store
            .save(&[note(self.space, id, FOLDER, name, parent)], false)
            .unwrap();

        id
    }

    fn file(&mut self, name: &str, parent: Option<Uuid>) -> (Uuid, Uuid) {
        let (id, first) = (Uuid::new_v4(), Uuid::new_v4());
        let file = Note {
            data: with_revision(first, name),
            ..note(self.space, id, FILE, name, parent)
        };

        self.store.save(&[file], false).unwrap();

        (id, first)
    }

    fn trash(&mut self, id: Uuid) {
        let mut stored = self.store.get(id).unwrap().unwrap();

        stored.archived = true;
        self.store.save(&[stored], false).unwrap();
    }

    fn tree(&self) -> Vec<DriveEntry> {
        self.store.drive_tree(self.space).unwrap()
    }

    fn entry(&self, id: Uuid) -> Option<DriveEntry> {
        self.tree().into_iter().find(|entry| entry.id == id)
    }
}

#[test]
fn a_file_is_listed_with_its_current_revision() {
    let mut drive = Drive::open();
    let folder = drive.folder("Belege", None);
    let (file, revision) = drive.file("Rechnung.txt", Some(folder));
    let listed = drive.entry(file).unwrap();

    assert_eq!(
        listed,
        DriveEntry {
            id: file,
            folder: false,
            name: "Rechnung.txt".into(),
            parent: Some(folder),
            size: SIZE,
            modified: NOW_MS,
            revision: Some(revision),
        }
    );
}

#[test]
fn a_folder_is_listed_without_a_revision() {
    let mut drive = Drive::open();
    let folder = drive.folder("Belege", None);
    let listed = drive.entry(folder).unwrap();

    assert!(listed.folder);
    assert_eq!(listed.name, "Belege");
    assert_eq!(listed.revision, None);
    assert_eq!(listed.size, 0);
}

#[test]
fn trashed_items_are_left_out() {
    let mut drive = Drive::open();
    let folder = drive.folder("Alt", None);
    let (file, _) = drive.file("weg.txt", None);

    drive.trash(folder);
    drive.trash(file);

    assert!(drive.tree().is_empty());
}

#[test]
fn a_file_without_content_is_left_out() {
    let mut drive = Drive::open();
    let id = Uuid::new_v4();
    let empty = note(drive.space, id, FILE, "leer.txt", None);

    drive.store.save(&[empty], false).unwrap();

    assert_eq!(drive.entry(id), None);
}

#[test]
fn another_drive_stays_out_of_the_tree() {
    let mut first = Drive::open();
    let other = Uuid::new_v4();

    first
        .store
        .save(&[note(other, other, DRIVE, "Drive", None)], false)
        .unwrap();
    first
        .store
        .save(&[note(other, Uuid::new_v4(), FOLDER, "Fremd", None)], false)
        .unwrap();
    first.folder("Eigen", None);

    let names: Vec<String> = first.tree().into_iter().map(|entry| entry.name).collect();

    assert_eq!(names, ["Eigen"]);
}

fn listing_with(folder: Uuid, updated: i64) -> Vec<u8> {
    let doc = Doc::new();
    let pages = doc.get_or_insert_map("pages");
    let page = Any::from(HashMap::from([
        ("parent".to_string(), Any::Null),
        ("archived".to_string(), Any::Null),
        ("updated".to_string(), Any::from(updated as f64)),
    ]));

    pages.insert(&mut doc.transact_mut(), folder.to_string(), page);

    state_of(&doc)
}

#[test]
fn a_folder_carries_the_time_it_was_last_placed() {
    let mut drive = Drive::open();
    let folder = drive.folder("Belege", None);
    let mut root = drive.store.get(drive.space).unwrap().unwrap();

    root.data = listing_with(folder, NOW_MS);
    drive.store.save(&[root], false).unwrap();

    assert_eq!(drive.entry(folder).unwrap().modified, NOW_MS);
}

#[test]
fn the_trash_lists_trashed_folders_and_files_only() {
    let mut drive = Drive::open();
    let kept = drive.folder("Bleibt", None);
    let gone = drive.folder("Alt", None);
    let (inside, _) = drive.file("drin.txt", Some(gone));

    drive.trash(gone);
    drive.trash(inside);

    let trashed: Vec<Uuid> = drive
        .store
        .drive_trash(drive.space)
        .unwrap()
        .into_iter()
        .map(|entry| entry.id)
        .collect();
    let live: Vec<Uuid> = drive.tree().into_iter().map(|entry| entry.id).collect();

    assert_eq!(trashed.len(), 2);
    assert!(trashed.contains(&gone) && trashed.contains(&inside));
    assert_eq!(live, [kept]);
}
