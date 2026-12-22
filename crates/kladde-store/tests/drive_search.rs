use kladde_store::{
    AttachmentJob, DRIVE, Derived, DerivedBlob, DriveFilter, DriveHit, EmbeddedPassage, Error,
    FILE, FOLDER, Note, Recognized, Role, Store,
};

use std::collections::HashMap;
use std::path::PathBuf;
use tempfile::TempDir;
use uuid::Uuid;
use yrs::{Any, Doc, Map, ReadTxn, StateVector, Transact};

const KEY: [u8; 32] = [4; 32];
const HASH: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
const DAY_MS: i64 = 86_400_000;
const NOW_MS: i64 = 1_760_000_000_000;
const MIB: u64 = 1024 * 1024;

struct Drive {
    dir: TempDir,
    store: Store,
    space: Uuid,
}

struct Listed {
    name: &'static str,
    media: &'static str,
    size: u64,
    modified: i64,
}

fn state_of(doc: &Doc) -> Vec<u8> {
    doc.transact()
        .encode_state_as_update_v1(&StateVector::default())
}

fn note(space: Uuid, id: Uuid, kind: &str, title: &str, parent: Option<Uuid>) -> Note {
    Note {
        id,
        space,
        kind: kind.into(),
        title: title.into(),
        body: String::new(),
        parent,
        archived: false,
        props: "{}".into(),
        links: vec![],
        data: state_of(&Doc::new()),
        rev: 0,
    }
}

fn revision(file: &Listed, base: Option<Uuid>, at: i64) -> Any {
    let parts = file.size.div_ceil(8 * MIB).max(1) as usize;

    Any::from(HashMap::from([
        ("name".to_string(), Any::from(file.name)),
        ("type".to_string(), Any::from(file.media)),
        ("size".to_string(), Any::from(file.size as f64)),
        (
            "parts".to_string(),
            Any::from(
                (0..parts)
                    .map(|_| Any::from(Uuid::new_v4().to_string()))
                    .collect::<Vec<_>>(),
            ),
        ),
        (
            "sha256".to_string(),
            Any::from(vec![Any::from(HASH); parts]),
        ),
        ("at".to_string(), Any::from(at as f64)),
        ("modified".to_string(), Any::from(file.modified as f64)),
        (
            "base".to_string(),
            base.map_or(Any::Null, |id| Any::from(id.to_string())),
        ),
    ]))
}

fn with_revision(data: &[u8], id: Uuid, entry: Any) -> Vec<u8> {
    let doc = Doc::new();
    let files = doc.get_or_insert_map("files");

    doc.transact_mut()
        .apply_update(yrs::Update::decode_complete_v1(data).unwrap())
        .unwrap();
    files.insert(&mut doc.transact_mut(), id.to_string(), entry);

    state_of(&doc)
}

impl Drive {
    fn open() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(&dir.path().join("notebook.db"), &KEY).unwrap();
        let space = Uuid::new_v4();

        store
            .save(&[note(space, space, DRIVE, "Drive", None)], false)
            .unwrap();

