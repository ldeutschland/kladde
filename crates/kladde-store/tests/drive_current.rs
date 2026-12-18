use kladde_store::{
    DRIVE, Direction, FILE, FOLDER, JobState, Note, PART_BYTES, PINNED, PREFETCH, Store,
    TransferJob, Wanted,
};

use rusqlite::{Connection, OptionalExtension};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

use tempfile::TempDir;
use uuid::Uuid;
use yrs::{Any, Doc, Map, ReadTxn, StateVector, Transact};

const KEY: [u8; 32] = [7; 32];
const PART_KEY: [u8; 32] = [3; 32];
const HASH: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
const NOW_MS: i64 = 1_760_000_000_000;
const LATER: i64 = 1_760_000_600;
const DATABASE: &str = "notebook.db";
const PARTS_PER_FILE: u64 = 2;
const FILE_SIZE: u64 = PARTS_PER_FILE * PART_BYTES;
const REMEMBERED: &str = "SELECT complete FROM drive_current WHERE doc=?1";
const FORGET_THE_TABLE: &str = "DROP TRIGGER drive_current_changed; DROP TRIGGER drive_current_unmark; DROP TABLE drive_current;";

struct Drive {
    dir: TempDir,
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
        ("size".to_string(), Any::from(FILE_SIZE as f64)),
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

fn fresh_revision(doc: Uuid) -> Stored {
    Stored {
        doc,
        revision: Uuid::new_v4(),
        parts: (0..PARTS_PER_FILE).map(|_| Uuid::new_v4()).collect(),
    }
}

fn wanted(file: &Stored, priority: u8) -> Wanted {
    Wanted {
        doc: file.doc,
        revision: file.revision,
        priority,
        size: FILE_SIZE,
    }
}

fn opened(path: &Path) -> Store {
    Store::open(path, &KEY).unwrap()
}

impl Drive {
    fn open() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let mut store = opened(&dir.path().join(DATABASE));
        let space = Uuid::new_v4();

        store
            .save(&[note(space, space, DRIVE, None)], false)
            .unwrap();

        Self { dir, store, space }
    }

    fn path(&self) -> PathBuf {
        self.dir.path().join(DATABASE)
    }

    fn reopen(&mut self) {
        self.store = opened(&self.path());
    }

    fn raw(&self) -> Connection {
        let raw = Connection::open(self.path()).unwrap();

        raw.execute_batch(&format!("PRAGMA key=\"x'{}'\";", hex::encode(KEY)))
            .unwrap();

        raw
    }

    fn another_drive(&mut self) -> Uuid {
        let space = Uuid::new_v4();

        self.store
            .save(&[note(space, space, DRIVE, None)], false)
            .unwrap();

        space
    }

    fn folder(&mut self) -> Uuid {
        let id = Uuid::new_v4();

        self.store
            .save(&[note(self.space, id, FOLDER, None)], false)
            .unwrap();

        id
    }

    fn file_in(&mut self, space: Uuid, parent: Option<Uuid>) -> Stored {
        let stored = fresh_revision(Uuid::new_v4());
        let saved = Note {
            data: with_revision(stored.revision, &stored.parts),
            ..note(space, stored.doc, FILE, parent)
        };

        self.store.save(&[saved], false).unwrap();

        stored
    }

    fn file(&mut self, parent: Option<Uuid>) -> Stored {
        self.file_in(self.space, parent)
    }

    fn change(&mut self, doc: Uuid, edit: impl FnOnce(&mut Note)) {
        let mut stored = self.store.get(doc).unwrap().unwrap();

        edit(&mut stored);
        self.store.save(&[stored], false).unwrap();
    }

    fn revise(&mut self, file: &Stored) -> Stored {
        let newer = fresh_revision(file.doc);

        self.change(file.doc, |note| {
            note.data = with_revision(newer.revision, &newer.parts)
        });

        newer
    }

    fn rename(&mut self, file: &Stored) {
        self.change(file.doc, |note| note.title = "renamed".into());
    }

    fn trash(&mut self, file: &Stored, archived: bool) {
        self.change(file.doc, |note| note.archived = archived);
    }

