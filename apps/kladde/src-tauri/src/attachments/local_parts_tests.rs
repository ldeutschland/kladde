use super::{
    encrypted_files::{Local, keep_on_disk, local_in, stored_in},
    part_files,
    part_migration::move_asset,
    scratch::Scratch,
};

use kladde_crypto as c;
use kladde_protocol::encode;
use kladde_store::{NOTEBOOK, Note, Store};
use uuid::Uuid;

const STORE_KEY: [u8; 32] = [6; 32];
const CONTENT: usize = c::files::CHUNK + 10;
const EMPTY_DOC: [u8; 2] = [0, 0];

struct Device {
    dir: Scratch,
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
        data: EMPTY_DOC.to_vec(),
        rev: 0,
    }
}

fn device() -> Device {
    let dir = Scratch::new();
    let mut store = Store::open(&dir.path().join("notebook.db"), &STORE_KEY).unwrap();
    let (space, page) = (Uuid::new_v4(), Uuid::new_v4());

    store
        .save(
            &[note(space, space, NOTEBOOK), note(space, page, "page")],
            false,
        )
        .unwrap();

    Device {
        dir,
        store,
        space,
        page,
    }
}

fn local(doc: Uuid) -> Local {
    let key = c::key();

    Local {
        version: 1,
        id: Uuid::new_v4(),
        doc,
        key: *key,
        file: c::files::encrypt(&key, &[5; CONTENT]).unwrap(),
        uploaded: false,
    }
}

fn asset_key(space: Uuid, id: Uuid) -> String {
    format!("asset:{space}:{id}")
}

fn parts(d: &Device) -> std::path::PathBuf {
    d.dir.path().join("parts")
}

fn same(read: Option<Local>, kept: &Local) -> bool {
    read.is_some_and(|read| {
        read.doc == kept.doc && read.key == kept.key && read.file == kept.file && read.id == kept.id
    })
}

#[test]
fn a_part_on_disk_reads_back_with_its_key() {
    let mut d = device();
    let kept = local(d.page);

    part_files::write(&parts(&d), kept.id, &kept.file).unwrap();
    d.store
        .keep_part(d.space, d.page, kept.id, &kept.key)
        .unwrap();

    assert!(same(
        local_in(&d.store, &parts(&d), d.space, kept.id).unwrap(),
        &kept
    ));
    assert!(stored_in(&d.store, &parts(&d), d.space, kept.id).unwrap());
}

#[test]
fn an_attachment_still_in_the_database_stays_readable() {
    let mut d = device();
    let kept = local(d.page);

    d.store
        .store_asset(d.space, d.page, kept.id, &encode(&kept).unwrap())
        .unwrap();

    assert!(same(
        local_in(&d.store, &parts(&d), d.space, kept.id).unwrap(),
        &kept
    ));
    assert!(stored_in(&d.store, &parts(&d), d.space, kept.id).unwrap());
}

#[test]
fn a_part_whose_file_is_gone_is_forgotten_so_it_can_be_fetched_again() {
    let mut d = device();
    let kept = local(d.page);

    d.store
        .keep_part(d.space, d.page, kept.id, &kept.key)
        .unwrap();

    assert!(!stored_in(&d.store, &parts(&d), d.space, kept.id).unwrap());
    assert!(
        local_in(&d.store, &parts(&d), d.space, kept.id)
            .unwrap()
            .is_none()
    );
    assert!(!d.store.has_part(d.space, kept.id).unwrap());
}

#[test]
fn moving_an_attachment_to_disk_keeps_it_readable_and_empties_its_row() {
    let mut d = device();
    let kept = local(d.page);
    let key = asset_key(d.space, kept.id);

    let dir = parts(&d);

    d.store
        .store_asset(d.space, d.page, kept.id, &encode(&kept).unwrap())
        .unwrap();
    move_asset(&mut d.store, &dir, &key).unwrap();

    assert!(!d.store.has_state(&key).unwrap());
    assert!(d.store.has_part(d.space, kept.id).unwrap());
    assert!(part_files::exists(&parts(&d), kept.id));
    assert!(same(
        local_in(&d.store, &parts(&d), d.space, kept.id).unwrap(),
        &kept
    ));
}

#[test]
fn an_attachment_without_its_page_stays_where_it_is() {
    let mut d = device();
    let orphan = local(Uuid::new_v4());
    let key = asset_key(d.space, orphan.id);

    let dir = parts(&d);

    d.store.set_state(&key, &encode(&orphan).unwrap()).unwrap();
    move_asset(&mut d.store, &dir, &key).unwrap();

    assert!(d.store.has_state(&key).unwrap());
    assert!(!d.store.has_part(d.space, orphan.id).unwrap());
    assert!(!part_files::exists(&dir, orphan.id));
}

#[test]
fn damaged_or_mislabelled_rows_are_left_alone() {
    let mut d = device();
    let kept = local(d.page);
    let damaged = asset_key(d.space, Uuid::new_v4());
    let mislabelled = asset_key(d.space, Uuid::new_v4());

    d.store.set_state(&damaged, b"not an attachment").unwrap();
    d.store
        .set_state(&mislabelled, &encode(&kept).unwrap())
        .unwrap();

    let dir = parts(&d);

    for key in [&damaged, &mislabelled, &"asset:broken".to_string()] {
        move_asset(&mut d.store, &dir, key).unwrap();
    }

    assert!(d.store.has_state(&damaged).unwrap());
    assert!(d.store.has_state(&mislabelled).unwrap());
    assert!(d.store.all_parts().unwrap().is_empty());
}

#[test]
fn a_part_of_another_page_is_never_overwritten() {
    let mut d = device();
    let kept = local(d.page);
    let dir = parts(&d);
    let other = Uuid::new_v4();
    let mut intruder = local(other);

    d.store
        .save(&[note(d.space, other, "page")], false)
        .unwrap();
    keep_on_disk(&mut d.store, &dir, d.space, &kept).unwrap();
    intruder.id = kept.id;

    assert!(keep_on_disk(&mut d.store, &dir, d.space, &intruder).is_err());
    assert!(keep_on_disk(&mut d.store, &dir, Uuid::new_v4(), &kept).is_err());
    assert!(same(
        local_in(&d.store, &dir, d.space, kept.id).unwrap(),
        &kept
    ));
}

#[test]
fn a_part_moved_twice_by_its_own_page_stays_readable() {
    let mut d = device();
    let kept = local(d.page);
    let dir = parts(&d);

    keep_on_disk(&mut d.store, &dir, d.space, &kept).unwrap();
    keep_on_disk(&mut d.store, &dir, d.space, &kept).unwrap();

    assert!(same(
        local_in(&d.store, &dir, d.space, kept.id).unwrap(),
        &kept
    ));
}