        Self { dir, store, space }
    }

    fn path(&self) -> PathBuf {
        self.dir.path().join("notebook.db")
    }

    fn folder(&mut self, name: &str, parent: Option<Uuid>) -> Uuid {
        let id = Uuid::new_v4();

        self.store
            .save(&[note(self.space, id, FOLDER, name, parent)], false)
            .unwrap();

        id
    }

    fn file(&mut self, listed: Listed, parent: Option<Uuid>) -> (Uuid, Uuid) {
        let (id, first) = (Uuid::new_v4(), Uuid::new_v4());
        let data = with_revision(
            &state_of(&Doc::new()),
            first,
            revision(&listed, None, NOW_MS),
        );
        let file = Note {
            data,
            ..note(self.space, id, FILE, listed.name, parent)
        };

        self.store.save(&[file], false).unwrap();

        (id, first)
    }

    fn change(&mut self, id: Uuid, change: impl FnOnce(&mut Note)) {
        let mut stored = self.store.get(id).unwrap().unwrap();

        change(&mut stored);
        self.store.save(&[stored], false).unwrap();
    }

    fn job(&self, doc: Uuid, file: Uuid) -> AttachmentJob {
        AttachmentJob {
            space: self.space,
            doc,
            file,
            name: String::new(),
        }
    }

    fn finish(&mut self, doc: Uuid, file: Uuid, status: &str, text: &str, words: &str) {
        let job = self.job(doc, file);
        let labels: Vec<String> = words
            .split_whitespace()
            .filter(|word| word.chars().all(|c| c.is_ascii_lowercase()))
            .map(str::to_string)
            .collect();
        let found = Recognized {
            status,
            text,
            labels: &labels,
            words,
        };

        self.store.finish_drive_file(&job, &found).unwrap();
    }

    fn find(&self, query: &str, filter: &DriveFilter) -> Vec<DriveHit> {
        self.store
            .search_drive(self.space, query, filter, 0)
            .unwrap()
    }

    fn found(&self, query: &str, filter: &DriveFilter) -> Vec<Uuid> {
        self.find(query, filter).iter().map(|hit| hit.doc).collect()
    }
}

fn photo(name: &'static str) -> Listed {
    Listed {
        name,
        media: "image/jpeg",
        size: 3 * MIB,
        modified: NOW_MS,
    }
}

fn pdf(name: &'static str) -> Listed {
    Listed {
        name,
        media: "application/pdf",
        size: 200_000,
        modified: NOW_MS - 40 * DAY_MS,
    }
}

fn everywhere() -> DriveFilter {
    DriveFilter::default()
}

fn pending(drive: &Drive) -> Option<(Uuid, Uuid)> {
    drive
        .store
        .next_attachment()
        .unwrap()
        .map(|job| (job.doc, job.file))
}

#[test]
fn a_new_file_waits_for_its_current_revision() {
    let mut drive = Drive::open();
    let (doc, revision) = drive.file(pdf("Rechnung.pdf"), None);

    assert_eq!(pending(&drive), Some((doc, revision)));
}

#[test]
fn recognized_text_and_labels_are_searchable_together() {
    let mut drive = Drive::open();
    let (bill, bill_revision) = drive.file(pdf("Scan 12.pdf"), None);
    let (beach, beach_revision) = drive.file(photo("IMG_0042.jpg"), None);

    drive.finish(
        bill,
        bill_revision,
        "ready",
        "Rechnung Telekom\u{c}Betrag 49 Euro",
        "",
    );
    drive.finish(
        beach,
        beach_revision,
        "unsupported",
        "",
        "Strand beach Meer sea",
    );

    let text = drive.find("telekom", &everywhere());
    let label = drive.find("strand", &everywhere());
    let mixed = drive.find("img strand", &everywhere());

    assert_eq!(text.len(), 1);
    assert_eq!(text[0].doc, bill);
    assert_eq!(text[0].file, Some(bill_revision.to_string()));
    assert!(text[0].snippet.contains("Telekom"));
    assert!(!text[0].label);
    assert_eq!(label.len(), 1);
    assert_eq!(label[0].doc, beach);
    assert!(label[0].label);
    assert_eq!(label[0].matched, "Strand");

    let listed = drive.store.attachments(drive.space, beach, 0).unwrap();

    assert_eq!(
        listed[0].labels,
        vec!["beach".to_string(), "sea".to_string()]
    );
    assert_eq!(listed[0].status, "unsupported");
    assert_eq!(label[0].name, "IMG_0042.jpg");
    assert_eq!(mixed.len(), 1);
}

