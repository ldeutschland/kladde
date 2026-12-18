use super::{native, with_running};
use crate::notebook::vault::Vault;
use kladde_store::Store;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Manager};
use uuid::Uuid;

pub const CHOICES: [u32; 4] = [0, 7, 30, 90];
const DEFAULT_DAYS: u32 = 30;
const SETTING: &str = "drive-finder-evict";
const SECONDS_PER_DAY: i64 = 24 * 60 * 60;
const REGULAR: Pace = Pace {
    day: SECONDS_PER_DAY,
    first: Duration::from_secs(2 * 60),
    pause: Duration::from_secs(60 * 60),
};

const BATCH: u32 = 200;
const INVALID: &str = "Invalid setting";

struct Pace {
    day: i64,
    first: Duration,
    pause: Duration,
}

#[cfg(feature = "native-acceptance")]
fn pace() -> Pace {
    const QUICK_PAUSE: Duration = Duration::from_secs(15);
    let day = std::env::var("KLADDE_QA_FINDER_DAY_SECONDS")
        .ok()
        .and_then(|value| value.parse::<i64>().ok());

    day.map_or(REGULAR, |seconds| Pace {
        day: seconds.clamp(1, SECONDS_PER_DAY),
        first: QUICK_PAUSE,
        pause: QUICK_PAUSE,
    })
}

#[cfg(not(feature = "native-acceptance"))]
fn pace() -> Pace {
    REGULAR
}

enum Outcome {
    Keep,
    Forget,
    Evict,
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs() as i64)
}

pub fn chosen(stored: Option<&[u8]>) -> u32 {
    stored
        .and_then(|bytes| std::str::from_utf8(bytes).ok())
        .and_then(|text| text.parse().ok())
        .filter(|days| CHOICES.contains(days))
        .unwrap_or(DEFAULT_DAYS)
}

pub fn days(store: &Store) -> Result<u32, kladde_store::Error> {
    Ok(chosen(store.state(SETTING)?.as_deref()))
}

pub fn set_days(app: &AppHandle, days: u32) -> Result<(), String> {
    if !CHOICES.contains(&days) {
        return Err(INVALID.into());
    }

    app.state::<Vault>().access(app, |store| {
        store.set_state(SETTING, days.to_string().as_bytes())
    })
}

pub fn idle_before(now: i64, days: u32, day: i64) -> Option<i64> {
    (days > 0).then(|| now - i64::from(days) * day)
}

pub fn note_use(app: &AppHandle, doc: Uuid) {
    let Some(space) = with_running(|running| running.space) else {
        return;
    };

    let _ = app
        .state::<Vault>()
        .access(app, |store| store.note_finder_use(space, doc, now()));
}

fn idle(app: &AppHandle, space: Uuid) -> Vec<Uuid> {
    let found = app.state::<Vault>().read(app, |store| {
        match idle_before(now(), days(store)?, pace().day) {
            Some(before) => store.finder_idle(space, before, BATCH),
            None => Ok(Vec::new()),
        }
    });

    found.unwrap_or_default()
}

fn outcome_for(doc: Uuid) -> Outcome {
    let item = with_running(|running| running.journal.item(doc).cloned()).flatten();

    match item {
        None => Outcome::Forget,
        Some(item) if item.kept || !item.uploaded => Outcome::Keep,
        Some(_) => Outcome::Evict,
    }
}

async fn settle(app: &AppHandle, space: Uuid, doc: Uuid) {
    let forget = match outcome_for(doc) {
        Outcome::Keep => false,
        Outcome::Forget => true,
        Outcome::Evict => native::evict(doc).await,
    };

    let _ = app.state::<Vault>().access(app, |store| match forget {
        true => store.forget_finder_use(doc),
        false => store.note_finder_use(space, doc, now()),
    });
}

async fn pass(app: &AppHandle) {
    let Some(space) = with_running(|running| running.space) else {
        return;
    };

    for doc in idle(app, space) {
        settle(app, space, doc).await;
    }
}

pub async fn run(app: AppHandle) {
    tokio::time::sleep(pace().first).await;

    loop {
        pass(&app).await;
        tokio::time::sleep(pace().pause).await;
    }
}

#[cfg(test)]
mod tests;
