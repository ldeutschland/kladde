use kladde_store::{
    CachedPart, DRIVE, Derived, DerivedBlob, Error, FILE, FOLDER, NOTEBOOK, Note, PART_BYTES,
    PINNED, PREFETCH, Role, Store, Wanted,
};

use std::collections::HashMap;
use tempfile::TempDir;
use uuid::Uuid;
use yrs::{Any, Doc, Map, ReadTxn, StateVector, Transact};

const KEY: [u8; 32] = [6; 32];
const PART_KEY: [u8; 32] = [3; 32];
const HASH: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
const NOW_MS: i64 = 1_760_000_000_000;

struct Drive {
    _dir: TempDir,
    store: Store,
    space: Uuid,
}

struct Stored {
    doc: Uuid,
    revision: Uuid,
    parts: Vec<Uuid>,
}

fn state_of(doc: &Doc) -> Vec<u8> {
    doc.transact()
        .encode_state_as_update_v1(&StateVector::default())
}

fn note(space: Uuid, id: Uuid, kind: &str, parent: Option<Uuid>) -> Note {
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
        data: state_of(&Doc::new()),
        rev: 0,
    }
}

fn revision_entry(parts: &[Uuid]) -> Any {
    Any::from(HashMap::from([
        ("name".to_string(), Any::from("a.bin")),
        ("type".to_string(), Any::from("application/octet-stream")),
        (
            "size".to_string(),
            Any::from((parts.len() as u64 * PART_BYTES) as f64),
        ),
        (
            "parts".to_string(),
            Any::from(
                parts
                    .iter()
                    .map(|id| Any::from(id.to_string()))
                    .collect::<Vec<_>>(),
            ),
        ),
        (
            "sha256".to_string(),
            Any::from(vec![Any::from(HASH); parts.len()]),
        ),
        ("at".to_string(), Any::from(NOW_MS as f64)),
        ("modified".to_string(), Any::from(NOW_MS as f64)),
        ("base".to_string(), Any::Null),
    ]))
}

fn with_revision(revision: Uuid, parts: &[Uuid]) -> Vec<u8> {
    let doc = Doc::new();
    let files = doc.get_or_insert_map("files");

    files.insert(
        &mut doc.transact_mut(),
        revision.to_string(),
        revision_entry(parts),
    );

    state_of(&doc)
}

impl Drive {
    fn open() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(&dir.path().join("notebook.db"), &KEY).unwrap();
        let space = Uuid::new_v4();

        store
            .save(&[note(space, space, DRIVE, None)], false)
            .unwrap();

        Self {
            _dir: dir,
            store,
            space,
        }
    }

    fn folder(&mut self, parent: Option<Uuid>) -> Uuid {
        let id = Uuid::new_v4();

        self.store
            .save(&[note(self.space, id, FOLDER, parent)], false)
            .unwrap();

        id
    }

    fn file(&mut self, parent: Option<Uuid>) -> Stored {
        let (doc, revision) = (Uuid::new_v4(), Uuid::new_v4());
        let parts = vec![Uuid::new_v4(), Uuid::new_v4()];
        let stored = Note {
            data: with_revision(revision, &parts),
            ..note(self.space, doc, FILE, parent)
        };

        self.store.save(&[stored], false).unwrap();

        Stored {
            doc,
            revision,
            parts,
        }
    }

    fn trash(&mut self, ids: &[Uuid]) {
        for id in ids {
            let mut stored = self.store.get(*id).unwrap().unwrap();

            stored.archived = true;
            self.store.save(&[stored], false).unwrap();
        }
    }

    fn keep(&mut self, file: &Stored) {
        for part in &file.parts {
            self.store
                .keep_part(self.space, file.doc, *part, &PART_KEY)
                .unwrap();
        }
    }

    fn used_at(&self, part: Uuid) -> i64 {
        let cached = self.store.cached_parts(self.space).unwrap();

        cached.iter().find(|kept| kept.id == part).unwrap().used_at
    }

    fn sorted_pinned(&self) -> Vec<Uuid> {
        self.store.pinned_files(self.space).unwrap()
    }
}

fn sorted(mut ids: Vec<Uuid>) -> Vec<Uuid> {
    ids.sort();

    ids
}

#[test]
fn a_pinned_folder_pins_every_file_below_it() {
    let mut drive = Drive::open();
    let outer = drive.folder(None);
    let inner = drive.folder(Some(outer));
    let deep = drive.file(Some(inner));
    let near = drive.file(Some(outer));
    let elsewhere = drive.file(None);

    drive.store.pin(drive.space, &[outer], true).unwrap();

    assert_eq!(drive.sorted_pinned(), sorted(vec![deep.doc, near.doc]));
    assert_eq!(drive.store.direct_pins(drive.space).unwrap(), vec![outer]);
    assert!(drive.store.is_pinned(drive.space, deep.doc).unwrap());
    assert!(!drive.store.is_pinned(drive.space, elsewhere.doc).unwrap());
}