#[test]
fn a_second_page_of_text_reports_its_page() {
    let mut drive = Drive::open();
    let (doc, revision) = drive.file(pdf("Vertrag.pdf"), None);

    drive.finish(
        doc,
        revision,
        "ready",
        "Einleitung\u{c}Kündigungsfrist drei Monate",
        "",
    );

    let hits = drive.find("kündigungsfrist", &everywhere());

    assert_eq!(hits[0].page, 1);
    assert_eq!(hits[0].matched, "Kündigungsfrist");
}

#[test]
fn a_rename_keeps_the_recognized_text() {
    let mut drive = Drive::open();
    let (doc, revision) = drive.file(photo("IMG_0042.jpg"), None);

    drive.finish(doc, revision, "ready", "Speisekarte", "Strand beach");
    drive.change(doc, |file| file.title = "Sommer.jpg".into());

    assert_eq!(drive.found("sommer", &everywhere()), vec![doc]);
    assert_eq!(drive.found("speisekarte", &everywhere()), vec![doc]);
    assert_eq!(drive.found("strand", &everywhere()), vec![doc]);
    assert_eq!(pending(&drive), None);
}

#[test]
fn a_new_revision_queues_the_file_again() {
    let mut drive = Drive::open();
    let (doc, first) = drive.file(pdf("Angebot.pdf"), None);
    let second = Uuid::new_v4();

    drive.finish(doc, first, "ready", "Altes Angebot", "");
    drive.change(doc, |file| {
        file.data = with_revision(
            &file.data,
            second,
            revision(&pdf("Angebot.pdf"), Some(first), NOW_MS + 1),
        );
    });

    assert_eq!(pending(&drive), Some((doc, second)));
    assert!(drive.found("altes", &everywhere()).is_empty());
    assert_eq!(drive.found("angebot", &everywhere()), vec![doc]);
}

#[test]
fn a_file_without_local_parts_waits_until_a_card_is_listed() {
    let mut drive = Drive::open();
    let (doc, revision) = drive.file(photo("IMG_7.jpg"), None);

    drive.finish(doc, revision, "remote", "", "");
    assert_eq!(pending(&drive), None);

    let card = Derived {
        of: revision,
        role: Role::Card,
        blob: DerivedBlob {
            id: Uuid::new_v4(),
            hash: [1; 32],
        },
    };

    drive
        .store
        .record_derived(drive.space, doc, &[card])
        .unwrap();

    assert_eq!(pending(&drive), Some((doc, revision)));
}

#[test]
fn arriving_parts_wake_a_remote_file() {
    let mut drive = Drive::open();
    let (doc, revision) = drive.file(photo("IMG_8.jpg"), None);

    assert!(!drive.store.requeue_remote(doc).unwrap());
    drive.finish(doc, revision, "remote", "", "");
    assert!(drive.store.requeue_remote(doc).unwrap());
    assert_eq!(pending(&drive), Some((doc, revision)));
}

#[test]
fn a_finished_job_for_an_older_revision_changes_nothing() {
    let mut drive = Drive::open();
    let (doc, first) = drive.file(pdf("Plan.pdf"), None);
    let second = Uuid::new_v4();

    drive.change(doc, |file| {
        file.data = with_revision(
            &file.data,
            second,
            revision(&pdf("Plan.pdf"), Some(first), NOW_MS + 1),
        );
    });
    drive.finish(doc, first, "ready", "veraltet", "");

    assert!(drive.found("veraltet", &everywhere()).is_empty());
    assert_eq!(pending(&drive), Some((doc, second)));
}

#[test]
fn bad_results_are_refused() {
    let mut drive = Drive::open();
    let (doc, revision) = drive.file(pdf("Plan.pdf"), None);
    let job = drive.job(doc, revision);

    let (none, german) = (Vec::new(), vec!["Strand".to_string()]);
    let long = "a".repeat(4097);
    let recognized = |status, labels, words| Recognized {
        status,
        text: "",
        labels,
        words,
    };

    let status = drive
        .store
        .finish_drive_file(&job, &recognized("pending", &none, ""));
    let words = drive
        .store
        .finish_drive_file(&job, &recognized("ready", &none, "Strand\nbeach"));
    let long = drive
        .store
        .finish_drive_file(&job, &recognized("ready", &none, &long));
    let labels = drive
        .store
        .finish_drive_file(&job, &recognized("ready", &german, "Strand"));

    assert!(matches!(status, Err(Error::Invalid)));
    assert!(matches!(words, Err(Error::Invalid)));
    assert!(matches!(labels, Err(Error::Invalid)));
    assert!(matches!(long, Err(Error::Invalid)));
}

