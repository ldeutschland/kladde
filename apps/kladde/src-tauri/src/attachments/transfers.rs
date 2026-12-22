use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{
        Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use tauri::{AppHandle, Emitter};
use uuid::Uuid;

const EVENT: &str = "transfer-progress";
const EMIT_EVERY: Duration = Duration::from_millis(250);
const MAX_LISTED: usize = 200;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Direction {
    Up,
    Down,
}

#[derive(Clone, Copy)]
struct Part {
    space: Uuid,
    doc: Uuid,
    size: u64,
    sent: u64,
    held: bool,
}

impl Part {
    fn finished(&self) -> bool {
        self.sent >= self.size
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Planned {
    pub part: Uuid,
    pub doc: Uuid,
    pub size: u64,
    pub held: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct FileTransfer {
    pub space: Uuid,
    pub doc: Uuid,
    pub direction: Direction,
    pub done: u64,
    pub total: u64,
}

impl FileTransfer {
    fn moving(&self) -> bool {
        self.done > 0 && self.done < self.total
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Overview {
    pub files: Vec<FileTransfer>,
    pub more: usize,
    pub done: u64,
    pub total: u64,
    pub paused: bool,
    pub problem: Option<&'static str>,
}

type Key = (Direction, Uuid);
type File = (Direction, Uuid, Uuid);

#[derive(Default)]
pub(super) struct Ledger {
    parts: BTreeMap<Key, Part>,
    finished: BTreeMap<Direction, u64>,
}

impl Ledger {
    pub(super) fn expect(&mut self, key: Key, space: Uuid, doc: Uuid, size: u64) {
        let part = Part {
            space,
            doc,
            size,
            sent: 0,
            held: false,
        };

        self.parts.insert(key, part);
    }

    pub(super) fn plan(&mut self, direction: Direction, space: Uuid, planned: &[Planned]) {
        let docs = planned.iter().map(|wanted| wanted.doc).collect();

        self.keep_files(direction, space, &docs);
        self.parts.retain(|(moving, _), part| {
            *moving != direction || part.space != space || part.finished()
        });

        for wanted in planned {
            let part = Part {
                space,
                doc: wanted.doc,
                size: wanted.size,
                sent: 0,
                held: wanted.held,
            };

            self.parts.insert((direction, wanted.part), part);
        }

        self.close_idle();
    }

    pub(super) fn advance(&mut self, key: Key, bytes: u64) {
        if let Some(part) = self.parts.get_mut(&key) {
            part.sent = part.sent.saturating_add(bytes).min(part.size);
        }
    }

    pub(super) fn restart(&mut self, key: Key) {
        if let Some(part) = self.parts.get_mut(&key) {
            part.sent = 0;
        }
    }

    pub(super) fn finish(&mut self, key: Key) {
        let Some(part) = self.parts.get_mut(&key) else {
            return;
        };

        part.sent = part.size;
        let file = (key.0, part.space, part.doc);

        if self.files_parts(file).all(|part| part.finished()) {
            self.complete(file);
        }
    }

    fn complete(&mut self, file: File) {
        let bytes: u64 = self.files_parts(file).map(|part| part.size).sum();

        *self.finished.entry(file.0).or_default() += bytes;
        self.parts.retain(|key, part| file_of(key, part) != file);
        self.close_idle();
    }

    pub(super) fn abandon(&mut self, key: Key) {
        self.parts.remove(&key);
        self.close_idle();
    }

    pub(super) fn abandon_all(&mut self, direction: Direction) {
        self.parts.retain(|(moving, _), _| *moving != direction);
        self.close_idle();
    }

    pub(super) fn keep_files(&mut self, direction: Direction, space: Uuid, docs: &BTreeSet<Uuid>) {
        self.parts.retain(|(moving, _), part| {
            *moving != direction || part.space != space || docs.contains(&part.doc)
        });
    }

    pub(super) fn drop_file(&mut self, direction: Direction, space: Uuid, doc: Uuid) {
        self.parts
            .retain(|key, part| file_of(key, part) != (direction, space, doc));
        self.close_idle();
    }

    fn close_idle(&mut self) {
        let parts = &self.parts;

        self.finished
            .retain(|direction, _| has_parts(parts, *direction));
    }

    fn files_parts(&self, file: File) -> impl Iterator<Item = &Part> {
        self.parts
            .iter()
            .filter(move |(key, part)| file_of(key, part) == file)
            .map(|(_, part)| part)
    }

    pub(super) fn overview(&self, paused: bool) -> Overview {
        let finished: u64 = self.finished.values().sum();
        let sent: u64 = self.parts.values().map(|part| part.sent).sum();
        let size: u64 = self.parts.values().map(|part| part.size).sum();

        listed(
            self.moving_files(),
            finished + sent,
            finished + size,
            paused,
        )
    }

    fn moving_files(&self) -> Vec<FileTransfer> {
        let mut files: BTreeMap<File, FileTransfer> = BTreeMap::new();

        for (key, part) in self.parts.iter().filter(|(_, part)| !part.held) {
            let entry = files.entry(file_of(key, part)).or_insert(FileTransfer {
                space: part.space,
                doc: part.doc,
                direction: key.0,
                done: 0,
                total: 0,
            });

            entry.done += part.sent;
            entry.total += part.size;
        }

        files.into_values().collect()
    }
}

fn file_of(key: &Key, part: &Part) -> File {
    (key.0, part.space, part.doc)
}

fn has_parts(parts: &BTreeMap<Key, Part>, direction: Direction) -> bool {
    parts
        .range((direction, Uuid::nil())..=(direction, Uuid::max()))
        .next()
        .is_some()
}

fn listed(mut files: Vec<FileTransfer>, done: u64, total: u64, paused: bool) -> Overview {
    files.sort_by_key(|file| !file.moving());
    let more = files.len().saturating_sub(MAX_LISTED);

    files.truncate(MAX_LISTED);

    Overview {
        files,
        more,
        done,
        total,
        paused,
        problem: None,
    }
}

static LEDGER: Mutex<Ledger> = Mutex::new(Ledger {
    parts: BTreeMap::new(),
    finished: BTreeMap::new(),
});
static EMITTED: Mutex<Option<Instant>> = Mutex::new(None);
static PAUSED: AtomicBool = AtomicBool::new(false);
static HELD_BACK: AtomicBool = AtomicBool::new(false);
static PROBLEMS: Mutex<BTreeMap<Uuid, &'static str>> = Mutex::new(BTreeMap::new());
static DOWNLOAD_PROBLEM: Mutex<Option<&'static str>> = Mutex::new(None);
static APP: OnceLock<AppHandle> = OnceLock::new();

pub fn attach(app: &AppHandle) {
    let _ = APP.set(app.clone());
}

pub fn paused() -> bool {
    PAUSED.load(Ordering::SeqCst)
}

pub(super) fn set_paused(paused: bool) {
    PAUSED.store(paused, Ordering::SeqCst);
    changed(true);
}

fn record(force: bool, work: impl FnOnce(&mut Ledger)) {
    if let Ok(mut ledger) = LEDGER.lock() {
        work(&mut ledger);
    }

    changed(force);
}

pub fn hold_back(on: bool) {
    HELD_BACK.store(on, Ordering::SeqCst);
}

pub fn halted() -> bool {
    paused() || HELD_BACK.load(Ordering::SeqCst)
}

fn upload_problem() -> Option<&'static str> {
    PROBLEMS.lock().ok()?.values().next().copied()
}

pub fn troubled_spaces() -> Vec<Uuid> {
    PROBLEMS
        .lock()
        .map(|problems| problems.keys().copied().collect())
        .unwrap_or_default()
}

pub fn set_problem(space: Uuid, problem: Option<&'static str>) -> bool {
    let Ok(mut problems) = PROBLEMS.lock() else {
        return false;
    };

    let before = match problem {
        Some(kind) => problems.insert(space, kind),
        None => problems.remove(&space),
    };

    drop(problems);

    if before.is_none() && problem.is_none() {
        return false;
    }

    changed(true);

    true
}

pub fn set_download_problem(problem: Option<&'static str>) {
    let Ok(mut shown) = DOWNLOAD_PROBLEM.lock() else {
        return;
    };

    if *shown == problem {
        return;
    }

    *shown = problem;
    drop(shown);
    changed(true);
}

fn download_problem() -> Option<&'static str> {
    DOWNLOAD_PROBLEM.lock().ok().and_then(|problem| *problem)
}

pub fn overview() -> Overview {
    let overview = LEDGER
        .lock()
        .map(|ledger| ledger.overview(paused()))
        .unwrap_or_default();

    Overview {
        problem: upload_problem().or_else(download_problem),
        ..overview
    }
}

fn due(force: bool) -> bool {
    let Ok(mut emitted) = EMITTED.lock() else {
        return false;
    };

    if !force && emitted.is_some_and(|at| at.elapsed() < EMIT_EVERY) {
        return false;
    }

    *emitted = Some(Instant::now());

    true
}

fn changed(force: bool) {
    let Some(app) = APP.get() else {
        return;
    };

    if due(force) {
        let _ = app.emit(EVENT, overview());
    }
}

pub fn expect(direction: Direction, space: Uuid, doc: Uuid, part: Uuid, size: u64) {
    record(false, |ledger| {
        ledger.expect((direction, part), space, doc, size)
    });
}

pub fn advance(direction: Direction, part: Uuid, bytes: usize) {
    record(false, |ledger| {
        ledger.advance((direction, part), bytes as u64)
    });
}

pub fn abandon_all(direction: Direction) {
    record(true, |ledger| ledger.abandon_all(direction));
}

pub fn plan(direction: Direction, space: Uuid, planned: &[Planned]) {
    record(true, |ledger| ledger.plan(direction, space, planned));
}

pub fn drop_file(direction: Direction, space: Uuid, doc: Uuid) {
    record(true, |ledger| ledger.drop_file(direction, space, doc));
}

pub struct Expected {
    direction: Direction,
    parts: Vec<Uuid>,
}

impl Expected {
    pub fn new(direction: Direction, space: Uuid, doc: Uuid, parts: Vec<Uuid>, size: u64) -> Self {
        for part in &parts {
            expect(direction, space, doc, *part, size);
        }

        Self { direction, parts }
    }
}

impl Drop for Expected {
    fn drop(&mut self) {
        let direction = self.direction;

        record(true, |ledger| {
            for part in &self.parts {
                ledger.abandon((direction, *part));
            }
        });
    }
}

pub struct Watched {
    key: Key,
    finished: bool,
    owned: bool,
}

impl Watched {
    pub fn new(direction: Direction, space: Uuid, doc: Uuid, part: Uuid, size: u64) -> Self {
        expect(direction, space, doc, part, size);

        Self {
            key: (direction, part),
            finished: false,
            owned: true,
        }
    }

    pub fn existing(direction: Direction, part: Uuid) -> Self {
        Self {
            key: (direction, part),
            finished: false,
            owned: false,
        }
    }

    pub fn part(&self) -> Uuid {
        self.key.1
    }

    pub fn advance(&self, bytes: usize) {
        advance(self.key.0, self.key.1, bytes);
    }

    pub fn restart(&self) {
        record(false, |ledger| ledger.restart(self.key));
    }

    pub fn finish(mut self) {
        self.finished = true;
        record(true, |ledger| ledger.finish(self.key));
    }
}

impl Drop for Watched {
    fn drop(&mut self) {
        if self.finished {
            return;
        }

        match self.owned {
            true => record(true, |ledger| ledger.abandon(self.key)),
            false => record(true, |ledger| ledger.restart(self.key)),
        }
    }
}

#[tauri::command]
pub fn transfers() -> Overview {
    overview()
}

#[cfg(test)]
mod tests;
