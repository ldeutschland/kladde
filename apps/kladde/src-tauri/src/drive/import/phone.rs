use super::{
    Picks, UNAVAILABLE, extension_media,
    private::{abandon, prepared_root, privately_picked},
    private_root, remember,
};

use std::{
    ffi::{CStr, CString, c_char},
    sync::Mutex,
};

use tokio::sync::oneshot;

const BUSY: &str = "Picker busy";

type PickedFiles = extern "C" fn(*const c_char);
type Opener = unsafe extern "C" fn(*const c_char, PickedFiles);

unsafe extern "C" {
    fn kladde_pick_photos(folder: *const c_char, done: PickedFiles);

    fn kladde_pick_documents(folder: *const c_char, done: PickedFiles);

    fn kladde_scan_document(folder: *const c_char, done: PickedFiles);

    fn kladde_can_scan() -> bool;
}

pub enum Sheet {
    Photos,
    Documents,
    Scan,
}

static WAITING: Mutex<Option<oneshot::Sender<Vec<String>>>> = Mutex::new(None);

fn opener(sheet: Sheet) -> Opener {
    match sheet {
        Sheet::Photos => kladde_pick_photos,
        Sheet::Documents => kladde_pick_documents,
        Sheet::Scan => kladde_scan_document,
    }
}

fn reported(json: *const c_char) -> Vec<String> {
    if json.is_null() {
        return Vec::new();
    }

    let text = unsafe { CStr::from_ptr(json) }.to_string_lossy();

    serde_json::from_str(&text).unwrap_or_default()
}

fn left_behind(paths: Vec<String>) {
    if let Ok(root) = private_root().canonicalize() {
        abandon(&root, &paths);
    }
}

extern "C" fn picked(json: *const c_char) {
    let paths = reported(json);
    let waiting = WAITING.lock().ok().and_then(|mut slot| slot.take());

    match waiting {
        Some(waiting) => {
            if let Err(paths) = waiting.send(paths) {
                left_behind(paths);
            }
        }
        None => left_behind(paths),
    }
}

fn wait_for_pick() -> Result<oneshot::Receiver<Vec<String>>, String> {
    let mut slot = WAITING.lock().map_err(|_| UNAVAILABLE)?;

    if slot.as_ref().is_some_and(|waiting| !waiting.is_closed()) {
        return Err(BUSY.into());
    }

    let (send, receive) = oneshot::channel();

    slot.replace(send);

    Ok(receive)
}

pub async fn pick(sheet: Sheet) -> Result<Picks, String> {
    let root = prepared_root(&private_root())?;
    let folder = CString::new(root.to_str().ok_or(UNAVAILABLE)?).map_err(|_| UNAVAILABLE)?;
    let receive = wait_for_pick()?;

    unsafe { opener(sheet)(folder.as_ptr(), picked) };

    let paths = receive.await.map_err(|_| UNAVAILABLE)?;
    let chosen = paths.len();
    let found = tauri::async_runtime::spawn_blocking(move || privately_picked(&root, &paths))
        .await
        .map_err(|_| UNAVAILABLE)?;

    Ok(Picks {
        missed: chosen.saturating_sub(found.len()),
        files: remember(found, extension_media)?,
    })
}

pub fn can_scan() -> bool {
    unsafe { kladde_can_scan() }
}