#[test]
fn notebook_attachments_come_before_drive_files() {
    let mut drive = Drive::open();
    let (doc, _) = drive.file(pdf("Später.pdf"), None);
    let space = Uuid::new_v4();
    let attached = Uuid::new_v4();
    let page = Uuid::new_v4();
    let pages = Doc::new();
    let files = pages.get_or_insert_map("files");
    let meta = HashMap::from([("name".to_owned(), Any::from("Zuerst.pdf"))]);

    files.insert(
        &mut pages.transact_mut(),
        attached.to_string(),
        Any::from(meta),
    );
    drive
        .store
        .save(&[note(space, space, "workspace", "Notizen", None)], false)
        .unwrap();
    drive
        .store
        .save(
            &[Note {
                body: format!("kladde-file:{attached}"),
                data: state_of(&pages),
                ..note(space, page, "page", "Seite", None)
            }],
            false,
        )
        .unwrap();

    assert_eq!(pending(&drive), Some((page, attached)));
    assert_ne!(pending(&drive).map(|(found, _)| found), Some(doc));
}

#[test]
fn a_folder_search_reaches_nested_files_but_not_the_trash() {
    let mut drive = Drive::open();
    let work = drive.folder("Arbeit", None);
    let inner = drive.folder("2026", Some(work));
    let trash = drive.folder("Alt", None);
    let (nested, _) = drive.file(pdf("Bericht Q1.pdf"), Some(inner));
    let (top, _) = drive.file(pdf("Bericht Q2.pdf"), None);
    let (thrown, _) = drive.file(pdf("Bericht Q3.pdf"), Some(trash));

    drive.change(trash, |folder| folder.archived = true);
    drive.change(thrown, |file| file.archived = true);

    let inside = DriveFilter {
        folder: Some(work),
        ..everywhere()
    };

    let mut all = drive.found("bericht", &everywhere());

    all.sort();

    let mut expected = vec![nested, top];

    expected.sort();
    assert_eq!(drive.found("bericht", &inside), vec![nested]);
    assert_eq!(all, expected);
    assert!(!all.contains(&thrown));
}

#[test]
fn a_file_whose_folder_was_trashed_elsewhere_is_still_found() {
    let mut drive = Drive::open();
    let trash = drive.folder("Alt", None);
    let (left, _) = drive.file(pdf("Bericht.pdf"), Some(trash));
    let (orphan, _) = drive.file(photo("Bericht.jpg"), Some(Uuid::new_v4()));

    drive.change(trash, |folder| folder.archived = true);

    let mut found = drive.found("bericht", &everywhere());

    found.sort();

    let mut expected = vec![left, orphan];

    expected.sort();
    assert_eq!(found, expected);
    assert!(drive.found("alt", &everywhere()).is_empty());
}

#[test]
fn a_folder_cycle_ends() {
    let mut drive = Drive::open();
    let (first, second) = (Uuid::new_v4(), Uuid::new_v4());

    drive
        .store
        .save(
            &[note(drive.space, first, FOLDER, "Kreis A", Some(second))],
            false,
        )
        .unwrap();
    drive
        .store
        .save(
            &[note(drive.space, second, FOLDER, "Kreis B", Some(first))],
            false,
        )
        .unwrap();

    let (inside, _) = drive.file(pdf("Im Kreis.pdf"), Some(first));
    let looped = DriveFilter {
        folder: Some(first),
        ..everywhere()
    };

    let found = drive.found("kreis", &looped);

    assert!(found.contains(&inside));
    assert!(found.contains(&second));
    assert_eq!(drive.found("kreis", &everywhere()).len(), 3);
}

