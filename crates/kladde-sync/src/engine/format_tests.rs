use super::doc_state_keys::DocKeys;
use super::pending_pushes::{envelope, prepare_push};
use super::relay_link::Link;
use super::{Local, local_error};
use crate::{Cursor, Error, Writing, account::Access};
use ed25519_dalek::SigningKey;
use kladde_crypto as c;
use kladde_protocol::compat;
use kladde_store::{DRIVE, NOTEBOOK, Note, Store};
use std::sync::Mutex;
use tempfile::TempDir;
use uuid::Uuid;
use yrs::{Doc, ReadTxn, StateVector, Transact};

const IDENTITY: [u8; 32] = [3; 32];
const DEVICE: [u8; 32] = [5; 32];
const STORE_KEY: [u8; 32] = [9; 32];

struct Device(Mutex<Store>);

impl Local for Device {
    fn with<T>(
        &self,
        work: impl FnOnce(&mut Store) -> Result<T, kladde_store::Error>,
    ) -> Result<T, Error> {
        let mut store = self.0.lock().map_err(|_| Error::Storage)?;

        work(&mut store).map_err(local_error)
    }
}

fn access(space: Uuid) -> Access {
    let identity = SigningKey::from_bytes(&IDENTITY);
    let device = SigningKey::from_bytes(&DEVICE);
    let account = Uuid::new_v4();
    let keys = crate::account::extend_keyset(&[], &identity.verifying_key().to_bytes()).unwrap();
    let cert = c::certify(
        &identity,
        account,
        Uuid::new_v4(),
        device.verifying_key().to_bytes(),
    )
    .unwrap();
    let mut access = Access {
        origin: String::new(),
        username: String::new(),
        token: String::new(),
        account,
        space,
        master: [1; 32],
        workspace: vec![],
        identity: identity.verifying_key().to_bytes(),
        device_key: device.to_bytes(),
        cert,
    };

    access.use_keyset(&keys).unwrap();

    access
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

fn device_with_root(kind: &str, agreed: u8) -> (Device, Access, TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let mut store = Store::open(&dir.path().join("notebook.db"), &STORE_KEY).unwrap();
    let space = Uuid::new_v4();
    let access = access(space);

    store.save(&[note(space, space, kind)], false).unwrap();
    store
        .set_state(&format!("relay:{}:format", access.account), &[agreed])
        .unwrap();

    (Device(Mutex::new(store)), access, dir)
}

fn writing(format: u8) -> Writing {
    Writing {
        checkpoints: false,
        format,
    }
}

#[test]
fn a_drive_is_written_in_the_drive_format_whatever_other_devices_read() {
    let (device, access, _dir) = device_with_root(DRIVE, compat::LEGACY_FORMAT);
    let relay = reqwest::Client::new();
    let link = Link::open(&device, &relay, &access).unwrap();

    assert_eq!(link.writing.format, compat::DRIVE_FORMAT);
}

#[test]
fn notebooks_stay_readable_for_older_apps_when_every_device_reads_more() {
    let (device, access, _dir) = device_with_root(NOTEBOOK, compat::FORMAT);
    let relay = reqwest::Client::new();
    let link = Link::open(&device, &relay, &access).unwrap();

    assert_eq!(link.writing.format, compat::NOTEBOOK_FORMAT);
}

#[test]
fn drive_items_are_never_pushed_in_an_older_format() {
    let (device, access, _dir) = device_with_root(DRIVE, compat::FORMAT);
    let file = Uuid::new_v4();

    device
        .with(|store| store.save(&[note(access.space, file, "file")], false))
        .unwrap();
    let keys = DocKeys::new(&access, file);
    let cursor = Cursor::default();
    let refused = prepare_push(
        &device,
        &access,
        &keys,
        &cursor,
        writing(compat::NOTEBOOK_FORMAT),
    );

    assert!(matches!(refused, Err(Error::Protocol(_))));

    let pending = prepare_push(
        &device,
        &access,
        &keys,
        &cursor,
        writing(compat::DRIVE_FORMAT),
    )
    .unwrap()
    .unwrap();

    assert_eq!(
        envelope(&pending.request).unwrap().header.version,
        compat::DRIVE_FORMAT
    );
}
