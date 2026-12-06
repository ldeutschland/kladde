use kladde_store::{
    AttachmentJob, DRIVE, DriveFilter, FILE, FOLDER, Incoming, KEPT, Note, PruneRun, Recognized,
    Store, file_state, wire_form,
};

use std::collections::HashMap;
use std::time::{Duration, Instant};
use tempfile::TempDir;
use uuid::Uuid;
use yrs::{Any, Doc, Map, ReadTxn, StateVector, Transact};

const KEY: [u8; 32] = [6; 32];
const HASH: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
const FILES: usize = 20_000;
const FOLDERS: usize = 200;
const BATCH: usize = 500;
const NOW_MS: i64 = 1_760_000_000_000;
const DAY_MS: i64 = 86_400_000;
const MINUTE_MS: i64 = 60_000;
const OLD_DAYS: i64 = 100;
const VERSIONED_EVERY: usize = 10;
const SEARCH_BUDGET: Duration = Duration::from_millis(200);
const SEARCH_ROUNDS: usize = 3;
const CHECKPOINT: &str = "scale";
const WORDS: [&str; 8] = [
    "Rechnung",
    "Vertrag",
    "Urlaub",
    "Angebot",
    "Steuer",
    "Kontoauszug",
    "Mietvertrag",
    "Protokoll",
];
const MEDIA: [(&str, &str); 4] = [
    ("pdf", "application/pdf"),
    ("jpg", "image/jpeg"),
    ("txt", "text/plain"),
    ("mov", "video/quicktime"),
];

struct Scale {
    _dir: TempDir,
    store: Store,
    space: Uuid,
    folders: Vec<Uuid>,
    files: Vec<(Uuid, Uuid)>,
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

fn revision(name: &str, media: &str, base: Option<Uuid>, at: i64) -> Any {
    Any::from(HashMap::from([
        ("name".to_string(), Any::from(name)),
        ("type".to_string(), Any::from(media)),
        ("size".to_string(), Any::from(120_000.0)),
        (
            "parts".to_string(),
            Any::from(vec![Any::from(Uuid::new_v4().to_string())]),
        ),
        ("sha256".to_string(), Any::from(vec![Any::from(HASH)])),
        ("at".to_string(), Any::from(at as f64)),
        ("modified".to_string(), Any::from(at as f64)),
        (
            "base".to_string(),
            base.map_or(Any::Null, |id| Any::from(id.to_string())),
        ),
    ]))
}

fn file_data(name: &str, media: &str, versions: usize, spread: i64) -> (Vec<u8>, Uuid) {
    let doc = Doc::new();
    let files = doc.get_or_insert_map("files");
    let mut txn = doc.transact_mut();
    let mut base = None;

    for step in 0..versions {
        let id = Uuid::new_v4();
        let age = (versions - 1 - step) as i64 * OLD_DAYS * DAY_MS;

        files.insert(
            &mut txn,
            id.to_string(),
            revision(name, media, base, NOW_MS - age - spread),
        );
        base = Some(id);
    }

    drop(txn);

    (state_of(&doc), base.unwrap())
}

fn name_of(index: usize) -> (String, &'static str) {
    let word = WORDS[index % WORDS.len()];
    let (extension, media) = MEDIA[index % MEDIA.len()];

    (format!("{word} {index:05}.{extension}"), media)
}

impl Scale {
    fn open() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(&dir.path().join("notebook.db"), &KEY).unwrap();
        let space = Uuid::new_v4();

        store
            .save(&[note(space, space, DRIVE, "Drive", None)], false)
            .unwrap();

        Self {
            _dir: dir,
            store,
            space,
            folders: Vec::new(),
            files: Vec::new(),
        }
    }

    fn add_folders(&mut self) {
        let folders: Vec<Note> = (0..FOLDERS)
            .map(|index| {
                let parent = (index >= WORDS.len()).then(|| self.folders[index % WORDS.len()]);
                let folder = note(
                    self.space,
                    Uuid::new_v4(),
                    FOLDER,
                    &format!("Ordner {index}"),
                    parent,
                );

                self.folders.push(folder.id);

                folder
            })
            .collect();

        self.store.save(&folders, false).unwrap();
    }

    fn file_note(&mut self, index: usize) -> Note {
        let (name, media) = name_of(index);
        let versions = if index.is_multiple_of(VERSIONED_EVERY) {
            3
        } else {
            1
        };

        let (data, current) = file_data(&name, media, versions, index as i64 * MINUTE_MS);
        let parent = self.folders[index % FOLDERS];
        let id = Uuid::new_v4();

        self.files.push((id, current));

        Note {
            data,
            ..note(self.space, id, FILE, &name, Some(parent))
        }
    }

    fn add_files(&mut self) {
        for start in (0..FILES).step_by(BATCH) {
            let batch: Vec<Note> = (start..start + BATCH).map(|i| self.file_note(i)).collect();

            self.store.save(&batch, false).unwrap();
        }
    }

