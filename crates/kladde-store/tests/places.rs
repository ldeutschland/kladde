use kladde_store::{DRIVE, FILE, FOLDER, NOTEBOOK, Note, Place, Store};
use tempfile::TempDir;
use uuid::Uuid;
use yrs::{Doc, ReadTxn, StateVector, Transact};

const KEY: [u8; 32] = [7; 32];

struct Spaces {
    _dir: TempDir,
    store: Store,
    book: Uuid,
    drive: Uuid,
}

fn empty_state() -> Vec<u8> {
    Doc::new()
        .transact()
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
        data: empty_state(),
        rev: 0,
    }
}

impl Spaces {
    fn open() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(&dir.path().join("notebook.db"), &KEY).unwrap();
        let (book, drive) = (Uuid::new_v4(), Uuid::new_v4());

        store
            .save(
                &[
                    note(book, book, NOTEBOOK, "Arbeit", None),
                    note(drive, drive, DRIVE, "Drive", None),
                ],
                false,
            )
            .unwrap();

        Self {
            _dir: dir,
            store,
            book,
            drive,
        }
    }

    fn add(&mut self, space: Uuid, kind: &str, title: &str, parent: Option<Uuid>) -> Uuid {
        let id = Uuid::new_v4();

        self.store
            .save(&[note(space, id, kind, title, parent)], false)
            .unwrap();

        id
    }

    fn archive(&mut self, space: Uuid, kind: &str, title: &str) {
        let mut trashed = note(space, Uuid::new_v4(), kind, title, None);

        trashed.archived = true;
        self.store.save(&[trashed], false).unwrap();
    }
}

fn titles(places: &[Place]) -> Vec<&str> {
    places.iter().map(|place| place.title.as_str()).collect()
}

#[test]
fn places_list_open_pages_databases_rows_and_folders_with_rows_last() {
    let mut spaces = Spaces::open();
    let (book, drive) = (spaces.book, spaces.drive);
    let row_owner = spaces.add(book, "database", "Lesestoff", None);

    spaces.add(book, "row", "Ein Artikel", Some(row_owner));
    let project = spaces.add(book, "page", "Projekt", None);

    spaces.add(book, "page", "Unterseite", Some(project));
    spaces.add(book, "chat", "Plaudern", None);
    spaces.archive(book, "page", "Papierkorb");
    let receipts = spaces.add(drive, FOLDER, "Belege", None);

    spaces.add(drive, FILE, "Rechnung.pdf", Some(receipts));

    let places = spaces.store.places(100).unwrap();
    let mut open: Vec<&str> = titles(&places)[..4].to_vec();

    open.sort();
    assert_eq!(open, ["Belege", "Lesestoff", "Projekt", "Unterseite"]);
    assert_eq!(titles(&places)[4], "Ein Artikel");
    assert_eq!(places.len(), 5);

    let child = places
        .iter()
        .find(|place| place.title == "Unterseite")
        .unwrap();

    assert_eq!((child.space, child.parent), (book, Some(project)));
    assert_eq!(child.kind, "page");
    assert!(child.edited > 0);
}

#[test]
fn places_stop_at_the_limit() {
    let mut spaces = Spaces::open();
    let book = spaces.book;

    for index in 0..5 {
        spaces.add(book, "page", &format!("Seite {index}"), None);
    }

    assert_eq!(spaces.store.places(3).unwrap().len(), 3);
    assert!(spaces.store.places(0).unwrap().is_empty());
}
