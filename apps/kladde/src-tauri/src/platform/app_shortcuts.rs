use crate::notebook::vault::Vault;
use kladde_store::{Error, Note, Store};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    ffi::{CStr, CString, c_char, c_void},
    sync::{LazyLock, Mutex, OnceLock},
    time::Duration,
};

use tauri::{AppHandle, Emitter, Manager};
use uuid::Uuid;

type Done = extern "C" fn(*mut c_void, *const c_char);
type Runner = extern "C" fn(*const c_char, *mut c_void, Done);

unsafe extern "C" {
    fn kladde_app_shortcuts_register(run: Runner);
}

const EVENT: &str = "app-shortcut";
const ANSWER_LIMIT: Duration = Duration::from_secs(25);
const MAX_REQUEST_BYTES: usize = 1024 * 1024;
const MAX_REPLY_BYTES: usize = 64 * 1024;
const MAX_TEXT_CHARS: usize = 100_000;
const MAX_TITLE_CHARS: usize = 200;
const MAX_QUERY_CHARS: usize = 200;
const MAX_FOUND: usize = 50;
const MAX_WAITING: usize = 32;
const PAGE_KINDS: [&str; 3] = ["page", "row", "database"];
const OPENED_SPACE: &str = "opened";
const INVALID: &str = "invalid";
const BUSY: &str = "busy";
const TIMEOUT: &str = "timeout";
const NOT_FOUND: &str = "notFound";
const NOT_READY: &str = "notReady";
const FAILED: &str = "failed";
const WINDOW_ERRORS: [&str; 3] = [NOT_FOUND, NOT_READY, INVALID];

static APP: OnceLock<AppHandle> = OnceLock::new();
static DESK: LazyLock<Mutex<Desk>> = LazyLock::new(Mutex::default);

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct PageRef {
    space: Uuid,
    id: Uuid,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(tag = "action", rename_all = "camelCase", deny_unknown_fields)]
enum Action {
    Spaces,
    FindPages {
        query: String,
        space: Option<Uuid>,
        limit: usize,
    },
    Pages {
        pages: Vec<PageRef>,
    },
    PageText {
        page: PageRef,
    },
    QuickNote {
        text: String,
        space: Option<Uuid>,
    },
    CreatePage {
        title: String,
        text: String,
        space: Option<Uuid>,
    },
    Append {
        page: PageRef,
        text: String,
    },
    OpenPage {
        page: PageRef,
    },
    Search {
        query: String,
    },
    Capture,
    Record,
}

impl Action {
    fn is_valid(&self) -> bool {
        match self {
            Self::FindPages { query, limit, .. } => {
                fits(query, MAX_QUERY_CHARS) && (1..=MAX_FOUND).contains(limit)
            }
            Self::Pages { pages } => pages.len() <= MAX_FOUND,
            Self::QuickNote { text, .. } | Self::Append { text, .. } => {
                !text.trim().is_empty() && fits(text, MAX_TEXT_CHARS)
            }
            Self::CreatePage { title, text, .. } => {
                fits(title, MAX_TITLE_CHARS) && fits(text, MAX_TEXT_CHARS)
            }
            Self::Search { query } => fits(query, MAX_QUERY_CHARS),
            _ => true,
        }
    }

    fn reads(&self) -> bool {
        matches!(
            self,
            Self::Spaces | Self::FindPages { .. } | Self::Pages { .. } | Self::PageText { .. }
        )
    }

    fn shows_app(&self) -> bool {
        matches!(
            self,
            Self::OpenPage { .. } | Self::Search { .. } | Self::Capture | Self::Record
        )
    }
}

fn fits(text: &str, limit: usize) -> bool {
    text.chars().count() <= limit
}

