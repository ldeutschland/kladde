use super::{Chrome, menu_pick};

fn labels(drive: Option<&str>) -> serde_json::Value {
    let mut labels = serde_json::json!({
        "home": "Start", "pages": "Seiten", "search": "Suche", "ai": "KI", "add": "Neu",
        "back": "Zurück", "favorite": "Favorit", "more": "Mehr", "settings": "Einstellungen"
    });

    if let Some(drive) = drive {
        labels["drive"] = drive.into();
    }

    labels
}

fn drive_state(top: &str, drive: Option<&str>, tool: serde_json::Value) -> Chrome {
    let json = serde_json::json!({
        "bar": true, "tab": "drive", "top": top, "favorite": false, "dark": null,
        "view": "drive:", "behind": "root:drive",
        "menus": { "add": [], "page": [], "tool": tool },
        "labels": labels(drive),
    });

    serde_json::from_value(json).unwrap()
}

fn tool(id: &str) -> serde_json::Value {
    serde_json::json!([{
        "id": id, "title": "Löschen", "symbol": "trash", "group": 0,
        "checked": null, "destructive": true, "disabled": null, "subtitle": null
    }])
}

#[test]
fn the_drive_tab_needs_its_label() {
    assert!(drive_state("folder", Some("Drive"), serde_json::json!([])).plain());
    assert!(!drive_state("root", None, serde_json::json!([])).plain());
    assert!(!drive_state("root", Some(&"x".repeat(41)), serde_json::json!([])).plain());
}

#[test]
fn older_states_without_drive_fields_still_parse() {
    let json = serde_json::json!({
        "bar": true, "tab": "home", "top": "root", "favorite": false, "dark": null,
        "menus": { "add": [], "page": [] },
        "labels": labels(None),
    });

    assert!(serde_json::from_value::<Chrome>(json).unwrap().plain());
}

#[test]
fn selection_tools_are_checked_like_menus() {
    assert!(drive_state("folder", Some("Drive"), tool("trash")).plain());
    assert!(!drive_state("folder", Some("Drive"), tool("trash1")).plain());
}

#[test]
fn unknown_drive_fields_are_still_refused() {
    let json = serde_json::json!({
        "bar": true, "tab": "drive", "top": "folder", "favorite": false, "dark": null,
        "labels": labels(Some("Drive")), "selection": true,
    });

    assert!(serde_json::from_value::<Chrome>(json).is_err());
}

#[test]
fn tool_picks_come_back_like_menu_picks() {
    assert!(menu_pick("tool:trash"));
    assert!(menu_pick("add:drivePhotos"));
    assert!(!menu_pick("tool:../x"));
    assert!(!menu_pick("other:trash"));
    assert!(!menu_pick("tool"));
}
