use tauri::{AppHandle, Emitter};

static APP: std::sync::OnceLock<AppHandle> = std::sync::OnceLock::new();

pub fn register(app: AppHandle) {
    unsafe extern "C" {
        fn kladde_register_capture(notify: extern "C" fn()) -> bool;
    }

    extern "C" fn notify() {
        if let Some(window) = APP.get().and_then(crate::platform::show_main_window) {
            let _ = window.emit("quick-capture", ());
        }
    }

    let _ = APP.set(app);

    if !unsafe { kladde_register_capture(notify) } {
        eprintln!("Quick capture shortcut unavailable");
    }
}