#[test]
fn a_single_file_can_be_pinned_and_unpinned() {
    let mut drive = Drive::open();
    let file = drive.file(None);

    drive.store.pin(drive.space, &[file.doc], true).unwrap();
    drive.store.pin(drive.space, &[file.doc], true).unwrap();

    assert_eq!(drive.sorted_pinned(), vec![file.doc]);

    drive.store.pin(drive.space, &[file.doc], false).unwrap();

    assert!(drive.sorted_pinned().is_empty());
    assert!(!drive.store.is_pinned(drive.space, file.doc).unwrap());
}

#[test]
fn trashed_items_are_not_pinned() {
    let mut drive = Drive::open();
    let outer = drive.folder(None);
    let inner = drive.folder(Some(outer));
    let trashed = drive.file(Some(inner));
    let kept = drive.file(Some(outer));

    drive.store.pin(drive.space, &[outer], true).unwrap();
    drive.trash(&[inner, trashed.doc]);

    assert_eq!(drive.sorted_pinned(), vec![kept.doc]);
    assert!(!drive.store.is_pinned(drive.space, trashed.doc).unwrap());
}

#[test]
fn only_drive_folders_and_files_can_be_pinned() {
    let mut drive = Drive::open();
    let file = drive.file(None);
    let (notebook, page) = (Uuid::new_v4(), Uuid::new_v4());

    drive
        .store
        .save(
            &[
                note(notebook, notebook, NOTEBOOK, None),
                note(notebook, page, "page", None),
            ],
            false,
        )
        .unwrap();

    let refused = [
        drive.store.pin(notebook, &[page], true),
        drive.store.pin(drive.space, &[page], true),
        drive.store.pin(drive.space, &[drive.space], true),
        drive.store.pin(drive.space, &[file.doc, page], true),
    ];

    assert!(refused.iter().all(|r| matches!(r, Err(Error::Invalid))));
    assert!(drive.sorted_pinned().is_empty());
}

#[test]
fn a_folder_cycle_ends_at_the_depth_limit() {
    let mut drive = Drive::open();
    let first = drive.folder(None);
    let second = drive.folder(Some(first));
    let file = drive.file(Some(second));
    let mut looped = drive.store.get(first).unwrap().unwrap();

    looped.parent = Some(second);
    drive.store.save(&[looped], false).unwrap();
    drive.store.pin(drive.space, &[first], true).unwrap();

    assert_eq!(drive.sorted_pinned(), vec![file.doc]);
    assert!(drive.store.is_pinned(drive.space, file.doc).unwrap());
}

#[test]
fn pins_go_with_their_space() {
    let mut drive = Drive::open();
    let file = drive.file(None);

    drive.store.pin(drive.space, &[file.doc], true).unwrap();
    drive.store.delete_space(drive.space).unwrap();

    assert!(drive.store.direct_pins(drive.space).unwrap().is_empty());
}

#[test]
fn the_current_revision_lists_its_parts() {
    let mut drive = Drive::open();
    let file = drive.file(None);
    let folder = drive.folder(None);
    let current = drive
        .store
        .current_revision(drive.space, file.doc)
        .unwrap()
        .unwrap();

    assert_eq!(current.id, file.revision);
    assert_eq!(current.parts, file.parts);
    assert!(
        drive
            .store
            .current_revision(drive.space, folder)
            .unwrap()
            .is_none()
    );
    assert!(
        drive
            .store
            .current_revision(Uuid::new_v4(), file.doc)
            .unwrap()
            .is_none()
    );
}

#[test]
fn drive_file_ids_leave_out_trashed_files() {
    let mut drive = Drive::open();
    let kept = drive.file(None);
    let trashed = drive.file(None);

    drive.trash(&[trashed.doc]);

    assert_eq!(
        drive.store.drive_file_ids(drive.space).unwrap(),
        vec![kept.doc]
    );
}

#[test]
fn cached_parts_are_ordered_by_last_use() {
    let mut drive = Drive::open();
    let (old, recent) = (drive.file(None), drive.file(None));

    drive.keep(&recent);
    drive.keep(&old);

    let stamped = drive.store.cached_parts(drive.space).unwrap()[0].used_at;

    drive
        .store
        .touch_parts(&recent.parts, stamped + 300)
        .unwrap();
    drive.store.touch_parts(&old.parts, stamped + 100).unwrap();

    let cached: Vec<CachedPart> = drive.store.cached_parts(drive.space).unwrap();
    let order: Vec<Uuid> = cached.iter().map(|part| part.doc).collect();

    assert_eq!(order, vec![old.doc, old.doc, recent.doc, recent.doc]);
    assert!(cached.iter().all(|part| part.used_at > stamped));
}