    fn keep(&mut self, space: Uuid, file: &Stored) {
        for part in &file.parts {
            self.store
                .keep_part(space, file.doc, *part, &PART_KEY)
                .unwrap();
        }
    }

    fn keep_mine(&mut self, file: &Stored) {
        self.keep(self.space, file);
    }

    fn forget(&self, space: Uuid, part: Uuid) {
        self.store.forget_part(space, part).unwrap();
    }

    fn wanted(&self, everything: bool) -> Vec<Wanted> {
        let mut found = self.store.offline_plan(self.space, everything).unwrap();

        found.sort_by_key(|wanted| (wanted.priority, wanted.doc));

        found
    }

    fn remembered(&self, doc: Uuid) -> Option<bool> {
        self.raw()
            .query_row(REMEMBERED, [doc.to_string()], |r| r.get(0))
            .optional()
            .unwrap()
    }

    fn queue(&mut self) {
        let plan = self.store.offline_plan(self.space, true).unwrap();

        self.store.plan_downloads(self.space, &plan).unwrap();
    }

    fn download(&self, doc: Uuid) -> Option<TransferJob> {
        self.store
            .transfer_jobs()
            .unwrap()
            .into_iter()
            .find(|job| job.doc == doc && job.direction == Direction::Down)
    }
}

fn sorted(mut found: Vec<Wanted>) -> Vec<Wanted> {
    found.sort_by_key(|wanted| (wanted.priority, wanted.doc));

    found
}

#[test]
fn a_file_fully_on_this_device_is_skipped_until_it_loses_a_part() {
    let mut drive = Drive::open();
    let file = drive.file(None);

    assert_eq!(drive.wanted(true), vec![wanted(&file, PREFETCH)]);

    drive.keep_mine(&file);

    assert!(drive.wanted(true).is_empty());
    assert!(drive.wanted(true).is_empty());

    drive.forget(drive.space, file.parts[1]);

    assert_eq!(drive.wanted(true), vec![wanted(&file, PREFETCH)]);
}

#[test]
fn a_new_version_of_a_complete_file_is_wanted_until_its_own_parts_are_kept() {
    let mut drive = Drive::open();
    let file = drive.file(None);

    drive.keep_mine(&file);

    assert!(drive.wanted(true).is_empty());

    let newer = drive.revise(&file);

    assert_eq!(drive.wanted(true), vec![wanted(&newer, PREFETCH)]);

    drive.keep_mine(&newer);

    assert!(drive.wanted(true).is_empty());
}

#[test]
fn what_is_remembered_is_forgotten_when_the_file_changes_or_loses_a_part() {
    let mut drive = Drive::open();
    let (file, other) = (drive.file(None), drive.file(None));

    assert_eq!(drive.remembered(file.doc), None);

    drive.keep_mine(&file);
    drive.keep_mine(&other);

    assert!(drive.wanted(true).is_empty());
    assert_eq!(drive.remembered(file.doc), Some(true));

    drive.forget(drive.space, other.parts[0]);

    assert_eq!(drive.remembered(file.doc), Some(true));
    assert_eq!(drive.remembered(other.doc), Some(false));

    drive.rename(&file);

    assert_eq!(drive.remembered(file.doc), None);
    assert_eq!(drive.remembered(other.doc), Some(false));
    assert_eq!(drive.wanted(true), vec![wanted(&other, PREFETCH)]);
    assert_eq!(drive.remembered(file.doc), Some(true));
}

#[test]
fn a_trashed_file_is_not_wanted_until_it_is_restored() {
    let mut drive = Drive::open();
    let file = drive.file(None);

    drive.keep_mine(&file);

    assert!(drive.wanted(true).is_empty());

    drive.trash(&file, true);
    drive.forget(drive.space, file.parts[0]);
    drive.store.pin(drive.space, &[file.doc], true).unwrap();

    assert!(drive.wanted(true).is_empty());
    assert!(drive.wanted(false).is_empty());

    drive.trash(&file, false);

    assert_eq!(drive.wanted(false), vec![wanted(&file, PINNED)]);
}

