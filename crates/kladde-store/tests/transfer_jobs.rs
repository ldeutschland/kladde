use kladde_store::{
    DRIVE, Direction, Error, FILE, FOLDER, JobState, NOTEBOOK, Note, PINNED, PREFETCH, Store,
    TransferJob, Wanted,
};

use std::collections::BTreeSet;
use tempfile::TempDir;
use uuid::Uuid;
use yrs::{Doc, ReadTxn, StateVector, Transact};

const KEY: [u8; 32] = [8; 32];
const NOW: i64 = 1_760_000_000;
const SMALL: u64 = 1024;
const LARGE: u64 = 64 * 1024 * 1024;

struct Drive {
    _dir: TempDir,
    store: Store,
    space: Uuid,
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

impl Drive {
    fn open() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(&dir.path().join("notebook.db"), &KEY).unwrap();
        let space = Uuid::new_v4();

        store.save(&[note(space, space, DRIVE)], false).unwrap();

        Self {
            _dir: dir,
            store,
            space,
        }
    }

    fn add(&mut self, kind: &str) -> Uuid {
        let id = Uuid::new_v4();

        self.store
            .save(&[note(self.space, id, kind)], false)
            .unwrap();

        id
    }

    fn plan(&mut self, wanted: &[(Uuid, Uuid, u8)]) {
        let wanted: Vec<Wanted> = wanted
            .iter()
            .map(|&(doc, revision, priority)| Wanted {
                doc,
                revision,
                priority,
                size: SMALL,
            })
            .collect();

        self.store.plan_downloads(self.space, &wanted).unwrap();
    }

    fn next(&self, now: i64) -> Vec<Uuid> {
        self.store
            .next_downloads(now, 10, &BTreeSet::new(), u64::MAX)
            .unwrap()
            .iter()
            .map(|job| job.doc)
            .collect()
    }

    fn job(&self, doc: Uuid, direction: Direction) -> Option<TransferJob> {
        self.store
            .transfer_jobs()
            .unwrap()
            .into_iter()
            .find(|job| job.doc == doc && job.direction == direction)
    }
}

#[test]
fn downloads_follow_the_latest_plan() {
    let mut drive = Drive::open();
    let (first, second) = (drive.add(FILE), drive.add(FILE));
    let revision = Uuid::new_v4();

    drive.plan(&[(first, revision, PREFETCH), (second, revision, PINNED)]);

    assert_eq!(drive.next(NOW), vec![second, first]);

    drive.plan(&[(first, revision, PINNED)]);

    assert_eq!(drive.next(NOW), vec![first]);
    assert_eq!(drive.job(first, Direction::Down).unwrap().priority, PINNED);
    assert!(drive.job(second, Direction::Down).is_none());
}

#[test]
fn busy_downloads_are_skipped() {
    let mut drive = Drive::open();
    let (first, second) = (drive.add(FILE), drive.add(FILE));
    let revision = Uuid::new_v4();

    drive.plan(&[(first, revision, PINNED), (second, revision, PINNED)]);

    let busy = BTreeSet::from([first]);
    let next = drive.store.next_downloads(NOW, 1, &busy, u64::MAX).unwrap();

    assert_eq!(next.len(), 1);
    assert_eq!(next[0].doc, second);
    assert_eq!(next[0].space, drive.space);
    assert_eq!(next[0].revision, Some(revision));
}

#[test]
fn a_cancelled_download_stays_cancelled_for_its_revision() {
    let mut drive = Drive::open();
    let file = drive.add(FILE);
    let (old, new) = (Uuid::new_v4(), Uuid::new_v4());

    drive.plan(&[(file, old, PINNED)]);
    assert!(drive.store.cancel_download(file).unwrap());
    drive.plan(&[(file, old, PINNED)]);

    assert!(drive.next(NOW).is_empty());
    assert!(drive.job(file, Direction::Down).is_none());

    drive.plan(&[(file, new, PINNED)]);

    assert_eq!(drive.next(NOW), vec![file]);

    drive.store.cancel_download(file).unwrap();
    drive.store.clear_cancelled(&[file]).unwrap();
    drive.plan(&[(file, new, PINNED)]);

    assert_eq!(drive.next(NOW), vec![file]);
}

