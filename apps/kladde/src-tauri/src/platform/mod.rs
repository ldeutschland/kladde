pub mod app_lifecycle;
pub mod app_shortcuts;
pub mod continued_processing;
pub mod haptic;
pub mod ios_navigation_bars;
pub mod keychain;
pub mod storage;

#[cfg(target_os = "macos")]
pub mod navigation_gestures;
pub mod web_links;

#[tauri::command]
pub fn platform() -> &'static str {
    std::env::consts::OS
}

#[cfg(target_os = "macos")]
pub fn show_main_window(app: &tauri::AppHandle) -> Option<tauri::WebviewWindow> {
    use tauri::Manager;

    let window = app.get_webview_window("main")?;
    let _ = window.unminimize();
    let _ = window.show();
    let _ = window.set_focus();

    Some(window)
}
