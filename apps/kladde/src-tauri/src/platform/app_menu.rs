use super::{MAIN_WINDOW, menu_bar};
use tauri::{
    AppHandle, Manager, Wry,
    menu::{Menu, MenuEvent, MenuItem, MenuItemKind},
};

const QUIT: &str = "quit";
const QUIT_KEY: &str = "Cmd+Q";

fn replace_quit(app: &AppHandle, menu: &Menu<Wry>) -> tauri::Result<()> {
    let Some(MenuItemKind::Submenu(own)) = menu.items()?.into_iter().next() else {
        return Ok(());
    };

    let Some(MenuItemKind::Predefined(standard)) = own.items()?.into_iter().last() else {
        return Ok(());
    };

    let quit = MenuItem::with_id(app, QUIT, standard.text()?, true, Some(QUIT_KEY))?;

    own.remove(&standard)?;

    own.append(&quit)
}

pub fn build(app: &AppHandle) -> tauri::Result<Menu<Wry>> {
    let menu = Menu::default(app)?;

    replace_quit(app, &menu)?;

    Ok(menu)
}

pub fn chosen(app: &AppHandle, event: MenuEvent) {
    if event.id() != QUIT {
        return;
    }

    if !menu_bar::is_shown() {
        return super::app_lifecycle::quit(app);
    }

    if let Some(window) = app.get_webview_window(MAIN_WINDOW) {
        let _ = window.hide();
    }

    menu_bar::window_hidden(app);
}
