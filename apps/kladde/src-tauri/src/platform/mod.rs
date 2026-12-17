pub mod app_lifecycle;

#[cfg(target_os = "macos")]
pub mod app_menu;
pub mod app_shortcuts;
pub mod continued_processing;
pub mod haptic;
pub mod ios_navigation_bars;
pub mod keychain;
pub mod menu_bar;
pub mod storage;

#[cfg(target_os = "macos")]
pub mod navigation_gestures;
pub mod web_links;

pub const MAIN_WINDOW: &str = "main";
const PRINT_FAILED: &str = "print_failed";

#[tauri::command]
pub fn platform() -> &'static str {
    std::env::consts::OS
}

#[cfg(target_os = "macos")]
#[tauri::command]
pub fn print_page(window: tauri::WebviewWindow) -> Result<(), String> {
    window.print().map_err(|_| PRINT_FAILED.into())
}

#[cfg(not(target_os = "macos"))]
#[tauri::command]
pub fn print_page() -> Result<(), String> {
    Err(PRINT_FAILED.into())
}

#[cfg(target_os = "macos")]
pub fn show_main_window(app: &tauri::AppHandle) -> Option<tauri::WebviewWindow> {
    use tauri::Manager;

    let window = app.get_webview_window(MAIN_WINDOW)?;
    let _ = app.set_activation_policy(tauri::ActivationPolicy::Regular);
    let _ = window.unminimize();
    let _ = window.show();
    let _ = window.set_focus();

    Some(window)
}
