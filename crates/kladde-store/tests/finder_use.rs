use kladde_store::{DRIVE, FILE, FOLDER, NOTEBOOK, Note, Store};
use tempfile::TempDir;
use uuid::Uuid;
use yrs::{Doc, ReadTxn, StateVector, Transact};

const KEY: [u8; 32] = [5; 32];
const SENT: &str = "sent:";
const LIMIT: u32 = 10;
const PART_KEY: [u8; 32] = [7; 32];

struct Drive {
    _dir: TempDir,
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
        data: Doc::new()
            .transact()
            .encode_state_as_update_v1(&StateVector::default()),
        rev: 0,
    }
}

impl Drive {
    fn open() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(&dir.path().join("notebook.db"), &KEY).unwrap();
        let space = Uuid::new_v4();

        store.save(&[note(space, space, DRIVE)], false).unwrap();

        Self {
            _dir: dir,
            store,
            space,
        }
    }

    fn add(&mut self, kind: &str) -> Uuid {
        let id = Uuid::new_v4();

        self.store
            .save(&[note(self.space, id, kind)], false)
            .unwrap();

        id
    }

    fn idle(&self, before: i64) -> Vec<Uuid> {
        self.store.finder_idle(self.space, before, LIMIT).unwrap()
    }
}

#[test]
fn a_used_file_is_idle_only_after_its_time() {
    let mut drive = Drive::open();
    let file = drive.add(FILE);

    drive.store.note_finder_use(drive.space, file, 100).unwrap();

    assert!(drive.idle(100).is_empty());
    assert_eq!(drive.idle(101), [file]);
}

#[test]
fn a_later_use_counts_and_an_earlier_one_does_not_reset_it() {
    let mut drive = Drive::open();
    let file = drive.add(FILE);

    drive.store.note_finder_use(drive.space, file, 100).unwrap();
    drive.store.note_finder_use(drive.space, file, 300).unwrap();
    drive.store.note_finder_use(drive.space, file, 200).unwrap();

    assert!(drive.idle(300).is_empty());
    assert_eq!(drive.idle(301), [file]);
}

#[test]
fn the_longest_unused_files_come_first() {
    let mut drive = Drive::open();
    let (recent, old) = (drive.add(FILE), drive.add(FILE));

    drive
        .store
        .note_finder_use(drive.space, recent, 200)
        .unwrap();
    drive.store.note_finder_use(drive.space, old, 100).unwrap();

    assert_eq!(drive.idle(1000), [old, recent]);
}

#[test]
fn only_files_of_this_drive_are_remembered() {
    let mut drive = Drive::open();
    let folder = drive.add(FOLDER);
    let book = Uuid::new_v4();
    let page = Uuid::new_v4();

    drive
        .store
        .save(&[note(book, book, NOTEBOOK)], false)
        .unwrap();
    drive
        .store
        .save(&[note(book, page, "page")], false)
        .unwrap();
    drive.store.note_finder_use(drive.space, folder, 1).unwrap();
    drive.store.note_finder_use(book, page, 1).unwrap();
    drive.store.note_finder_use(drive.space, page, 1).unwrap();

    assert!(drive.idle(1000).is_empty());
    assert!(
        drive
            .store
            .finder_idle(book, 1000, LIMIT)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn a_forgotten_file_is_no_longer_idle() {
    let mut drive = Drive::open();
    let file = drive.add(FILE);

    drive.store.note_finder_use(drive.space, file, 100).unwrap();
    drive.store.forget_finder_use(file).unwrap();

    assert!(drive.idle(1000).is_empty());
}

#[test]
fn a_file_waits_for_upload_until_every_part_is_marked() {
    let mut drive = Drive::open();
    let (waiting, sent) = (drive.add(FILE), drive.add(FILE));
    let (first, second) = (Uuid::new_v4(), Uuid::new_v4());

    drive
        .store
        .keep_part(drive.space, waiting, first, &PART_KEY)
        .unwrap();
    drive
        .store
        .keep_part(drive.space, sent, second, &PART_KEY)
        .unwrap();
    drive
        .store
        .set_state(&format!("{SENT}{second}"), &[1])
        .unwrap();
    let unsent = drive.store.unsent_files(drive.space, SENT).unwrap();

    assert_eq!(unsent.into_iter().collect::<Vec<_>>(), [waiting]);
}