#[test]
fn folders_are_found_by_name() {
    let mut drive = Drive::open();
    let folder = drive.folder("Steuern", None);

    assert_eq!(drive.found("steuern", &everywhere()), vec![folder]);

    let images = DriveFilter {
        families: vec!["image".into()],
        ..everywhere()
    };

    assert!(drive.found("steuern", &images).is_empty());
}

#[test]
fn names_with_symbols_between_the_words_are_found() {
    let mut drive = Drive::open();
    let (bill, _) = drive.file(pdf("Rechnung - Juli.pdf"), None);
    let folder = drive.folder("Müller & Sohn", None);

    assert_eq!(drive.found("Rechnung - Juli", &everywhere()), vec![bill]);
    assert_eq!(drive.found("Müller & Sohn", &everywhere()), vec![folder]);
    assert!(drive.found("Rechnung - Mai", &everywhere()).is_empty());
    assert!(drive.found("-", &everywhere()).is_empty());
}

#[test]
fn filters_browse_by_kind_date_and_size() {
    let mut drive = Drive::open();
    let (beach, _) = drive.file(photo("Strand.jpg"), None);
    let (old, _) = drive.file(pdf("Alt.pdf"), None);
    let (big, _) = drive.file(
        Listed {
            name: "Film.mov",
            media: "video/quicktime",
            size: 300 * MIB,
            modified: NOW_MS - DAY_MS,
        },
        None,
    );

    let images = DriveFilter {
        families: vec!["image".into()],
        ..everywhere()
    };

    let recent = DriveFilter {
        since: Some(NOW_MS - 7 * DAY_MS),
        ..everywhere()
    };

    let large = DriveFilter {
        min: Some(100 * MIB),
        ..everywhere()
    };

    let small = DriveFilter {
        max: Some(MIB),
        ..everywhere()
    };

    let mut recently = drive.found("", &recent);

    recently.sort();

    let mut expected = vec![beach, big];

    expected.sort();
    assert_eq!(drive.found("", &images), vec![beach]);
    assert_eq!(recently, expected);
    assert_eq!(drive.found("", &large), vec![big]);
    assert_eq!(drive.found("", &small), vec![old]);
    assert!(drive.found("", &everywhere()).is_empty());
}

#[test]
fn browsing_by_folder_lists_the_folders() {
    let mut drive = Drive::open();
    let outer = drive.folder("Fotos", None);
    let inner = drive.folder("Urlaub", Some(outer));
    let trashed = drive.folder("Weg", None);
    let (beach, _) = drive.file(photo("Strand.jpg"), Some(outer));
    let of = |families: &[&str]| DriveFilter {
        families: families.iter().map(|family| family.to_string()).collect(),
        ..everywhere()
    };

    let sorted = |mut ids: Vec<Uuid>| {
        ids.sort();

        ids
    };

    drive.change(trashed, |note| note.archived = true);

    assert_eq!(
        sorted(drive.found("", &of(&["folder"]))),
        sorted(vec![outer, inner])
    );
    assert_eq!(
        sorted(drive.found("", &of(&["folder", "image"]))),
        sorted(vec![outer, inner, beach])
    );
    assert_eq!(drive.found("", &of(&["image"])), vec![beach]);

    let within = DriveFilter {
        folder: Some(outer),
        ..of(&["folder"])
    };

    let large = DriveFilter {
        min: Some(100 * MIB),
        ..of(&["folder"])
    };

    assert_eq!(drive.found("", &within), vec![inner]);
    assert!(drive.found("", &large).is_empty());
}

