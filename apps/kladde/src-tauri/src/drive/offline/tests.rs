use super::{
    Disk, Fit, Mode, Need, OfflineSettings, RESERVE, Room, budget, default_mode, fit_part, free_up,
    save, settings, trim, usage, valid, victims,
};

use crate::attachments::{downloads::unix_now, part_files};
use kladde_crypto as c;
use kladde_store::{DRIVE, FILE, NOTEBOOK, Note, Store};
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

use uuid::Uuid;

const STORE_KEY: [u8; 32] = [9; 32];
const EMPTY_DOC: [u8; 2] = [0, 0];
const PLENTY: u64 = 1 << 50;
const GB: u64 = 1_000_000_000;
const MIB: u64 = 1024 * 1024;

struct Device {
    root: PathBuf,
    store: Store,
    space: Uuid,
}

struct Kept {
    doc: Uuid,
    part: Uuid,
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

impl Device {
    fn open() -> Self {
        let root = std::env::temp_dir().join(format!("kladde-offline-{}", Uuid::new_v4()));

        std::fs::create_dir_all(&root).unwrap();
        let mut store = Store::open(&root.join("notebook.db"), &STORE_KEY).unwrap();
        let space = Uuid::new_v4();

        store
            .save(&[note(space, space, DRIVE, None)], false)
            .unwrap();

        Self { root, store, space }
    }

    fn dir(&self) -> PathBuf {
        self.root.join("parts")
    }

    fn add(&mut self, kind: &str, parent: Option<Uuid>) -> Uuid {
        let id = Uuid::new_v4();

        self.store
            .save(&[note(self.space, id, kind, parent)], false)
            .unwrap();

        id
    }

    fn keep(&mut self, space: Uuid, doc: Uuid, used_at: i64) -> Kept {
        let key = c::key();
        let part = Uuid::new_v4();
        let file = c::files::encrypt(&key, &[7; 1000]).unwrap();

        part_files::write(&self.dir(), part, &file).unwrap();
        self.store.keep_part(space, doc, part, &key).unwrap();
        self.store
            .touch_parts(&[part], unix_now() + used_at)
            .unwrap();

        Kept { doc, part }
    }