#[derive(Clone, Serialize)]
pub struct Request {
    id: u64,
    #[serde(flatten)]
    action: Action,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reply {
    ok: bool,
    #[serde(default)]
    value: Value,
    #[serde(default)]
    error: String,
}

#[derive(Clone, Copy)]
struct Caller {
    context: usize,
    done: Done,
}

impl Caller {
    fn answer(self, reply: &Value) {
        let text = CString::new(reply.to_string()).unwrap_or_default();

        (self.done)(self.context as *mut c_void, text.as_ptr());
    }
}

#[derive(Default)]
struct Desk {
    issued: u64,
    waiting: Vec<Request>,
    callers: HashMap<u64, Caller>,
}

#[derive(Serialize)]
struct SpaceInfo {
    id: Uuid,
    title: String,
}

#[derive(Serialize)]
struct PageInfo {
    space: Uuid,
    id: Uuid,
    title: String,
    kind: String,
    book: String,
}

pub fn start(app: AppHandle) {
    let _ = APP.set(app);

    unsafe { kladde_app_shortcuts_register(run) };
}

fn success(value: Value) -> Value {
    json!({ "ok": true, "value": value })
}

fn failure(error: &str) -> Value {
    json!({ "ok": false, "error": error })
}

fn parsed(request: *const c_char) -> Option<Action> {
    if request.is_null() {
        return None;
    }

    let bytes = unsafe { CStr::from_ptr(request) }.to_bytes();

    if bytes.len() > MAX_REQUEST_BYTES {
        return None;
    }

    serde_json::from_slice::<Action>(bytes)
        .ok()
        .filter(Action::is_valid)
}

extern "C" fn run(request: *const c_char, context: *mut c_void, done: Done) {
    let caller = Caller {
        context: context as usize,
        done,
    };

    match parsed(request) {
        Some(action) if action.reads() => answer_from_store(action, caller),
        Some(action) => hand_to_window(action, caller),
        None => caller.answer(&failure(INVALID)),
    }
}

fn answer_from_store(action: Action, caller: Caller) {
    tauri::async_runtime::spawn_blocking(move || {
        let reply = match APP.get() {
            Some(app) => stored_reply(app, &action),
            None => failure(FAILED),
        };

        caller.answer(&reply);
    });
}

fn stored_reply(app: &AppHandle, action: &Action) -> Value {
    let found = app
        .state::<Vault>()
        .read(app, |store| stored_answer(store, action));

    match found {
        Ok(Some(value)) => success(value),
        Ok(None) => failure(NOT_FOUND),
        Err(_) => failure(FAILED),
    }
}

fn stored_answer(store: &Store, action: &Action) -> Result<Option<Value>, Error> {
    Ok(match action {
        Action::Spaces => Some(json!({ "spaces": spaces(store)? })),
        Action::FindPages {
            query,
            space,
            limit,
        } => found_pages(store, query, *space, *limit)?.map(|pages| json!({ "pages": pages })),
        Action::Pages { pages } => Some(json!({ "pages": known_pages(store, pages)? })),
        Action::PageText { page } => listed_note(store, page.id)?
            .filter(|note| note.space == page.space)
            .map(|note| json!({ "text": note.body })),
        _ => None,
    })
}

fn spaces(store: &Store) -> Result<Vec<SpaceInfo>, Error> {
    Ok(store
        .spaces()?
        .into_iter()
        .map(|(id, title)| SpaceInfo { id, title })
        .collect())
}

fn listed_note(store: &Store, id: Uuid) -> Result<Option<Note>, Error> {
    Ok(store
        .get(id)?
        .filter(|note| !note.archived && PAGE_KINDS.contains(&note.kind.as_str())))
}

fn page_info(note: Note, books: &HashMap<Uuid, String>) -> Option<PageInfo> {
    let book = books.get(&note.space)?.clone();

    Some(PageInfo {
        space: note.space,
        id: note.id,
        title: note.title,
        kind: note.kind,
        book,
    })
}

fn known_pages(store: &Store, pages: &[PageRef]) -> Result<Vec<PageInfo>, Error> {
    let books: HashMap<Uuid, String> = store.spaces()?.into_iter().collect();
    let mut known = Vec::new();

    for page in pages {
        let note = listed_note(store, page.id)?.filter(|note| note.space == page.space);

        known.extend(note.and_then(|note| page_info(note, &books)));
    }

    Ok(known)
}

fn searched_spaces(store: &Store, wanted: Option<Uuid>) -> Result<Vec<Uuid>, Error> {
    let opened = store
        .state(OPENED_SPACE)?
        .and_then(|bytes| Uuid::from_slice(&bytes).ok());
    let mut spaces: Vec<Uuid> = store.spaces()?.into_iter().map(|(id, _)| id).collect();

    spaces.sort_by_key(|id| Some(*id) != opened);
    spaces.retain(|id| wanted.is_none_or(|space| space == *id));

    Ok(spaces)
}

fn matching_ids(store: &Store, query: &str, wanted: Option<Uuid>) -> Result<Vec<Uuid>, Error> {
    if query.trim().is_empty() {
        return store.recent_pages(wanted, MAX_FOUND as u32);
    }

    let mut ids = Vec::new();

    for space in searched_spaces(store, wanted)? {
        ids.extend(store.search(space, query)?);
    }

    Ok(ids)
}

fn found_pages(
    store: &Store,
    query: &str,
    wanted: Option<Uuid>,
    limit: usize,
) -> Result<Option<Vec<PageInfo>>, Error> {
    let books: HashMap<Uuid, String> = store.spaces()?.into_iter().collect();

    if wanted.is_some_and(|space| !books.contains_key(&space)) {
        return Ok(None);
    }

    let mut found = Vec::new();

    for id in matching_ids(store, query, wanted)? {
        if found.len() == limit {
            break;
        }

        found.extend(listed_note(store, id)?.and_then(|note| page_info(note, &books)));
    }

    Ok(Some(found))
}

fn queued(action: Action, caller: Caller) -> Option<u64> {
    let mut desk = DESK.lock().ok()?;

    if desk.callers.len() >= MAX_WAITING {
        return None;
    }

    desk.issued += 1;
    let id = desk.issued;

    desk.waiting.push(Request { id, action });
    desk.callers.insert(id, caller);

    Some(id)
}

fn announce(shows_app: bool) {
    let Some(app) = APP.get() else {
        return;
    };

    #[cfg(target_os = "macos")]
    if shows_app {
        super::show_main_window(app);
    }

    #[cfg(not(target_os = "macos"))]
    let _ = shows_app;
    let _ = app.emit(EVENT, ());
}

fn hand_to_window(action: Action, caller: Caller) {
    let shows_app = action.shows_app();
    let Some(id) = queued(action, caller) else {
        return caller.answer(&failure(BUSY));
    };

    announce(shows_app);
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(ANSWER_LIMIT).await;
        finish(id, &failure(TIMEOUT));
    });
}

fn finish(id: u64, reply: &Value) {
    let caller = DESK.lock().ok().and_then(|mut desk| {
        desk.waiting.retain(|request| request.id != id);

        desk.callers.remove(&id)
    });

    if let Some(caller) = caller {
        caller.answer(reply);
    }
}

#[tauri::command]
pub fn app_shortcut_requests() -> Vec<Request> {
    DESK.lock()
        .map(|mut desk| std::mem::take(&mut desk.waiting))
        .unwrap_or_default()
}

#[tauri::command]
pub fn app_shortcut_reply(id: u64, reply: Reply) {
    let answer = match reply.ok {
        true => success(reply.value),
        false if WINDOW_ERRORS.contains(&reply.error.as_str()) => failure(&reply.error),
        false => failure(FAILED),
    };

    if answer.to_string().len() > MAX_REPLY_BYTES {
        return finish(id, &failure(FAILED));
    }

    finish(id, &answer);
}