#[test]
fn browsing_lists_the_newest_first() {
    let mut drive = Drive::open();
    let (older, _) = drive.file(pdf("Alt.pdf"), None);
    let (newer, _) = drive.file(photo("Neu.jpg"), None);
    let any = DriveFilter {
        families: vec!["image".into(), "pdf".into()],
        ..everywhere()
    };

    assert_eq!(drive.found("", &any), vec![newer, older]);
}

#[test]
fn invalid_filters_are_refused() {
    let drive = Drive::open();
    let unknown = DriveFilter {
        families: vec!["poster".into()],
        ..everywhere()
    };

    let backwards = DriveFilter {
        min: Some(10),
        max: Some(5),
        ..everywhere()
    };

    let future = DriveFilter {
        since: Some(i64::MAX),
        ..everywhere()
    };

    let refused = [
        drive.store.search_drive(drive.space, "x", &unknown, 0),
        drive.store.search_drive(drive.space, "x", &backwards, 0),
        drive.store.search_drive(drive.space, "x", &future, 0),
        drive
            .store
            .search_drive(drive.space, "x", &everywhere(), 1_000_000),
        drive
            .store
            .search_drive(drive.space, &"x".repeat(2000), &everywhere(), 0),
    ];

    for (index, result) in refused.iter().enumerate() {
        assert!(matches!(result, Err(Error::Invalid)), "{index}");
    }
}

#[test]
fn an_adopted_drive_stays_searchable() {
    let mut drive = Drive::open();
    let (doc, revision) = drive.file(pdf("Mietvertrag.pdf"), None);
    let account = Uuid::new_v4();

    drive.finish(doc, revision, "ready", "Kaution drei Monatsmieten", "");
    drive
        .store
        .save(&[note(account, account, DRIVE, "Drive", None)], false)
        .unwrap();
    drive.store.adopt_drive(drive.space, account).unwrap();

    let found = drive
        .store
        .search_drive(account, "kaution", &everywhere(), 0)
        .unwrap();

    assert_eq!(found.len(), 1);
    assert_eq!(found[0].doc, doc);
}

#[test]
fn an_old_database_indexes_its_drive_files_in_rounds() {
    let mut drive = Drive::open();
    let files: Vec<Uuid> = (0..3)
        .map(|index| drive.file(pdf(["A.pdf", "B.pdf", "C.pdf"][index]), None).0)
        .collect();
    let path = drive.path();

    drop(drive.store);

    let raw = rusqlite::Connection::open(&path).unwrap();

    raw.execute_batch(&format!(
        "PRAGMA key=\"x'{}'\"; DELETE FROM file_words; DELETE FROM page_files; DELETE FROM drive_meta;
         ALTER TABLE local_parts DROP COLUMN derived; PRAGMA user_version=8;",
        hex::encode(KEY)
    ))
    .unwrap();
    drop(raw);

    let mut store = Store::open(&path, &KEY).unwrap();

    assert!(store.next_attachment().unwrap().is_none());
    assert!(store.backfill_drive(2).unwrap());
    assert!(!store.backfill_drive(2).unwrap());
    assert!(!store.backfill_drive(2).unwrap());

    let mut queued = Vec::new();

    while let Some(job) = store.next_attachment().unwrap() {
        let found = Recognized {
            status: "remote",
            text: "",
            labels: &[],
            words: "",
        };

        store.finish_drive_file(&job, &found).unwrap();
        queued.push(job.doc);
    }

    queued.sort();

    let mut expected = files.clone();

    expected.sort();
    assert_eq!(queued, expected);
    store
        .keep_part(drive.space, files[0], Uuid::new_v4(), &[1; 32])
        .unwrap();
}

const MODEL: &str = "test-model/1";

fn embedded(text: &str) -> EmbeddedPassage {
    EmbeddedPassage {
        start: 0,
        text: text.into(),
        vector: vec![1, 2, 3, 4],
    }
}

