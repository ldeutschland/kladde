use kladde_store::{DRIVE, Error, FILE, FOLDER, NOTEBOOK, Note, Store};
use std::collections::HashMap;
use tempfile::TempDir;
use uuid::Uuid;
use yrs::{Any, Doc, Map, ReadTxn, StateVector, Transact};

const KEY: [u8; 32] = [7; 32];
const PART_KEY: [u8; 32] = [3; 32];

struct Drive {
    space: Uuid,
    shard: Uuid,
    folder: Uuid,
    file: Uuid,
    part: Uuid,
}

fn state(doc: &Doc) -> Vec<u8> {
    doc.transact()
        .encode_state_as_update_v1(&StateVector::default())
}

fn note(space: Uuid, id: Uuid, kind: &str, parent: Option<Uuid>, data: Vec<u8>) -> Note {
    Note {
        id,
        space,
        kind: kind.into(),
        title: kind.into(),
        body: String::new(),
        parent,
        archived: false,
        props: "{}".into(),
        links: vec![],
        data,
        rev: 0,
    }
}

fn bucket(id: Uuid) -> u8 {
    id.as_bytes()[0]
}

fn manifest(space: Uuid, shard: Uuid) -> Vec<u8> {
    let doc = Doc::new();
    let registry = doc.get_or_insert_map("index");
    let home = format!("{space}/{}", bucket(shard));

    registry.insert(&mut doc.transact_mut(), shard.to_string(), home);

    state(&doc)
}

fn listed(parent: Option<Uuid>) -> Any {
    Any::from(HashMap::from([
        (
            "parent".to_string(),
            parent.map_or(Any::Null, |id| Any::from(id.to_string())),
        ),
        ("archived".to_string(), Any::Null),
        ("updated".to_string(), Any::from(1_700_000_000_000.0)),
    ]))
}

fn shard(items: &[(Uuid, Option<Uuid>)]) -> Vec<u8> {
    let doc = Doc::new();
    let pages = doc.get_or_insert_map("pages");

    for (id, parent) in items {
        pages.insert(&mut doc.transact_mut(), id.to_string(), listed(*parent));
    }

    state(&doc)
}

fn empty() -> Vec<u8> {
    state(&Doc::new())
}

fn drive(store: &mut Store) -> Drive {
    let (space, shard_id) = (Uuid::new_v4(), Uuid::new_v4());
    let (folder, file, part) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
    let items = [(folder, None), (file, Some(folder))];

    store
        .save(
            &[
                note(space, space, DRIVE, None, manifest(space, shard_id)),
                note(space, shard_id, "index", Some(space), shard(&items)),
                note(space, folder, FOLDER, None, empty()),
                note(space, file, FILE, Some(folder), empty()),
            ],
            false,
        )
        .unwrap();
    store.keep_part(space, file, part, &PART_KEY).unwrap();

    Drive {
        space,
        shard: shard_id,
        folder,
        file,
        part,
    }
}

fn opened() -> (TempDir, Store) {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("notebook.db"), &KEY).unwrap();

    (dir, store)
}

fn registry_home(store: &Store, space: Uuid, shard: Uuid) -> Option<String> {
    let data = store.get(space).unwrap().unwrap().data;
    let doc = Doc::new();
    let registry = doc.get_or_insert_map("index");

    doc.transact_mut()
        .apply_update(yrs::Update::decode_complete_v1(&data).unwrap())
        .unwrap();

    registry
        .get(&doc.transact(), &shard.to_string())
        .map(|value| value.to_string(&doc.transact()))
}

#[test]
fn a_local_drive_moves_whole_into_the_account_drive() {
    let (_dir, mut store) = opened();
    let local = drive(&mut store);
    let account = drive(&mut store);
    let moved = store.adopt_drive(local.space, account.space).unwrap();

    assert_eq!(moved, vec![local.folder, local.file]);
    assert!(store.get(local.space).unwrap().is_none());

    for id in [local.shard, local.folder, local.file] {
        assert_eq!(store.get(id).unwrap().unwrap().space, account.space);
    }

    assert_eq!(
        store.get(local.shard).unwrap().unwrap().parent,
        Some(account.space)
    );
    assert_eq!(
        registry_home(&store, account.space, local.shard),
        Some(format!("{}/{}", account.space, bucket(local.shard)))
    );
    assert!(store.is_listed(account.space, local.folder).unwrap());
    assert_eq!(
        store.get(local.file).unwrap().unwrap().parent,
        Some(local.folder)
    );
}

#[test]
fn adopted_parts_keep_their_keys_and_wait_for_upload_in_the_account_drive() {
    let (_dir, mut store) = opened();
    let local = drive(&mut store);
    let account = drive(&mut store);

    store.adopt_drive(local.space, account.space).unwrap();

    assert!(store.part_key(account.space, local.part).unwrap().is_some());
    assert!(store.part_key(local.space, local.part).unwrap().is_none());
    assert!(
        store
            .parts_in(account.space)
            .unwrap()
            .contains_key(&local.part)
    );

    let waiting = store.outbox(account.space).unwrap();

    for id in [account.space, local.shard, local.folder, local.file] {
        assert!(waiting.contains(&id), "{id}");
    }
}

#[test]
fn only_a_drive_that_never_synced_can_be_adopted() {
    let (_dir, mut store) = opened();
    let local = drive(&mut store);
    let account = drive(&mut store);

    store
        .set_state(
            &format!("head:{}:{}:{}", Uuid::new_v4(), local.space, local.file),
            &[1],
        )
        .unwrap();

    assert!(matches!(
        store.adopt_drive(local.space, account.space),
        Err(Error::Invalid)
    ));
    assert!(store.get(local.space).unwrap().is_some());
}

#[test]
fn adoption_needs_two_different_drives() {
    let (_dir, mut store) = opened();
    let local = drive(&mut store);
    let notebook = Uuid::new_v4();

    store
        .save(&[note(notebook, notebook, NOTEBOOK, None, empty())], false)
        .unwrap();

    for (from, into) in [
        (local.space, local.space),
        (local.space, notebook),
        (notebook, local.space),
        (local.space, Uuid::new_v4()),
    ] {
        assert!(matches!(store.adopt_drive(from, into), Err(Error::Invalid)));
    }
}

#[test]
fn a_drive_with_attachments_still_in_the_database_waits_for_their_move() {
    let (_dir, mut store) = opened();
    let local = drive(&mut store);
    let account = drive(&mut store);

    store
        .store_asset(local.space, local.file, Uuid::new_v4(), &[1; 32])
        .unwrap();

    assert!(matches!(
        store.adopt_drive(local.space, account.space),
        Err(Error::Invalid)
    ));
}
