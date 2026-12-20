use serde::Serialize;
use std::{
    collections::BTreeMap,
    sync::Mutex,
    time::{Duration, Instant},
};

use tauri::{AppHandle, Emitter};
use uuid::Uuid;

const EVENT: &str = "sync-progress";
const EMIT_EVERY: Duration = Duration::from_millis(200);

#[derive(Clone, Copy, Serialize)]
struct SpaceProgress {
    space: Uuid,
    syncing: bool,
    done: usize,
    total: usize,
}

struct Tracked {
    progress: SpaceProgress,
    emitted: Instant,
}

static SPACES: Mutex<BTreeMap<Uuid, Tracked>> = Mutex::new(BTreeMap::new());

fn publish(app: &AppHandle, space: Uuid, forced: bool, change: impl FnOnce(&mut SpaceProgress)) {
    let Ok(mut spaces) = SPACES.lock() else {
        return;
    };

    let tracked = spaces.entry(space).or_insert_with(|| Tracked {
        progress: SpaceProgress {
            space,
            syncing: true,
            done: 0,
            total: 0,
        },
        emitted: Instant::now(),
    });

    change(&mut tracked.progress);

    if !forced && tracked.emitted.elapsed() < EMIT_EVERY {
        return;
    }

    tracked.emitted = Instant::now();
    let shown = tracked.progress;

    if !shown.syncing {
        spaces.remove(&space);
    }

    drop(spaces);
    let _ = app.emit(EVENT, shown);
}

pub fn started(app: &AppHandle, space: Uuid) {
    publish(app, space, true, |progress| {
        *progress = SpaceProgress {
            space,
            syncing: true,
            done: 0,
            total: 0,
        };
    });
}

pub fn expect(app: &AppHandle, space: Uuid, docs: usize) {
    publish(app, space, true, |progress| {
        progress.total = progress.total.saturating_add(docs);
    });
}

pub fn advanced(app: &AppHandle, space: Uuid) {
    publish(app, space, false, |progress| {
        progress.done = progress.done.saturating_add(1).min(progress.total);
    });
}

pub fn finished(app: &AppHandle, space: Uuid) {
    publish(app, space, true, |progress| {
        progress.syncing = false;
        progress.done = progress.total;
    });
}
