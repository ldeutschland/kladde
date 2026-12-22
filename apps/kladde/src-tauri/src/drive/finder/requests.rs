use crate::drive::import::Picked;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex},
    time::Duration,
};

use tauri::{AppHandle, Emitter};
use tokio::sync::oneshot;
use uuid::Uuid;

const EVENT: &str = "drive-finder";
const CLAIM_LIMIT: Duration = Duration::from_secs(45);
const ANSWER_LIMIT: Duration = Duration::from_secs(6 * 60 * 60);
const MAX_WAITING: usize = 256;
pub const NOT_READY: &str = "notReady";
pub const BUSY: &str = "busy";
pub const FAILED: &str = "failed";
const WINDOW_ERRORS: [&str; 5] = ["notFound", "invalid", "tooLarge", "noRoom", NOT_READY];

static DESK: LazyLock<Mutex<Desk>> = LazyLock::new(Mutex::default);

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "action", rename_all = "camelCase")]
pub enum Change {
    CreateFolder {
        parent: Option<Uuid>,
        name: String,
    },
    CreateFile {
        parent: Option<Uuid>,
        picked: Picked,
    },
    Update {
        id: Uuid,
        name: Option<String>,
        moved: bool,
        parent: Option<Uuid>,
        picked: Option<Picked>,
        base: Option<Uuid>,
    },
    Trash {
        id: Uuid,
    },
    Restore {
        id: Uuid,
        parent: Option<Uuid>,
        name: Option<String>,
    },
    Erase {
        id: Uuid,
    },
}

#[derive(Clone, Serialize)]
pub struct Request {
    request: u64,
    #[serde(flatten)]
    change: Change,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reply {
    ok: bool,
    #[serde(default)]
    item: Option<Uuid>,
    #[serde(default)]
    error: String,
}

type Outcome = Result<Option<Uuid>, String>;

#[derive(Default)]
struct Desk {
    issued: u64,
    waiting: Vec<Request>,
    callers: HashMap<u64, oneshot::Sender<Outcome>>,
}

impl Desk {
    fn claimed(&self) -> Vec<u64> {
        let is_waiting = |id: u64| self.waiting.iter().any(|waiting| waiting.request == id);

        self.callers
            .keys()
            .copied()
            .filter(|id| !is_waiting(*id))
            .collect()
    }
}

fn queued(change: Change) -> Option<(u64, oneshot::Receiver<Outcome>)> {
    let mut desk = DESK.lock().ok()?;

    if desk.callers.len() >= MAX_WAITING {
        return None;
    }

    let (send, receive) = oneshot::channel();

    desk.issued += 1;
    let id = desk.issued;

    desk.waiting.push(Request {
        request: id,
        change,
    });
    desk.callers.insert(id, send);

    Some((id, receive))
}

fn finish(id: u64, outcome: Outcome) {
    let caller = DESK.lock().ok().and_then(|mut desk| {
        desk.waiting.retain(|waiting| waiting.request != id);

        desk.callers.remove(&id)
    });

    if let Some(caller) = caller {
        let _ = caller.send(outcome);
    }
}

pub fn give_up_claimed() {
    let claimed = DESK.lock().map(|desk| desk.claimed()).unwrap_or_default();

    for id in claimed {
        finish(id, Err(NOT_READY.into()));
    }
}

fn is_unclaimed(id: u64) -> bool {
    DESK.lock()
        .is_ok_and(|desk| desk.waiting.iter().any(|waiting| waiting.request == id))
}

fn give_up_unclaimed(id: u64) {
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(CLAIM_LIMIT).await;

        if is_unclaimed(id) {
            finish(id, Err(NOT_READY.into()));
        }
    });
}

pub async fn ask(app: &AppHandle, change: Change) -> Outcome {
    let (id, answer) = queued(change).ok_or(BUSY)?;
    let _ = app.emit(EVENT, ());

    give_up_unclaimed(id);

    match tokio::time::timeout(ANSWER_LIMIT, answer).await {
        Ok(Ok(outcome)) => outcome,
        _ => {
            finish(id, Err(FAILED.into()));

            Err(FAILED.into())
        }
    }
}

#[tauri::command]
pub fn drive_finder_requests() -> Vec<Request> {
    DESK.lock()
        .map(|mut desk| std::mem::take(&mut desk.waiting))
        .unwrap_or_default()
}

#[tauri::command]
pub fn drive_finder_reply(request: u64, reply: Reply) {
    let outcome = match reply.ok {
        true => Ok(reply.item),
        false if WINDOW_ERRORS.contains(&reply.error.as_str()) => Err(reply.error),
        false => Err(FAILED.into()),
    };

    finish(request, outcome);
}

#[cfg(test)]
mod tests;
