use super::holds_unsent;
use crate::attachments::{part_files, uploads::sent_prefix};

use kladde_crypto::{files::encrypt, key};
use kladde_store::{NOTEBOOK, Note, Store};
use std::{fs, path::PathBuf};
use uuid::Uuid;

const STORE_KEY: [u8; 32] = [4; 32];
const PART_KEY: [u8; 32] = [6; 32];
const EMPTY_DOC: [u8; 2] = [0, 0];

struct Device {
    root: PathBuf,
    store: Store,
    space: Uuid,
    page: Uuid,
    account: Uuid,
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

impl Device {
    fn synced() -> Self {
        let root = std::env::temp_dir().join(format!("kladde-choices-{}", Uuid::new_v4()));

        fs::create_dir_all(&root).unwrap();
        let mut store = Store::open(&root.join("notebook.db"), &STORE_KEY).unwrap();
        let (space, page) = (Uuid::new_v4(), Uuid::new_v4());

        store
            .save(
                &[note(space, space, NOTEBOOK), note(space, page, "page")],
                true,
            )
            .unwrap();

        Self {
            root,
            store,
            space,
            page,
            account: Uuid::new_v4(),
        }
    }

    fn attach_file(&mut self) -> Uuid {
        let part = Uuid::new_v4();
        let sealed = encrypt(&key(), b"Anhang").unwrap();

        self.store
            .keep_part(self.space, self.page, part, &PART_KEY)
            .unwrap();
        part_files::write(&self.root.join("parts"), part, &sealed).unwrap();

        part
    }

    fn holds_unsent(&self) -> bool {
        let parts = self.root.join("parts");

        holds_unsent(&self.store, &parts, self.account, self.space).unwrap()
    }
}

impl Drop for Device {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[test]
fn a_notebook_counts_as_unsent_until_its_files_are_uploaded() {
    let mut device = Device::synced();

    assert!(!device.holds_unsent());
    let part = device.attach_file();

    assert!(device.holds_unsent());
    let sent = format!("{}{part}", sent_prefix(device.account, device.space));

    device.store.set_state(&sent, &[1]).unwrap();
    assert!(!device.holds_unsent());
}

#[test]
fn a_notebook_with_a_page_that_was_not_sent_counts_as_unsent() {
    let mut device = Device::synced();
    let added = note(device.space, Uuid::new_v4(), "page");

    device.store.save(&[added], false).unwrap();
    assert!(device.holds_unsent());
}
