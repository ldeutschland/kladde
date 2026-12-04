use kladde_store::{DRIVE, Error, Incoming, NOTEBOOK, Note, Store};
use tempfile::TempDir;
use uuid::Uuid;
use yrs::{Doc, ReadTxn, StateVector, Transact};

const KEY: [u8; 32] = [7; 32];
const NOTEBOOK_ITEMS: [&str; 4] = ["page", "row", "database", "chat"];
const DRIVE_ITEMS: [&str; 2] = ["folder", "file"];

fn opened() -> (TempDir, Store) {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("notebook.db"), &KEY).unwrap();

    (dir, store)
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

fn root(store: &mut Store, kind: &str) -> Uuid {
    let space = Uuid::new_v4();

    store.save(&[note(space, space, kind)], false).unwrap();

    space
}

fn child(store: &mut Store, space: Uuid, kind: &str) -> Result<Uuid, Error> {
    let id = Uuid::new_v4();

    store.save(&[note(space, id, kind)], false).map(|()| id)
}

#[test]
fn a_drive_holds_only_folders_files_and_listings() {
    let (_dir, mut store) = opened();
    let drive = root(&mut store, DRIVE);

    for kind in DRIVE_ITEMS.into_iter().chain(["index"]) {
        assert!(child(&mut store, drive, kind).is_ok(), "{kind}");
    }

    for kind in NOTEBOOK_ITEMS {
        assert!(
            matches!(child(&mut store, drive, kind), Err(Error::Invalid)),
            "{kind}"
        );
    }
}

#[test]
fn a_notebook_refuses_drive_items() {
    let (_dir, mut store) = opened();
    let notebook = root(&mut store, NOTEBOOK);

    for kind in NOTEBOOK_ITEMS.into_iter().chain(["index"]) {
        assert!(child(&mut store, notebook, kind).is_ok(), "{kind}");
    }

    for kind in DRIVE_ITEMS {
        assert!(
            matches!(child(&mut store, notebook, kind), Err(Error::Invalid)),
            "{kind}"
        );
    }
}

#[test]
fn drive_items_need_their_drive_first() {
    let (_dir, mut store) = opened();
    let space = Uuid::new_v4();

    for kind in DRIVE_ITEMS {
        assert!(
            matches!(child(&mut store, space, kind), Err(Error::Invalid)),
            "{kind}"
        );
    }

    assert!(child(&mut store, space, "page").is_ok());
}

#[test]
fn a_drive_cannot_take_over_a_space_with_pages() {
    let (_dir, mut store) = opened();
    let space = Uuid::new_v4();

    child(&mut store, space, "page").unwrap();

    let taken = store.save(&[note(space, space, DRIVE)], false);

    assert!(matches!(taken, Err(Error::Invalid)));
    assert_eq!(store.root_kind(space).unwrap(), None);
}

#[test]
fn a_root_must_carry_the_id_of_its_space() {
    let (_dir, mut store) = opened();
    let space = Uuid::new_v4();
    let saved = store.save(&[note(space, Uuid::new_v4(), DRIVE)], false);

    assert!(matches!(saved, Err(Error::Invalid)));
}

#[test]
fn unknown_kinds_are_refused() {
    let (_dir, mut store) = opened();
    let drive = root(&mut store, DRIVE);

    assert!(matches!(
        child(&mut store, drive, "share"),
        Err(Error::Invalid)
    ));
}

#[test]
fn roots_list_drives_while_spaces_list_only_notebooks() {
    let (_dir, mut store) = opened();
    let notebook = root(&mut store, NOTEBOOK);
    let drive = root(&mut store, DRIVE);
    let roots: Vec<(Uuid, String)> = store
        .roots()
        .unwrap()
        .into_iter()
        .map(|(id, _, kind)| (id, kind))
        .collect();

    assert_eq!(
        roots,
        vec![(notebook, NOTEBOOK.into()), (drive, DRIVE.into())]
    );
    assert_eq!(
        store
            .spaces()
            .unwrap()
            .into_iter()
            .map(|(id, _)| id)
            .collect::<Vec<_>>(),
        vec![notebook]
    );
    assert_eq!(store.root_kind(drive).unwrap().as_deref(), Some(DRIVE));
}

#[test]
fn a_drive_root_is_never_erased_on_its_own() {
    let (_dir, mut store) = opened();
    let drive = root(&mut store, DRIVE);

    assert!(matches!(store.forget(drive), Err(Error::Invalid)));
    assert!(store.get(drive).unwrap().is_some());
}

#[test]
fn a_whole_drive_can_be_deleted() {
    let (_dir, mut store) = opened();
    let drive = root(&mut store, DRIVE);
    let folder = child(&mut store, drive, "folder").unwrap();
    let file = child(&mut store, drive, "file").unwrap();

    store.delete_space(drive).unwrap();

    for id in [drive, folder, file] {
        assert!(store.get(id).unwrap().is_none());
    }

    assert!(store.roots().unwrap().is_empty());
}

#[test]
fn drive_items_keep_no_page_history() {
    let (_dir, mut store) = opened();
    let drive = root(&mut store, DRIVE);
    let file = child(&mut store, drive, "file").unwrap();
    let mut changed = note(drive, file, "file");

    changed.rev = 1;
    changed.title = "renamed.pdf".into();
    store.save(&[changed], false).unwrap();

    assert!(store.versions(file).unwrap().is_empty());
}

#[test]
fn incoming_drive_roots_report_their_kind_and_title() {
    let space = Uuid::new_v4();
    let mut incoming = Incoming::default();
    let mut drive = note(space, space, DRIVE);

    drive.title = "Drive".into();
    incoming.add(drive).unwrap();

    assert_eq!(incoming.root(), Some((DRIVE.into(), "Drive".into())));
}

#[test]
fn a_synced_file_cannot_land_in_a_notebook() {
    let (_dir, mut store) = opened();
    let notebook = root(&mut store, NOTEBOOK);
    let id = Uuid::new_v4();
    let mut incoming = store.incoming(id).unwrap();

    incoming.add(note(notebook, id, "file")).unwrap();

    let merged = store.merge_all(incoming, "checkpoint", b"state");

    assert!(matches!(merged, Err(Error::Invalid)));
    assert!(store.get(id).unwrap().is_none());
}
