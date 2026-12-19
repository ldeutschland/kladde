use super::{ShownDrive, catalog_of};
use kladde_store::{DRIVE, FILE, FOLDER, NOTEBOOK, Note, Store};
use serde_json::Value;
use std::{fs, path::PathBuf};
use uuid::Uuid;

const STORE_KEY: [u8; 32] = [4; 32];
const EMPTY_DOC: [u8; 2] = [0, 0];

struct Scratch {
    root: PathBuf,
    store: Store,
}

impl Scratch {
    fn open() -> Self {
        let root = std::env::temp_dir().join(format!("kladde-catalog-{}", Uuid::new_v4()));

        fs::create_dir_all(&root).unwrap();
        let store = Store::open(&root.join("notebook.db"), &STORE_KEY).unwrap();

        Self { root, store }
    }

    fn add(&mut self, space: Uuid, kind: &str, title: &str, parent: Option<Uuid>) -> Uuid {
        let id = Uuid::new_v4();
        let id = if kind == NOTEBOOK || kind == DRIVE {
            space
        } else {
            id
        };

        self.store
            .save(
                &[Note {
                    id,
                    space,
                    kind: kind.into(),
                    title: title.into(),
                    body: String::new(),
                    parent,
                    archived: false,
                    props: "{}".into(),
                    links: vec![],
                    data: EMPTY_DOC.to_vec(),
                    rev: 0,
                }],
                false,
            )
            .unwrap();

        id
    }

    fn catalog(&self, id: Option<Uuid>, off: bool) -> Value {
        let drive = ShownDrive { id, off };

        serde_json::from_slice(&catalog_of(&self.store, &drive).unwrap()).unwrap()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn titles(catalog: &Value) -> Vec<String> {
    let mut found: Vec<String> = catalog["places"]
        .as_array()
        .unwrap()
        .iter()
        .map(|place| place["title"].as_str().unwrap().to_string())
        .collect();

    found.sort();

    found
}

#[test]
fn the_catalog_lists_notebook_places_and_folders_of_the_shown_drive_only() {
    let mut scratch = Scratch::open();
    let (book, drive, stray) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());

    scratch.add(book, NOTEBOOK, "Arbeit", None);
    scratch.add(drive, DRIVE, "Drive", None);
    scratch.add(stray, DRIVE, "Drive", None);
    let project = scratch.add(book, "page", "Projekt", None);

    scratch.add(book, "page", "Notizen", Some(project));
    let reading = scratch.add(book, "database", "Lesestoff", None);

    scratch.add(book, "row", "Artikel", Some(reading));
    scratch.add(book, "chat", "Plaudern", None);
    let receipts = scratch.add(drive, FOLDER, "Belege", None);

    scratch.add(drive, FILE, "Rechnung.pdf", Some(receipts));
    scratch.add(stray, FOLDER, "Verirrt", None);

    let catalog = scratch.catalog(Some(drive), false);

    assert_eq!(
        titles(&catalog),
        ["Artikel", "Belege", "Lesestoff", "Notizen", "Projekt"]
    );
    assert_eq!(catalog["version"], 1);
    assert_eq!(catalog["spaces"][0]["title"], "Arbeit");
    assert_eq!(catalog["spaces"][1]["drive"], true);
    assert_eq!(catalog["spaces"].as_array().unwrap().len(), 2);

    let notes = catalog["places"]
        .as_array()
        .unwrap()
        .iter()
        .find(|place| place["title"] == "Notizen")
        .unwrap();

    assert_eq!(notes["parent"], project.to_string());
    assert_eq!(notes["space"], 0);
    assert_eq!(notes["kind"], "page");

    let switched_off = scratch.catalog(Some(drive), true);

    assert_eq!(
        titles(&switched_off),
        ["Artikel", "Lesestoff", "Notizen", "Projekt"]
    );
    assert_eq!(switched_off["driveOff"], true);
    assert_eq!(catalog["driveOff"], false);
    assert_eq!(
        scratch.catalog(None, false)["spaces"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn the_catalog_names_the_opened_notebook_and_keeps_titles_plain_and_short() {
    let mut scratch = Scratch::open();
    let (first, second) = (Uuid::new_v4(), Uuid::new_v4());

    scratch.add(first, NOTEBOOK, "Privat", None);
    scratch.add(second, NOTEBOOK, "Arbeit\u{7}", None);
    scratch.add(second, "page", &format!("Zeile\n{}", "x".repeat(400)), None);

    assert_eq!(scratch.catalog(None, false)["opened"], Value::Null);

    scratch
        .store
        .set_state("opened", second.as_bytes())
        .unwrap();
    let catalog = scratch.catalog(None, false);

    assert_eq!(catalog["opened"], 1);
    assert_eq!(catalog["spaces"][1]["title"], "Arbeit");

    let title = catalog["places"][0]["title"].as_str().unwrap();

    assert!(title.starts_with("Zeilexxx"));
    assert_eq!(title.chars().count(), 200);
}