#[test]
fn cancelling_all_downloads_names_each_one_once() {
    let mut drive = Drive::open();
    let (queued, paused, failed) = (drive.add(FILE), drive.add(FILE), drive.add(FILE));
    let revision = Uuid::new_v4();

    drive.plan(&[
        (queued, revision, PINNED),
        (paused, revision, PREFETCH),
        (failed, revision, PINNED),
    ]);
    drive.store.pause_transfer(paused, Direction::Down).unwrap();
    drive
        .store
        .fail_transfer(failed, Direction::Down, "refused")
        .unwrap();

    let mut cancelled = drive.store.cancel_downloads().unwrap();

    cancelled.sort();

    let mut expected = vec![queued, paused, failed];

    expected.sort();

    assert_eq!(cancelled, expected);
    assert!(drive.next(NOW).is_empty());
    assert!(drive.store.transfer_jobs().unwrap().is_empty());
    assert!(drive.store.cancel_downloads().unwrap().is_empty());

    drive.plan(&[(queued, revision, PINNED)]);

    assert!(drive.next(NOW).is_empty());
}

#[test]
fn paused_and_failed_downloads_wait_for_the_user() {
    let mut drive = Drive::open();
    let file = drive.add(FILE);
    let revision = Uuid::new_v4();

    drive.plan(&[(file, revision, PINNED)]);
    assert!(drive.store.pause_transfer(file, Direction::Down).unwrap());
    drive.plan(&[(file, Uuid::new_v4(), PINNED)]);

    assert!(drive.next(NOW).is_empty());
    assert_eq!(
        drive.job(file, Direction::Down).unwrap().state,
        JobState::Paused
    );

    assert!(drive.store.resume_transfer(file, Direction::Down).unwrap());
    drive
        .store
        .fail_transfer(file, Direction::Down, "Download denied")
        .unwrap();

    let failed = drive.job(file, Direction::Down).unwrap();

    assert_eq!(failed.state, JobState::Failed);
    assert_eq!(failed.error.as_deref(), Some("Download denied"));
    assert!(drive.next(NOW).is_empty());

    assert!(drive.store.retry_transfer(file, Direction::Down).unwrap());

    let retried = drive.job(file, Direction::Down).unwrap();

    assert_eq!(retried.state, JobState::Queued);
    assert_eq!(retried.attempts, 0);
    assert_eq!(retried.error, None);
}

#[test]
fn deferred_downloads_wait_until_their_time() {
    let mut drive = Drive::open();
    let file = drive.add(FILE);

    drive.plan(&[(file, Uuid::new_v4(), PINNED)]);
    drive.store.defer_download(file, NOW + 100).unwrap();

    assert!(drive.next(NOW).is_empty());
    assert_eq!(drive.next(NOW + 100), vec![file]);
    assert_eq!(drive.job(file, Direction::Down).unwrap().attempts, 1);
}

#[test]
fn deferred_downloads_start_at_once_when_asked() {
    let mut drive = Drive::open();
    let (waiting, paused) = (drive.add(FILE), drive.add(FILE));

    drive.plan(&[
        (waiting, Uuid::new_v4(), PINNED),
        (paused, Uuid::new_v4(), PINNED),
    ]);
    drive.store.defer_download(waiting, NOW + 100).unwrap();
    drive.store.pause_transfer(paused, Direction::Down).unwrap();

    drive.store.retry_deferred_downloads().unwrap();

    assert_eq!(drive.next(NOW), vec![waiting]);
    assert_eq!(drive.job(waiting, Direction::Down).unwrap().attempts, 0);
}

#[test]
fn finishing_clears_only_the_same_revision() {
    let mut drive = Drive::open();
    let file = drive.add(FILE);
    let (old, new) = (Uuid::new_v4(), Uuid::new_v4());

    drive.plan(&[(file, new, PINNED)]);
    drive.store.finish_download(file, old).unwrap();

    assert_eq!(drive.next(NOW), vec![file]);

    drive.store.finish_download(file, new).unwrap();

    assert!(drive.job(file, Direction::Down).is_none());
}

