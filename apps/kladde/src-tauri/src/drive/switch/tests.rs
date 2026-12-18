use super::{Leaving, removed, switched_off};
use crate::{
    attachments::part_files,
    sync::{space_choices::EXCLUDED_MARK, stored_account::excluded_state},
};

use kladde_crypto::{files::encrypt, key};
use kladde_store::{DRIVE, FILE, Note, Store};
use std::{fs, path::PathBuf};
use uuid::Uuid;

const STORE_KEY: [u8; 32] = [3; 32];
const PART_KEY: [u8; 32] = [6; 32];
const SENT: &str = "sent:";
const SENT_MARK: &[u8] = &[1];
const EMPTY_DOC: [u8; 2] = [0, 0];
const PART_BYTES: &[u8] = b"Teil";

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

struct Device {
    root: PathBuf,
    parts: PathBuf,
    store: Store,
    drive: Uuid,
    file: Uuid,
    account: Uuid,
}

impl Device {
    fn synced() -> Self {
        let root = std::env::temp_dir().join(format!("kladde-switch-{}", Uuid::new_v4()));

        fs::create_dir_all(&root).unwrap();
        let mut store = Store::open(&root.join("notebook.db"), &STORE_KEY).unwrap();
        let (drive, file) = (Uuid::new_v4(), Uuid::new_v4());

        store
            .save(&[note(drive, drive, DRIVE), note(drive, file, FILE)], true)
            .unwrap();

        Self {
            parts: root.join("parts"),
            root,
            store,
            drive,
            file,
            account: Uuid::new_v4(),
        }
    }

    fn kept_part(&mut self) -> Uuid {
        let part = Uuid::new_v4();

        self.store
            .keep_part(self.drive, self.file, part, &PART_KEY)
            .unwrap();

        part
    }

    fn write_part(&self, part: Uuid) {
        let sealed = encrypt(&key(), PART_BYTES).unwrap();

        part_files::write(&self.parts, part, &sealed).unwrap();
    }

    fn leave(&mut self) -> Option<Vec<Uuid>> {
        let leaving = Leaving {
            drive: self.drive,
            account: self.account,
            sent: SENT.to_string(),
            dir: &self.parts,
        };

        removed(&mut self.store, &leaving).unwrap()
    }

    fn drive_is_here(&self) -> bool {
        self.store.get(self.drive).unwrap().is_some()
    }
}

impl Drop for Device {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[test]
fn the_drive_stays_while_a_part_stored_here_waits_for_its_upload() {
    let mut device = Device::synced();
    let part = device.kept_part();

    device.write_part(part);

    assert_eq!(device.leave(), None);
    assert!(device.drive_is_here());
    assert_eq!(switched_off(&device.store).unwrap(), None);

    device
        .store
        .set_state(&format!("{SENT}{part}"), SENT_MARK)
        .unwrap();

    assert_eq!(device.leave(), Some(vec![part]));
    assert!(!device.drive_is_here());
    assert_eq!(switched_off(&device.store).unwrap(), Some(device.drive));
    assert_eq!(
        device
            .store
            .state(&excluded_state(device.account, device.drive))
            .unwrap()
            .as_deref(),
        Some(EXCLUDED_MARK)
    );
}

#[test]
fn the_drive_stays_while_it_has_unsynced_changes() {
    let mut device = Device::synced();

    device
        .store
        .save(&[note(device.drive, Uuid::new_v4(), FILE)], false)
        .unwrap();

    assert_eq!(device.leave(), None);
    assert!(device.drive_is_here());
}

#[test]
fn a_kept_part_without_a_stored_copy_does_not_hold_the_drive_back() {
    let mut device = Device::synced();
    let part = device.kept_part();

    assert_eq!(device.leave(), Some(vec![part]));
    assert!(!device.drive_is_here());
}