#[test]
fn files_outside_the_pins_are_found_once_everything_is_wanted() {
    let mut drive = Drive::open();
    let folder = drive.folder();
    let pinned = drive.file(Some(folder));
    let loose = drive.file(None);
    let kept = drive.file(None);

    drive.keep_mine(&kept);
    drive.store.pin(drive.space, &[folder], true).unwrap();

    assert_eq!(drive.wanted(false), vec![wanted(&pinned, PINNED)]);
    assert_eq!(drive.remembered(loose.doc), None);
    assert_eq!(drive.remembered(kept.doc), None);
    assert_eq!(
        drive.wanted(true),
        sorted(vec![wanted(&pinned, PINNED), wanted(&loose, PREFETCH)])
    );
    assert_eq!(drive.remembered(kept.doc), Some(true));
}

#[test]
fn another_drive_is_neither_planned_nor_disturbed() {
    let mut drive = Drive::open();
    let other = drive.another_drive();
    let mine = drive.file(None);
    let theirs = drive.file_in(other, None);

    drive.keep(other, &theirs);

    assert_eq!(drive.wanted(true), vec![wanted(&mine, PREFETCH)]);
    assert!(drive.store.offline_plan(other, true).unwrap().is_empty());

    drive.queue();
    drive
        .store
        .plan_downloads(
            drive.space,
            &[wanted(&mine, PINNED), wanted(&theirs, PINNED)],
        )
        .unwrap();

    assert!(drive.download(theirs.doc).is_none());

    drive.forget(other, theirs.parts[0]);

    let their_plan = drive.store.offline_plan(other, true).unwrap();

    drive.store.plan_downloads(other, &their_plan).unwrap();

    assert!(drive.download(theirs.doc).is_some());

    drive.store.plan_downloads(other, &[]).unwrap();

    assert!(drive.download(theirs.doc).is_none());
    assert_eq!(drive.download(mine.doc).unwrap().priority, PINNED);
}

#[test]
fn the_download_queue_follows_parts_as_they_come_and_go() {
    let mut drive = Drive::open();
    let file = drive.file(None);

    drive.queue();

    assert_eq!(
        drive.download(file.doc).unwrap().revision,
        Some(file.revision)
    );

    drive.keep_mine(&file);
    drive.queue();

    assert!(drive.download(file.doc).is_none());

    drive.forget(drive.space, file.parts[0]);
    drive.queue();

    let back = drive.download(file.doc).unwrap();

    assert_eq!(back.state, JobState::Queued);
    assert_eq!(back.attempts, 0);
}

#[test]
fn a_replanned_download_keeps_its_attempts_unless_its_version_changes() {
    let mut drive = Drive::open();
    let file = drive.file(None);

    drive.queue();
    drive.store.defer_download(file.doc, LATER).unwrap();
    drive.queue();

    let unchanged = drive.download(file.doc).unwrap();

    assert_eq!((unchanged.priority, unchanged.attempts), (PREFETCH, 1));
    assert_eq!(unchanged.retry_at, LATER);

    drive.store.pin(drive.space, &[file.doc], true).unwrap();
    drive.queue();

    let pinned = drive.download(file.doc).unwrap();

    assert_eq!((pinned.priority, pinned.attempts), (PINNED, 1));
    assert_eq!(pinned.retry_at, LATER);

    let newer = drive.revise(&file);

    drive.queue();

    let revised = drive.download(file.doc).unwrap();

    assert_eq!(revised.revision, Some(newer.revision));
    assert_eq!((revised.attempts, revised.retry_at), (0, 0));
}

#[test]
fn an_older_database_gains_the_remembered_versions_and_their_triggers() {
    let mut drive = Drive::open();
    let file = drive.file(None);

    drive.keep_mine(&file);
    drive.raw().execute_batch(FORGET_THE_TABLE).unwrap();
    drive.reopen();

    assert!(drive.wanted(true).is_empty());
    assert_eq!(drive.remembered(file.doc), Some(true));

    drive.forget(drive.space, file.parts[0]);

    assert_eq!(drive.wanted(true), vec![wanted(&file, PREFETCH)]);
}