    fn add_text(&mut self) {
        for (index, (doc, file)) in self.files.clone().into_iter().enumerate() {
            let job = AttachmentJob {
                space: self.space,
                doc,
                file,
                name: String::new(),
            };

            let text = format!("{} Telekom Betrag {index} Euro", WORDS[index % WORDS.len()]);
            let found = Recognized {
                status: "ready",
                text: &text,
                labels: &[],
                words: "",
            };

            self.store.finish_drive_file(&job, &found).unwrap();
        }
    }

    fn built() -> Self {
        let mut scale = Self::open();
        let started = Instant::now();

        scale.add_folders();
        scale.add_files();
        eprintln!("saved {FILES} files in {:?}", started.elapsed());

        let started = Instant::now();

        scale.add_text();
        eprintln!("indexed text of {FILES} files in {:?}", started.elapsed());

        scale
    }
}

fn timed<T>(label: &str, work: impl FnOnce() -> T) -> (T, Duration) {
    let started = Instant::now();
    let result = work();
    let took = started.elapsed();

    eprintln!("{label}: {took:?}");

    (result, took)
}

fn slowest_search(scale: &Scale, query: &str, filter: &DriveFilter) -> Duration {
    (0..SEARCH_ROUNDS)
        .map(|round| {
            let label = format!("search {query:?} round {round}");
            let (hits, took) = timed(&label, || {
                scale
                    .store
                    .search_drive(scale.space, query, filter, 0)
                    .unwrap()
            });

            assert!(query.starts_with("zz") || !hits.is_empty());

            took
        })
        .max()
        .unwrap()
}

#[test]
#[ignore]
fn drive_search_stays_under_budget_with_twenty_thousand_files() {
    let scale = Scale::built();
    let everywhere = DriveFilter::default();
    let in_folder = DriveFilter {
        folder: Some(scale.folders[0]),
        ..DriveFilter::default()
    };

    let pdfs = DriveFilter {
        families: vec!["pdf".into()],
        ..DriveFilter::default()
    };

    let searches = [
        ("rechnung", &everywhere),
        ("telekom", &everywhere),
        ("kontoauszug 01", &everywhere),
        ("zzzz", &everywhere),
        ("rechnung", &in_folder),
        ("steuer", &pdfs),
        ("", &pdfs),
    ];

    for (query, filter) in searches {
        assert!(slowest_search(&scale, query, filter) < SEARCH_BUDGET);
    }
}

fn first_sync_into(scale: &Scale, fresh: &mut Store) -> usize {
    let mut docs = vec![scale.space];

    docs.extend(&scale.folders);
    docs.extend(scale.files.iter().map(|(doc, _)| *doc));

    for doc in &docs {
        let stored = scale.store.get(*doc).unwrap().unwrap();
        let mut incoming: Incoming = fresh.incoming(*doc).unwrap();

        incoming.add(wire_form(stored)).unwrap();
        fresh.merge_all(incoming, CHECKPOINT, &[]).unwrap();
    }

    docs.len()
}

#[test]
#[ignore]
fn drive_heads_pruning_and_first_merge_scale_to_twenty_thousand_files() {
    let mut scale = Scale::built();
    let space = scale.space;
    let docs = scale.store.drive_files(space).unwrap();
    let (states, _) = timed("file states of every file", || {
        docs.iter()
            .filter_map(|doc| file_state(&scale.store.get(*doc).unwrap()?.data).ok())
            .filter(|state| state.heads.len() > 1)
            .count()
    });
    let run = PruneRun {
        now: NOW_MS / 1000,
        grace: 0,
        limits: KEPT,
        docs: &docs,
    };

    let (pruned, _) = timed("prune every file", || {
        scale.store.prune_drive(space, &run).unwrap()
    });
    let (swept, _) = timed("sweep", || scale.store.sweep_drive(space, &run).unwrap());
    let (erased, _) = timed("erase due", || {
        scale.store.erase_due(space, run.now).unwrap()
    });
    let fresh_dir = tempfile::tempdir().unwrap();
    let mut fresh = Store::open(&fresh_dir.path().join("fresh.db"), &KEY).unwrap();
    let (merged, _) = timed("first merge into a fresh store", || {
        first_sync_into(&scale, &mut fresh)
    });

    eprintln!("swept {} blobs", swept.len());
    assert_eq!(docs.len(), FILES);
    assert_eq!(states, 0);
    assert_eq!(pruned.len(), FILES / VERSIONED_EVERY);
    assert_eq!(erased.len(), 2 * FILES / VERSIONED_EVERY);
    assert_eq!(merged, 1 + FOLDERS + FILES);
    assert_eq!(fresh.drive_files(space).unwrap().len(), FILES);
}