#[test]
fn keeping_a_part_stamps_its_use_and_touching_is_throttled() {
    let mut drive = Drive::open();
    let file = drive.file(None);
    let part = file.parts[0];

    drive.keep(&file);

    let stamped = drive.used_at(part);

    assert!(stamped > NOW_MS / 1000);

    drive.store.touch_parts(&[part], stamped + 30).unwrap();
    assert_eq!(drive.used_at(part), stamped);

    drive.store.touch_parts(&[part], stamped + 61).unwrap();
    assert_eq!(drive.used_at(part), stamped + 61);
}

#[test]
fn derived_and_notebook_parts_are_never_cached_parts() {
    let mut drive = Drive::open();
    let file = drive.file(None);
    let card = Uuid::new_v4();
    let (notebook, page) = (Uuid::new_v4(), Uuid::new_v4());

    drive.keep(&file);
    drive
        .store
        .keep_part(drive.space, file.doc, card, &PART_KEY)
        .unwrap();
    drive
        .store
        .record_derived(
            drive.space,
            file.doc,
            &[Derived {
                of: file.revision,
                role: Role::Card,
                blob: DerivedBlob {
                    id: card,
                    hash: [0xab; 32],
                },
            }],
        )
        .unwrap();
    drive
        .store
        .save(
            &[
                note(notebook, notebook, NOTEBOOK, None),
                note(notebook, page, "page", None),
            ],
            false,
        )
        .unwrap();
    drive
        .store
        .keep_part(notebook, page, Uuid::new_v4(), &PART_KEY)
        .unwrap();

    let cached: Vec<Uuid> = drive
        .store
        .cached_parts(drive.space)
        .unwrap()
        .iter()
        .map(|part| part.id)
        .collect();

    assert_eq!(sorted(cached), sorted(file.parts.clone()));
    assert!(drive.store.cached_parts(notebook).unwrap().is_empty());
}

#[test]
fn an_older_database_gains_the_offline_tables() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("notebook.db");

    drop(Store::open(&path, &KEY).unwrap());

    let raw = rusqlite::Connection::open(&path).unwrap();

    raw.execute_batch(&format!(
        "PRAGMA key=\"x'{}'\"; DROP TABLE drive_pins; DROP TABLE transfer_jobs;
         ALTER TABLE local_parts DROP COLUMN used_at; PRAGMA user_version=9;",
        hex::encode(KEY)
    ))
    .unwrap();
    drop(raw);

    let mut store = Store::open(&path, &KEY).unwrap();
    let space = Uuid::new_v4();
    let doc = Uuid::new_v4();

    store
        .save(
            &[
                note(space, space, DRIVE, None),
                Note {
                    data: with_revision(Uuid::new_v4(), &[Uuid::new_v4()]),
                    ..note(space, doc, FILE, None)
                },
            ],
            false,
        )
        .unwrap();
    store.pin(space, &[doc], true).unwrap();
    store
        .keep_part(space, doc, Uuid::new_v4(), &PART_KEY)
        .unwrap();

    assert_eq!(store.pinned_files(space).unwrap(), vec![doc]);
    assert_eq!(store.cached_parts(space).unwrap().len(), 1);
}

#[test]
fn files_below_a_folder_are_found_once() {
    let mut drive = Drive::open();
    let outer = drive.folder(None);
    let inner = drive.folder(Some(outer));
    let deep = drive.file(Some(inner));
    let near = drive.file(Some(outer));
    let trashed = drive.file(Some(outer));
    let elsewhere = drive.file(None);

    drive.trash(&[trashed.doc]);

    let below = drive
        .store
        .files_below(drive.space, &[outer, inner, elsewhere.doc])
        .unwrap();

    assert_eq!(below, sorted(vec![deep.doc, near.doc, elsewhere.doc]));
    assert!(
        drive
            .store
            .files_below(Uuid::new_v4(), &[outer])
            .unwrap()
            .is_empty()
    );
}

#[test]
fn the_offline_plan_wants_files_with_missing_parts() {
    let mut drive = Drive::open();
    let folder = drive.folder(None);
    let pinned = drive.file(Some(folder));
    let stored = drive.file(Some(folder));
    let other = drive.file(None);

    drive.keep(&stored);
    drive.store.pin(drive.space, &[folder], true).unwrap();

    let marked = drive.store.offline_plan(drive.space, false).unwrap();
    let mut everything = drive.store.offline_plan(drive.space, true).unwrap();

    everything.sort_by_key(|wanted| wanted.priority);

    let size = 2 * PART_BYTES;

    assert_eq!(
        marked,
        vec![Wanted {
            doc: pinned.doc,
            revision: pinned.revision,
            priority: PINNED,
            size,
        }]
    );
    assert_eq!(
        everything,
        vec![
            Wanted {
                doc: pinned.doc,
                revision: pinned.revision,
                priority: PINNED,
                size,
            },
            Wanted {
                doc: other.doc,
                revision: other.revision,
                priority: PREFETCH,
                size,
            },
        ]
    );
}
