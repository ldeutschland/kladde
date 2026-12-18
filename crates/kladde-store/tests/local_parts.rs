use kladde_store::{Error, NOTEBOOK, Note, Store, snapshot_parts};
use std::path::Path;
use tempfile::TempDir;
use uuid::Uuid;
use yrs::{Doc, ReadTxn, StateVector, Transact};

const KEY: [u8; 32] = [7; 32];
const PART_KEY: [u8; 32] = [4; 32];
const OTHER_KEY: [u8; 32] = [5; 32];

struct Opened {
    dir: TempDir,
    store: Store,
    space: Uuid,
    page: Uuid,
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

fn path(dir: &TempDir) -> std::path::PathBuf {
    dir.path().join("notebook.db")
}

fn opened() -> Opened {
    let dir = tempfile::tempdir().unwrap();
    let mut store = Store::open(&path(&dir), &KEY).unwrap();
    let space = Uuid::new_v4();
    let page = Uuid::new_v4();

    store
        .save(
            &[note(space, space, NOTEBOOK), note(space, page, "page")],
            false,
        )
        .unwrap();

    Opened {
        dir,
        store,
        space,
        page,
    }
}

fn asset_key(space: Uuid, id: Uuid) -> String {
    format!("asset:{space}:{id}")
}

fn snapshot_of(dir: &TempDir, store: Store) -> std::path::PathBuf {
    let copy = dir.path().join("copy.db");

    drop(store);
    std::fs::copy(path(dir), &copy).unwrap();

    copy
}

fn parts_in_snapshot(path: &Path) -> Vec<Uuid> {
    snapshot_parts(path, &KEY).unwrap().into_iter().collect()
}

#[test]
fn a_kept_part_gives_back_its_page_and_key() {
    let mut o = opened();
    let part = Uuid::new_v4();

    o.store.keep_part(o.space, o.page, part, &PART_KEY).unwrap();
    let found = o.store.part_key(o.space, part).unwrap().unwrap();

    assert_eq!(found.doc, o.page);
    assert_eq!(*found.key, PART_KEY);
    assert!(o.store.has_part(o.space, part).unwrap());
    assert_eq!(
        o.store
            .parts_in(o.space)
            .unwrap()
            .into_iter()
            .collect::<Vec<_>>(),
        vec![(part, o.page)]
    );
    assert!(o.store.part_key(Uuid::new_v4(), part).unwrap().is_none());
}

#[test]
fn a_part_needs_its_page_in_the_same_notebook() {
    let mut o = opened();
    let missing = o
        .store
        .keep_part(o.space, Uuid::new_v4(), Uuid::new_v4(), &PART_KEY);
    let elsewhere = o
        .store
        .keep_part(Uuid::new_v4(), o.page, Uuid::new_v4(), &PART_KEY);

    assert!(matches!(missing, Err(Error::Invalid)));
    assert!(matches!(elsewhere, Err(Error::Invalid)));
}

#[test]
fn a_part_cannot_move_to_another_page() {
    let mut o = opened();
    let other = Uuid::new_v4();
    let part = Uuid::new_v4();

    o.store
        .save(&[note(o.space, other, "page")], false)
        .unwrap();
    o.store.keep_part(o.space, o.page, part, &PART_KEY).unwrap();

    let moved = o.store.keep_part(o.space, other, part, &OTHER_KEY);

    assert!(matches!(moved, Err(Error::Conflict)));
    assert_eq!(
        *o.store.part_key(o.space, part).unwrap().unwrap().key,
        PART_KEY
    );
}

#[test]
fn keeping_a_part_on_disk_drops_its_database_copy() {
    let mut o = opened();
    let part = Uuid::new_v4();

    o.store
        .store_asset(o.space, o.page, part, &[9; 64])
        .unwrap();
    o.store.keep_part(o.space, o.page, part, &PART_KEY).unwrap();

    assert!(!o.store.has_state(&asset_key(o.space, part)).unwrap());
    assert!(o.store.has_part(o.space, part).unwrap());
}

#[test]
fn erasing_a_page_forgets_the_keys_of_its_parts() {
    let mut o = opened();
    let part = Uuid::new_v4();
    let mut trashed = note(o.space, o.page, "page");

    o.store.keep_part(o.space, o.page, part, &PART_KEY).unwrap();
    trashed.rev = 1;
    trashed.archived = true;
    o.store.save(&[trashed], false).unwrap();
    o.store.forget(o.page).unwrap();

    assert!(o.store.part_key(o.space, part).unwrap().is_none());
    assert!(o.store.all_parts().unwrap().is_empty());
}

#[test]
fn deleting_a_notebook_forgets_the_keys_of_its_parts() {
    let mut o = opened();

    o.store
        .keep_part(o.space, o.page, Uuid::new_v4(), &PART_KEY)
        .unwrap();
    o.store.delete_space(o.space).unwrap();

    assert!(o.store.all_parts().unwrap().is_empty());
}

#[test]
fn a_forgotten_part_is_gone_only_from_its_notebook() {
    let mut o = opened();
    let part = Uuid::new_v4();

    o.store.keep_part(o.space, o.page, part, &PART_KEY).unwrap();
    o.store.forget_part(Uuid::new_v4(), part).unwrap();
    assert!(o.store.has_part(o.space, part).unwrap());
    o.store.forget_part(o.space, part).unwrap();
    assert!(!o.store.has_part(o.space, part).unwrap());
}

#[test]
fn a_snapshot_names_the_parts_it_relies_on() {
    let mut o = opened();
    let part = Uuid::new_v4();

    o.store.keep_part(o.space, o.page, part, &PART_KEY).unwrap();
    let copy = snapshot_of(&o.dir, o.store);

    assert_eq!(parts_in_snapshot(&copy), vec![part]);
}

#[test]
fn a_snapshot_from_before_parts_on_disk_relies_on_none() {
    let o = opened();
    let copy = snapshot_of(&o.dir, o.store);
    let raw = rusqlite::Connection::open(&copy).unwrap();

    raw.execute_batch(&format!(
        "PRAGMA key=\"x'{}'\"; DROP TABLE local_parts; PRAGMA user_version=7;",
        hex::encode(KEY)
    ))
    .unwrap();
    drop(raw);

    assert!(parts_in_snapshot(&copy).is_empty());
}

#[test]
fn a_part_may_be_kept_only_by_its_own_page() {
    let mut o = opened();
    let (other, part) = (Uuid::new_v4(), Uuid::new_v4());
    let elsewhere = Uuid::new_v4();

    o.store
        .save(&[note(o.space, other, "page")], false)
        .unwrap();
    assert!(o.store.may_keep_part(o.space, o.page, part).unwrap());
    o.store.keep_part(o.space, o.page, part, &PART_KEY).unwrap();

    assert!(o.store.may_keep_part(o.space, o.page, part).unwrap());
    assert!(!o.store.may_keep_part(o.space, other, part).unwrap());
    assert!(!o.store.may_keep_part(elsewhere, o.page, part).unwrap());
    assert!(
        !o.store
            .may_keep_part(o.space, Uuid::new_v4(), Uuid::new_v4())
            .unwrap()
    );
}

#[test]
fn a_part_still_in_the_database_belongs_to_its_page_too() {
    let mut o = opened();
    let (other, part) = (Uuid::new_v4(), Uuid::new_v4());

    o.store
        .save(&[note(o.space, other, "page")], false)
        .unwrap();
    o.store
        .store_asset(o.space, o.page, part, &[9; 64])
        .unwrap();

    assert!(o.store.may_keep_part(o.space, o.page, part).unwrap());
    assert!(!o.store.may_keep_part(o.space, other, part).unwrap());
}