    fn file(&mut self, parent: Option<Uuid>, used_at: i64) -> Kept {
        let doc = self.add(FILE, parent);

        self.keep(self.space, doc, used_at)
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

    fn present(&self, kept: &Kept) -> bool {
        self.store.has_part(self.space, kept.part).unwrap()
            && part_files::exists(&self.dir(), kept.part)
    }
}

impl Drop for Device {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn disk<'a>(dir: &'a Path, space: Uuid, uploaded: &[&Kept], free: u64) -> Disk<'a> {
    Disk {
        dir,
        space,
        uploaded: uploaded
            .iter()
            .map(|kept| kept.part)
            .collect::<BTreeSet<_>>(),
        free,
        phone: false,
    }
}

fn part_size(device: &Device, kept: &Kept) -> u64 {
    part_files::size(&device.dir(), kept.part).unwrap()
}

#[test]
fn the_phone_budget_is_a_tenth_of_free_space_up_to_two_gigabytes() {
    assert_eq!(budget(None, true, 5 * GB, 0), Some(GB / 2));
    assert_eq!(budget(None, true, 5 * GB, 5 * GB), Some(GB));
    assert_eq!(budget(None, true, 500 * GB, 0), Some(2 * GB));
    assert_eq!(budget(None, false, 500 * GB, 0), None);
    assert_eq!(budget(Some(0), true, 5 * GB, 0), None);
    assert_eq!(budget(Some(5 * GB), true, 5 * GB, 0), Some(5 * GB));
}

#[test]
fn victims_are_the_fewest_oldest_parts_that_make_room() {
    let room = Room {
        free: PLENTY,
        cached: 30,
        budget: Some(35),
    };

    assert_eq!(victims(room, 5, true, &[10, 10, 10]), Some(0));
    assert_eq!(victims(room, 15, true, &[10, 10, 10]), Some(1));
    assert_eq!(victims(room, 30, true, &[10, 10, 10]), Some(3));
    assert_eq!(victims(room, 36, true, &[10, 10, 10]), None);
    assert_eq!(victims(room, 36, false, &[10, 10, 10]), Some(0));
}

#[test]
fn the_reserve_is_never_given_away() {
    let tight = Room {
        free: RESERVE + 10,
        cached: 0,
        budget: None,
    };

    assert_eq!(victims(tight, 10, false, &[]), Some(0));
    assert_eq!(victims(tight, 11, false, &[]), None);
    assert_eq!(victims(tight, 15, false, &[3, 3]), Some(2));
}

#[test]
fn cache_sizes_outside_the_offered_range_are_refused() {
    let chosen = |cache| OfflineSettings {
        mode: Mode::Marked,
        cache,
        cellular: true,
        low_data: true,
    };

    assert!(valid(&chosen(None)));
    assert!(valid(&chosen(Some(0))));
    assert!(valid(&chosen(Some(GB))));
    assert!(!valid(&chosen(Some(MIB))));
    assert!(!valid(&chosen(Some(u64::MAX))));
}

#[test]
fn settings_survive_and_fall_back_to_the_platform() {
    let device = Device::open();
    let fresh = settings(&device.store).unwrap();

    assert_eq!(fresh.mode, default_mode());
    assert_eq!(fresh.cache, None);
    assert!(fresh.cellular && fresh.low_data);

    device.choose(Mode::Marked, Some(5 * GB));

    let kept = settings(&device.store).unwrap();

    assert_eq!(kept.mode, Mode::Marked);
    assert_eq!(kept.cache, Some(5 * GB));
}

#[test]
fn a_full_cache_drops_the_least_recently_used_parts_first() {
    let mut device = Device::open();
    let old = device.file(None, 100);
    let middle = device.file(None, 200);
    let recent = device.file(None, 300);
    let incoming = device.add(FILE, None);
    let one = part_size(&device, &old);

    device.choose(Mode::Marked, Some(super::PART_ESTIMATE + one));
    let dir = device.dir();
    let seen = disk(&dir, device.space, &[&old, &middle, &recent], PLENTY);

    assert_eq!(
        fit_part(&device.store, &seen, incoming, Need::Open).unwrap(),
        Fit::Keep
    );
    assert!(!device.present(&old) && !device.present(&middle));
    assert!(device.present(&recent));
}

#[test]
fn pinned_waiting_derived_and_notebook_parts_are_never_evicted() {
    let mut device = Device::open();
    let folder = device.add("folder", None);
    let pinned = device.file(Some(folder), 1);
    let waiting = device.file(None, 1);
    let cached = device.file(None, 1);
    let (notebook, page) = (Uuid::new_v4(), Uuid::new_v4());

    device
        .store
        .save(
            &[
                note(notebook, notebook, NOTEBOOK, None),
                note(notebook, page, "page", None),
            ],
            false,
        )
        .unwrap();
    let attachment = device.keep(notebook, page, 1);

    device.store.pin(device.space, &[folder], true).unwrap();
    device.choose(Mode::Marked, Some(1));
    let dir = device.dir();
    let seen = disk(&dir, device.space, &[&pinned, &cached, &attachment], PLENTY);

    trim(&device.store, &seen, false).unwrap();

    assert!(device.present(&pinned));
    assert!(device.present(&waiting));
    assert!(!device.present(&cached));
    assert!(
        device.store.has_part(notebook, attachment.part).unwrap()
            && part_files::exists(&dir, attachment.part)
    );
}

#[test]
fn keeping_everything_offline_protects_every_file() {
    let mut device = Device::open();
    let kept = device.file(None, 1);

    device.choose(Mode::All, Some(1));
    let dir = device.dir();
    let seen = disk(&dir, device.space, &[&kept], PLENTY);

    trim(&device.store, &seen, false).unwrap();

    assert!(device.present(&kept));
    assert_eq!(usage(&device.store, &seen).unwrap().cached, 0);
}

#[test]
fn a_full_device_keeps_nothing_in_the_background() {
    let mut device = Device::open();
    let cached = device.file(None, 1);
    let incoming = device.add(FILE, None);

    device.choose(Mode::Marked, Some(0));
    let dir = device.dir();
    let seen = disk(&dir, device.space, &[&cached], RESERVE);

    assert_eq!(
        fit_part(&device.store, &seen, incoming, Need::Background).unwrap(),
        Fit::Full
    );
    assert_eq!(
        fit_part(&device.store, &seen, incoming, Need::Open).unwrap(),
        Fit::Pass
    );
    assert!(device.present(&cached));
}

#[test]
fn usage_splits_offline_files_from_the_cache() {
    let mut device = Device::open();
    let pinned = device.file(None, 1);
    let cached = device.file(None, 1);

    device.store.pin(device.space, &[pinned.doc], true).unwrap();
    device.choose(Mode::Marked, Some(5 * GB));
    let dir = device.dir();
    let seen = disk(&dir, device.space, &[&pinned, &cached], PLENTY);
    let found = usage(&device.store, &seen).unwrap();

    assert_eq!(found.offline, part_size(&device, &pinned));
    assert_eq!(found.cached, part_size(&device, &cached));
    assert_eq!(found.budget, Some(5 * GB));
}

#[test]
fn freeing_up_a_folder_drops_only_its_uploaded_files() {
    let mut device = Device::open();
    let folder = device.add("folder", None);
    let inside = device.file(Some(folder), 1);
    let waiting = device.file(Some(folder), 1);
    let outside = device.file(None, 1);

    device.choose(Mode::Marked, None);
    let dir = device.dir();
    let seen = disk(&dir, device.space, &[&inside, &outside], PLENTY);
    let freed = free_up(&device.store, &seen, &[folder]).unwrap();

    assert!(freed > 0);
    assert!(!device.present(&inside));
    assert!(device.present(&waiting) && device.present(&outside));
}
