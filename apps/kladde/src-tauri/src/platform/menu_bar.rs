use serde::{Deserialize, Serialize};
use std::sync::{
    LazyLock, Mutex, OnceLock,
    atomic::{AtomicBool, Ordering},
};

use tauri::AppHandle;

const MAX_LABEL_CHARS: usize = 300;
const INVALID: &str = "invalid";

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Labels {
    open: String,
    reveal: String,
    quit: String,
    idle: String,
    transferring: String,
    paused: String,
    closed: String,
}

impl Labels {
    fn is_valid(&self) -> bool {
        [
            &self.open,
            &self.reveal,
            &self.quit,
            &self.idle,
            &self.transferring,
            &self.paused,
            &self.closed,
        ]
        .into_iter()
        .all(|text| is_label(text))
    }
}

static APP: OnceLock<AppHandle> = OnceLock::new();
static LABELS: LazyLock<Mutex<Option<Labels>>> = LazyLock::new(Mutex::default);
static SHOWN: AtomicBool = AtomicBool::new(false);

fn is_label(text: &str) -> bool {
    let length = text.chars().count();

    !text.trim().is_empty() && length <= MAX_LABEL_CHARS && !text.chars().any(char::is_control)
}

fn labels() -> Option<Labels> {
    LABELS.lock().ok()?.clone()
}

pub fn closed_reason() -> Option<String> {
    labels().map(|labels| labels.closed)
}

pub fn start(app: AppHandle) {
    let _ = APP.set(app);
}

pub fn refresh() {
    let wanted = crate::drive::finder::keeps_running().then(labels).flatten();
    let shown = wanted.as_ref().is_some_and(native::show);

    if !shown {
        native::hide();
    }

    SHOWN.store(shown, Ordering::SeqCst);
}

pub fn is_shown() -> bool {
    SHOWN.load(Ordering::SeqCst)
}

pub fn window_hidden(app: &AppHandle) {
    if is_shown() {
        native::leave_dock(app);
    }
}

#[tauri::command]
pub fn menu_bar_labels(labels: Labels) -> Result<(), String> {
    if !labels.is_valid() {
        return Err(INVALID.into());
    }

    *LABELS.lock().map_err(|_| INVALID)? = Some(labels);
    refresh();

    Ok(())
}

#[cfg(target_os = "macos")]
mod native {
    use super::{APP, Labels};
    use crate::attachments::transfers;
    use std::ffi::{CString, c_char};
    use tauri::{ActivationPolicy, AppHandle};

    const OPEN: i32 = 1;
    const REVEAL: i32 = 2;
    const QUIT: i32 = 3;
    const IDLE: i32 = 0;
    const TRANSFERRING: i32 = 1;
    const PAUSED: i32 = 2;

    unsafe extern "C" {
        fn kladde_menu_bar_show(
            labels: *const c_char,
            chosen: extern "C" fn(i32),
            transfers: extern "C" fn() -> i32,
        );

        fn kladde_menu_bar_hide();
    }

    extern "C" fn chosen(action: i32) {
        let Some(app) = APP.get() else {
            return;
        };

        match action {
            OPEN => {
                crate::platform::show_main_window(app);
            }
            REVEAL => crate::drive::finder::drive_finder_reveal(),
            QUIT => crate::platform::app_lifecycle::quit(app),
            _ => {}
        }
    }

    extern "C" fn transfer_state() -> i32 {
        let overview = transfers::overview();

        if overview.paused {
            return PAUSED;
        }

        if overview.done < overview.total {
            return TRANSFERRING;
        }

        IDLE
    }

    pub fn show(labels: &Labels) -> bool {
        let encoded = serde_json::to_string(labels)
            .ok()
            .and_then(|json| CString::new(json).ok());
        let Some(encoded) = encoded else {
            return false;
        };

        unsafe { kladde_menu_bar_show(encoded.as_ptr(), chosen, transfer_state) };

        true
    }

    pub fn hide() {
        unsafe { kladde_menu_bar_hide() };
    }

    pub fn leave_dock(app: &AppHandle) {
        let _ = app.set_activation_policy(ActivationPolicy::Accessory);
    }
}

#[cfg(not(target_os = "macos"))]
mod native {
    use super::Labels;
    use tauri::AppHandle;

    pub fn show(_: &Labels) -> bool {
        false
    }

    pub fn hide() {}

    pub fn leave_dock(_: &AppHandle) {}
}