#[test]
fn uploads_are_paused_and_failed_per_file() {
    let mut drive = Drive::open();
    let file = drive.add(FILE);

    assert!(drive.store.pause_transfer(file, Direction::Up).unwrap());
    drive
        .store
        .fail_transfer(file, Direction::Up, "Invalid local file")
        .unwrap();

    assert_eq!(
        drive.job(file, Direction::Up).unwrap().state,
        JobState::Paused
    );
    assert_eq!(
        drive.store.stopped_uploads(drive.space).unwrap(),
        BTreeSet::from([file])
    );

    assert!(drive.store.resume_transfer(file, Direction::Up).unwrap());
    assert!(drive.store.stopped_uploads(drive.space).unwrap().is_empty());
    assert!(!drive.store.upload_stopped(file).unwrap());

    drive
        .store
        .fail_transfer(file, Direction::Up, "Invalid local file")
        .unwrap();

    assert_eq!(
        drive.job(file, Direction::Up).unwrap().state,
        JobState::Failed
    );
    assert!(drive.store.upload_stopped(file).unwrap());

    drive.store.finish_upload(file).unwrap();

    assert!(drive.job(file, Direction::Up).is_none());
}

#[test]
fn only_drive_files_get_jobs() {
    let mut drive = Drive::open();
    let folder = drive.add(FOLDER);
    let (notebook, page) = (Uuid::new_v4(), Uuid::new_v4());

    drive
        .store
        .save(
            &[
                note(notebook, notebook, NOTEBOOK),
                note(notebook, page, "page"),
            ],
            false,
        )
        .unwrap();
    drive.plan(&[
        (folder, Uuid::new_v4(), PINNED),
        (page, Uuid::new_v4(), PINNED),
    ]);

    assert!(!drive.store.pause_transfer(page, Direction::Up).unwrap());
    assert!(drive.store.transfer_jobs().unwrap().is_empty());
}

#[test]
fn an_unknown_priority_is_refused() {
    let mut drive = Drive::open();
    let file = drive.add(FILE);
    let wanted = [Wanted {
        doc: file,
        revision: Uuid::new_v4(),
        priority: 0,
        size: SMALL,
    }];

    assert!(matches!(
        drive.store.plan_downloads(drive.space, &wanted),
        Err(Error::Invalid)
    ));
}

#[test]
fn jobs_go_with_their_space() {
    let mut drive = Drive::open();
    let file = drive.add(FILE);

    drive.plan(&[(file, Uuid::new_v4(), PINNED)]);
    drive.store.pause_transfer(file, Direction::Up).unwrap();
    drive.store.delete_space(drive.space).unwrap();

    assert!(drive.store.transfer_jobs().unwrap().is_empty());
}

#[test]
fn large_downloads_can_be_held_back() {
    let mut drive = Drive::open();
    let (small, large) = (drive.add(FILE), drive.add(FILE));
    let wanted = [
        Wanted {
            doc: large,
            revision: Uuid::new_v4(),
            priority: PINNED,
            size: LARGE,
        },
        Wanted {
            doc: small,
            revision: Uuid::new_v4(),
            priority: PREFETCH,
            size: SMALL,
        },
    ];

    drive.store.plan_downloads(drive.space, &wanted).unwrap();

    let limited = drive
        .store
        .next_downloads(NOW, 10, &BTreeSet::new(), 16 * 1024 * 1024)
        .unwrap();

    assert_eq!(limited.len(), 1);
    assert_eq!(limited[0].doc, small);
    assert_eq!(limited[0].size, SMALL);
    assert_eq!(drive.next(NOW), vec![large, small]);
}

#[test]
fn a_download_counts_as_queued_only_while_nothing_stopped_it() {
    let mut drive = Drive::open();
    let file = drive.add(FILE);
    let (old, new) = (Uuid::new_v4(), Uuid::new_v4());

    assert!(!drive.store.download_queued(file).unwrap());

    drive.plan(&[(file, old, PINNED)]);
    assert!(drive.store.download_queued(file).unwrap());

    drive.store.pause_transfer(file, Direction::Down).unwrap();
    assert!(!drive.store.download_queued(file).unwrap());

    drive.store.resume_transfer(file, Direction::Down).unwrap();
    drive
        .store
        .fail_transfer(file, Direction::Down, "Download denied")
        .unwrap();
    assert!(!drive.store.download_queued(file).unwrap());

    drive.store.retry_transfer(file, Direction::Down).unwrap();
    assert!(drive.store.download_queued(file).unwrap());

    drive.store.cancel_download(file).unwrap();
    assert!(!drive.store.download_queued(file).unwrap());

    drive.plan(&[(file, new, PINNED)]);
    assert!(drive.store.download_queued(file).unwrap());

    drive.store.finish_download(file, new).unwrap();
    assert!(!drive.store.download_queued(file).unwrap());
}