#[test]
fn a_finished_drive_file_offers_its_name_and_labels_for_meaning_search() {
    let mut drive = Drive::open();
    let (waiting, _) = drive.file(photo("IMG_9.jpg"), None);
    let (beach, revision) = drive.file(photo("IMG_0042.jpg"), None);

    drive.finish(beach, revision, "unsupported", "", "Strand beach");

    let source = drive
        .store
        .next_passage_source(drive.space, MODEL, i64::MAX)
        .unwrap()
        .unwrap();

    assert_eq!(source.doc, beach);
    assert_eq!(source.file, Some(revision));
    assert_eq!(source.title, "IMG_0042.jpg · Strand beach");
    assert_ne!(source.doc, waiting);

    drive
        .store
        .replace_passages(&source, MODEL, "digest", &[embedded(&source.title)])
        .unwrap();

    let again = drive
        .store
        .next_passage_source(drive.space, MODEL, i64::MAX)
        .unwrap();
    let vectors = drive
        .store
        .passage_vectors(drive.space, MODEL, None)
        .unwrap();
    let found = drive.store.found_passage(vectors[0].id).unwrap().unwrap();
    let progress = drive.store.passage_progress(drive.space, MODEL).unwrap();

    assert!(again.is_none());
    assert_eq!(vectors.len(), 1);
    assert_eq!(found.doc, beach);
    assert_eq!(found.name, "IMG_0042.jpg");
    assert_eq!((progress.done, progress.total), (1, 1));
}

#[test]
fn a_renamed_drive_file_is_embedded_again() {
    let mut drive = Drive::open();
    let (doc, revision) = drive.file(pdf("Vertrag.pdf"), None);

    drive.finish(doc, revision, "ready", "Kündigung zum Monatsende", "");

    let source = drive
        .store
        .next_passage_source(drive.space, MODEL, i64::MAX)
        .unwrap()
        .unwrap();

    drive
        .store
        .replace_passages(&source, MODEL, "digest", &[embedded("Kündigung")])
        .unwrap();
    drive.change(doc, |file| file.title = "Mietvertrag.pdf".into());

    let renamed = drive
        .store
        .next_passage_source(drive.space, MODEL, i64::MAX)
        .unwrap()
        .unwrap();

    assert_eq!(renamed.title, "Mietvertrag.pdf");
    assert_eq!(renamed.text, "Kündigung zum Monatsende");
}

#[test]
fn a_new_file_is_processing_until_it_is_finished_or_put_off() {
    let mut drive = Drive::open();
    let (done, done_revision) = drive.file(photo("fertig.jpg"), None);
    let (later, later_revision) = drive.file(photo("spaeter.jpg"), None);
    let (trashed, _) = drive.file(photo("weg.jpg"), None);
    let (busy, _) = drive.file(photo("dran.jpg"), None);

    drive.folder("Ordner", None);
    drive.change(trashed, |note| note.archived = true);
    drive.finish(done, done_revision, "ready", "", "");
    drive
        .store
        .defer_drive_file(&drive.job(later, later_revision), 300)
        .unwrap();

    let processing = drive.store.processing_files(drive.space).unwrap();

    assert_eq!(processing.into_iter().collect::<Vec<_>>(), [busy]);
    assert!(
        drive
            .store
            .processing_files(Uuid::new_v4())
            .unwrap()
            .is_empty()
    );
}

#[test]
fn due_jobs_come_in_order_and_never_more_than_asked() {
    let mut drive = Drive::open();
    let first = drive.file(pdf("eins.pdf"), None);
    let second = drive.file(pdf("zwei.pdf"), None);
    let third = drive.file(pdf("drei.pdf"), None);
    let keys = |jobs: Vec<AttachmentJob>| -> Vec<(Uuid, Uuid)> {
        jobs.into_iter().map(|job| (job.doc, job.file)).collect()
    };

    assert_eq!(
        keys(drive.store.next_attachments(2).unwrap()),
        [first, second]
    );
    assert_eq!(
        keys(drive.store.next_attachments(10).unwrap()),
        [first, second, third]
    );
    assert_eq!(pending(&drive), Some(first));
}
