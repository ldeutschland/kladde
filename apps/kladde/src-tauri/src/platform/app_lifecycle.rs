use std::sync::{
    OnceLock,
    atomic::{AtomicBool, AtomicUsize, Ordering},
};

use tauri::AppHandle;

static APP: OnceLock<AppHandle> = OnceLock::new();
static AWAY: AtomicBool = AtomicBool::new(false);
static QUITTING: AtomicBool = AtomicBool::new(false);
static CATCHING_UP: AtomicUsize = AtomicUsize::new(0);

const QUIT_PUSH_LIMIT: std::time::Duration = std::time::Duration::from_secs(5);

#[cfg(any(target_os = "ios", target_os = "macos"))]
type Signal = extern "C" fn();

type NetworkSignal = extern "C" fn(u32);

const ONLINE: u32 = 1;
const EXPENSIVE: u32 = 2;
const CONSTRAINED: u32 = 4;
const FIRST: u32 = 8;

unsafe extern "C" {
    fn kladde_watch_network(changed: NetworkSignal) -> bool;

    fn kladde_power_constrained() -> bool;
}

#[cfg(target_os = "ios")]
unsafe extern "C" {
    fn kladde_background_hold(id: u64);

    fn kladde_background_release(id: u64);

    fn kladde_watch_lifecycle(leaving: Signal, returning: Signal) -> bool;

    fn kladde_watch_memory(warned: Signal) -> bool;
}

#[cfg(target_os = "macos")]
unsafe extern "C" {
    fn kladde_watch_wake(woke: Signal) -> bool;
}

#[cfg(target_os = "ios")]
const LEAVING_HOLD: u64 = 0;

#[cfg(target_os = "ios")]
static NEXT_HOLD: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

pub fn start(app: AppHandle) {
    let _ = APP.set(app);

    if !unsafe { kladde_watch_network(network_changed) } {
        eprintln!("Network monitor unavailable");
    }

    #[cfg(target_os = "ios")]
    if !unsafe { kladde_watch_lifecycle(leaving, returning) } {
        eprintln!("Lifecycle monitor unavailable");
    }

    #[cfg(target_os = "ios")]
    if !unsafe { kladde_watch_memory(memory_warning) } {
        eprintln!("Memory monitor unavailable");
    }

    #[cfg(target_os = "macos")]
    if !unsafe { kladde_watch_wake(woke) } {
        eprintln!("Wake monitor unavailable");
    }
}

extern "C" fn network_changed(flags: u32) {
    let online = flags & ONLINE != 0;

    crate::attachments::network::record(online, flags & EXPENSIVE != 0, flags & CONSTRAINED != 0);
    let Some(app) = APP.get() else {
        return;
    };

    crate::attachments::downloads::network_changed(app);

    if !online {
        crate::sync::drive_sync::went_offline(app);
    }

    if online && flags & FIRST == 0 {
        crate::sync::resume(app);
    }
}

#[cfg(target_os = "macos")]
extern "C" fn woke() {
    if let Some(app) = APP.get() {
        crate::sync::resume(app);
    }
}

pub fn away() -> bool {
    AWAY.load(Ordering::Acquire)
}

pub fn pause_requested() -> bool {
    QUITTING.load(Ordering::Acquire) || (away() && CATCHING_UP.load(Ordering::Acquire) == 0)
}

pub struct CatchUp;

impl CatchUp {
    pub fn begin() -> Self {
        CATCHING_UP.fetch_add(1, Ordering::AcqRel);

        Self
    }
}

impl Drop for CatchUp {
    fn drop(&mut self) {
        CATCHING_UP.fetch_sub(1, Ordering::AcqRel);
    }
}

pub fn quit(app: &AppHandle) {
    use tauri::Manager;

    if QUITTING.swap(true, Ordering::AcqRel) {
        return;
    }

    for window in app.webview_windows().into_values() {
        let _ = window.hide();
    }

    let app = app.clone();

    tauri::async_runtime::spawn(async move {
        if crate::attachments::network::current().online {
            let pushing = crate::sync::document_sync::push_pending(&app);
            let _ = tokio::time::timeout(QUIT_PUSH_LIMIT, pushing).await;
        }

        app.exit(0);
    });
}

pub fn power_constrained() -> bool {
    unsafe { kladde_power_constrained() }
}

pub fn derive_allowed(away: bool, constrained: bool) -> bool {
    !away && !constrained
}

pub fn may_derive() -> bool {
    cfg!(not(target_os = "ios")) || derive_allowed(away(), power_constrained())
}

#[cfg(target_os = "ios")]
extern "C" fn leaving() {
    AWAY.store(true, Ordering::Release);
    crate::attachments::pdf_documents::forget_all();
    crate::local_ai::release();
    crate::local_ai::semantic::leave();
    let hold = Hold::adopted();
    let Some(app) = APP.get().cloned() else {
        return;
    };

    tauri::async_runtime::spawn(async move {
        let _hold = hold;
        let publishing = app.clone();

        let _ = tauri::async_runtime::spawn_blocking(move || {
            crate::capture::share_catalog::publish(&publishing)
        })
        .await;

        crate::sync::document_sync::push_pending(&app).await;
        trim_database_log(&app);
        crate::attachments::background_uploads::leave(app).await;
    });
}

#[cfg(target_os = "ios")]
extern "C" fn memory_warning() {
    crate::attachments::pdf_documents::forget_all();
    crate::attachments::plain_parts::forget_recent();
    crate::local_ai::release();
}

#[cfg(target_os = "ios")]
fn trim_database_log(app: &AppHandle) {
    use tauri::Manager;

    app.state::<crate::notebook::vault::Vault>().trim_log(app);
}

#[cfg(target_os = "ios")]
extern "C" fn returning() {
    AWAY.store(false, Ordering::Release);
    crate::local_ai::semantic::come_back();
    crate::attachments::transfers::hold_back(false);
    crate::attachments::search_index::wake();

    crate::attachments::background_uploads::take_back();

    if let Some(app) = APP.get() {
        crate::sync::resume(app);
    }
}

#[cfg(not(target_os = "ios"))]
pub struct Hold;

#[cfg(not(target_os = "ios"))]
impl Hold {
    pub fn new() -> Self {
        Self
    }
}

#[cfg(target_os = "ios")]
pub struct Hold(u64);

#[cfg(target_os = "ios")]
impl Hold {
    pub fn new() -> Self {
        let id = NEXT_HOLD.fetch_add(1, std::sync::atomic::Ordering::Relaxed);

        unsafe { kladde_background_hold(id) };

        Self(id)
    }

    fn adopted() -> Self {
        Self(LEAVING_HOLD)
    }
}

#[cfg(target_os = "ios")]
impl Drop for Hold {
    fn drop(&mut self) {
        unsafe { kladde_background_release(self.0) };
    }
}
