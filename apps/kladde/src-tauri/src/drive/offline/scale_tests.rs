use super::{Disk, Fit, Mode, Need, OfflineSettings, fit_part, save};

use kladde_store::{DRIVE, FILE, FOLDER, Note, Store};
use std::{
    collections::BTreeSet,
    path::PathBuf,
    time::{Duration, Instant},
};

use uuid::Uuid;

const STORE_KEY: [u8; 32] = [5; 32];
const PART_KEY: [u8; 32] = [3; 32];
const EMPTY_DOC: [u8; 2] = [0, 0];
const FILES: usize = 20_000;
const FOLDERS: usize = 200;
const BATCH: usize = 500;
const ROUNDS: usize = 200;
const FIT_BUDGET: Duration = Duration::from_millis(1);
const PLENTY: u64 = 1 << 50;
const GB: u64 = 1_000_000_000;

struct Scale {
    root: PathBuf,
    store: Store,
    space: Uuid,
    folders: Vec<Uuid>,
    parts: BTreeSet<Uuid>,
}

struct Case {
    label: &'static str,
    mode: Mode,
    cache: Option<u64>,
    phone: bool,
    need: Need,
    doc: Uuid,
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
        data: EMPTY_DOC.to_vec(),
        rev: 0,
    }
}

impl Scale {
    fn open() -> Self {
        let root = std::env::temp_dir().join(format!("kladde-offline-scale-{}", Uuid::new_v4()));

        std::fs::create_dir_all(&root).unwrap();
        let mut store = Store::open(&root.join("notebook.db"), &STORE_KEY).unwrap();
        let space = Uuid::new_v4();

        store
            .save(&[note(space, space, DRIVE, None)], false)
            .unwrap();

        Self {
            root,
            store,
            space,
            folders: Vec::new(),
            parts: BTreeSet::new(),
        }
    }

    fn add_folders(&mut self) {
        let folders: Vec<Note> = (0..FOLDERS)
            .map(|_| note(self.space, Uuid::new_v4(), FOLDER, None))
            .collect();

        self.store.save(&folders, false).unwrap();
        self.folders = folders.iter().map(|folder| folder.id).collect();
    }

    fn add_files(&mut self) -> Vec<Uuid> {
        let mut docs = Vec::with_capacity(FILES);

        for start in (0..FILES).step_by(BATCH) {
            let batch: Vec<Note> = (start..start + BATCH)
                .map(|index| {
                    let parent = self.folders[index % FOLDERS];

                    note(self.space, Uuid::new_v4(), FILE, Some(parent))
                })
                .collect();

            self.store.save(&batch, false).unwrap();
            docs.extend(batch.iter().map(|file| file.id));
        }

        docs
    }

    fn keep_parts(&mut self, docs: &[Uuid]) {
        for doc in docs {
            let part = Uuid::new_v4();

            self.store
                .keep_part(self.space, *doc, part, &PART_KEY)
                .unwrap();
            self.parts.insert(part);
        }
    }

    fn built() -> Self {
        let mut scale = Self::open();
        let started = Instant::now();

        scale.add_folders();
        let docs = scale.add_files();

        scale.keep_parts(&docs);
        eprintln!("kept {FILES} cached Drive files in {:?}", started.elapsed());

        scale
    }

    fn choose(&self, mode: Mode, cache: Option<u64>) {
        let chosen = OfflineSettings {
            mode,
            cache,
            cellular: true,
            low_data: true,
        };

        save(&self.store, &chosen).unwrap();
    }

    fn incoming(&mut self, folder: Uuid) -> Uuid {
        let doc = Uuid::new_v4();

        self.store
            .save(&[note(self.space, doc, FILE, Some(folder))], false)
            .unwrap();

        doc
    }
}

impl Drop for Scale {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn slowest_fit(scale: &Scale, case: &Case) -> Duration {
    let dir = scale.root.join("parts");
    let disk = Disk {
        dir: &dir,
        space: scale.space,
        uploaded: scale.parts.clone(),
        free: PLENTY,
        phone: case.phone,
    };

    scale.choose(case.mode, case.cache);

    let slowest = (0..ROUNDS)
        .map(|_| {
            let started = Instant::now();
            let fit = fit_part(&scale.store, &disk, case.doc, case.need).unwrap();
            let took = started.elapsed();

            assert_eq!(fit, Fit::Keep, "{}", case.label);

            took
        })
        .max()
        .unwrap();

    eprintln!("{}: slowest of {ROUNDS} fits {slowest:?}", case.label);

    slowest
}

#[test]
#[ignore]
fn fitting_a_part_stays_under_a_millisecond_with_twenty_thousand_files() {
    let mut scale = Scale::built();
    let (marked, loose) = (scale.folders[0], scale.folders[1]);
    let pinned = scale.incoming(marked);
    let unpinned = scale.incoming(loose);

    scale.store.pin(scale.space, &[marked], true).unwrap();

    let cases = [
        Case {
            label: "Mac, everything offline",
            mode: Mode::All,
            cache: None,
            phone: false,
            need: Need::Background,
            doc: unpinned,
        },
        Case {
            label: "Mac, everything offline with a cache budget",
            mode: Mode::All,
            cache: Some(GB),
            phone: false,
            need: Need::Background,
            doc: unpinned,
        },
        Case {
            label: "iPhone, pinned folder",
            mode: Mode::Marked,
            cache: None,
            phone: true,
            need: Need::Background,
            doc: pinned,
        },
        Case {
            label: "Mac, opening without a budget",
            mode: Mode::Marked,
            cache: None,
            phone: false,
            need: Need::Open,
            doc: unpinned,
        },
        Case {
            label: "iPhone, holding a version",
            mode: Mode::Marked,
            cache: Some(GB),
            phone: true,
            need: Need::Hold,
            doc: unpinned,
        },
    ];

    for case in &cases {
        assert!(slowest_fit(&scale, case) < FIT_BUDGET, "{}", case.label);
    }

    assert_eq!(scale.store.cached_parts(scale.space).unwrap().len(), FILES);
}
