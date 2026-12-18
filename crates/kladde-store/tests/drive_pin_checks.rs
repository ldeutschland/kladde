use kladde_store::{DRIVE, FILE, FOLDER, Note, Store};
use std::collections::BTreeSet;
use tempfile::TempDir;
use uuid::Uuid;

const KEY: [u8; 32] = [4; 32];
const EMPTY_DOC: [u8; 2] = [0, 0];
const DEEPER_THAN_PINS_REACH: usize = 70;

struct Drive {
    _dir: TempDir,
    store: Store,
    space: Uuid,
    docs: Vec<Uuid>,
}

fn note(space: Uuid, id: Uuid, kind: &str, parent: Option<Uuid>, archived: bool) -> Note {
    Note {
        id,
        space,
        kind: kind.into(),
        title: kind.into(),
        body: String::new(),
        parent,
        archived,
        props: "{}".into(),
        links: vec![],
        data: EMPTY_DOC.to_vec(),
        rev: 0,
    }
}

impl Drive {
    fn open() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(&dir.path().join("notebook.db"), &KEY).unwrap();
        let space = Uuid::new_v4();

        store
            .save(&[note(space, space, DRIVE, None, false)], false)
            .unwrap();

        Self {
            _dir: dir,
            store,
            space,
            docs: Vec::new(),
        }
    }

    fn add(&mut self, kind: &str, parent: Option<Uuid>, archived: bool) -> Uuid {
        let id = Uuid::new_v4();

        self.store
            .save(&[note(self.space, id, kind, parent, archived)], false)
            .unwrap();
        self.docs.push(id);

        id
    }

    fn folder(&mut self, parent: Option<Uuid>) -> Uuid {
        self.add(FOLDER, parent, false)
    }

    fn file(&mut self, parent: Option<Uuid>) -> Uuid {
        self.add(FILE, parent, false)
    }

    fn pin(&mut self, docs: &[Uuid]) {
        self.store.pin(self.space, docs, true).unwrap();
    }

    fn trash(&mut self, id: Uuid) {
        let mut stored = self.store.get(id).unwrap().unwrap();

        stored.archived = true;
        self.store.save(&[stored], false).unwrap();
    }

    fn chain(&mut self, top: Uuid, depth: usize) -> Uuid {
        (0..depth).fold(top, |parent, _| self.folder(Some(parent)))
    }

    fn checked_docs(&self) -> Vec<Uuid> {
        let mut docs = self.docs.clone();

        docs.extend([self.space, Uuid::new_v4()]);

        docs
    }
}

fn mixed_drive() -> (Drive, BTreeSet<Uuid>) {
    let mut drive = Drive::open();
    let pinned = drive.folder(None);
    let trashed_folder = drive.folder(Some(pinned));
    let nested = drive.folder(Some(pinned));
    let kept = drive.file(Some(nested));
    let trashed_file = drive.file(Some(nested));
    let direct = drive.file(None);
    let pinned_then_trashed = drive.folder(None);
    let deep_top = drive.folder(None);
    let deepest = drive.chain(deep_top, DEEPER_THAN_PINS_REACH);
    let reachable = drive.chain(deep_top, 3);
    let near = drive.file(Some(reachable));
    let file_with_children = drive.file(None);
    let below_a_file = drive.file(Some(file_with_children));

    drive.file(Some(trashed_folder));
    drive.file(None);
    drive.file(Some(pinned_then_trashed));
    drive.file(Some(deepest));
    drive.pin(&[
        pinned,
        trashed_folder,
        direct,
        pinned_then_trashed,
        deep_top,
        file_with_children,
    ]);
    drive.trash(trashed_folder);
    drive.trash(trashed_file);
    drive.trash(pinned_then_trashed);

    let expected = [kept, direct, near, file_with_children, below_a_file];

    (drive, expected.into_iter().collect())
}

#[test]
fn a_single_pin_check_agrees_with_the_pinned_files() {
    let (drive, expected) = mixed_drive();
    let listed: BTreeSet<Uuid> = drive
        .store
        .pinned_files(drive.space)
        .unwrap()
        .into_iter()
        .collect();

    assert_eq!(listed, expected);

    for doc in drive.checked_docs() {
        let pinned = drive.store.is_pinned(drive.space, doc).unwrap();

        assert_eq!(pinned, listed.contains(&doc), "{doc}");
    }
}

#[test]
fn a_single_file_check_agrees_with_the_drive_files() {
    let (mut drive, _) = mixed_drive();
    let (other, foreign) = (Uuid::new_v4(), Uuid::new_v4());

    drive
        .store
        .save(
            &[
                note(other, other, DRIVE, None, false),
                note(other, foreign, FILE, None, false),
            ],
            false,
        )
        .unwrap();

    let listed: BTreeSet<Uuid> = drive
        .store
        .drive_file_ids(drive.space)
        .unwrap()
        .into_iter()
        .collect();

    assert!(!drive.store.has_drive_file(drive.space, foreign).unwrap());
    assert!(drive.store.has_drive_file(other, foreign).unwrap());

    for doc in drive.checked_docs() {
        let found = drive.store.has_drive_file(drive.space, doc).unwrap();

        assert_eq!(found, listed.contains(&doc), "{doc}");
    }
}
