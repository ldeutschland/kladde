use super::{
    choose,
    derive::{Found, Made, sealed},
    file_states::{FileState, state_of},
    folder_export::{ExportEntry, checked, folder_name, folder_path},
    is_drive_file, may_copy,
    quick_look::quick_lookable,
    small_enough_for_thumbnail,
    storage::{RelayUsage, reported},
    switch::may_switch_off,
};

use kladde_store::{DRIVE, FILE, FOLDER, NOTEBOOK, Note, Store};
use std::collections::BTreeSet;
use uuid::Uuid;

const STORE_KEY: [u8; 32] = [8; 32];
const EMPTY_DOC: [u8; 2] = [0, 0];

fn note(space: Uuid, id: Uuid, kind: &str) -> Note {
    Note {
        id,
        space,
        kind: kind.into(),
        title: kind.into(),
        body: String::new(),
        parent: None,
        archived: false,
        props: "{}".into(),
        links: vec![],
        data: EMPTY_DOC.to_vec(),
        rev: 0,
    }
}

fn saved(store: &mut Store, space: Uuid, kind: &str) -> Uuid {
    let id = Uuid::new_v4();

    store.save(&[note(space, id, kind)], false).unwrap();

    id
}

#[test]
fn raw_parts_go_only_to_files_of_a_drive() {
    let dir = std::env::temp_dir().join(format!("kladde-drive-{}", Uuid::new_v4()));

    std::fs::create_dir_all(&dir).unwrap();
    let mut store = Store::open(&dir.join("notebook.db"), &STORE_KEY).unwrap();
    let (drive, notebook) = (Uuid::new_v4(), Uuid::new_v4());

    store
        .save(
            &[
                note(drive, drive, DRIVE),
                note(notebook, notebook, NOTEBOOK),
            ],
            false,
        )
        .unwrap();
    let file = saved(&mut store, drive, FILE);
    let folder = saved(&mut store, drive, FOLDER);
    let page = saved(&mut store, notebook, "page");

    assert!(is_drive_file(&store, drive, file).unwrap());
    assert!(!is_drive_file(&store, drive, folder).unwrap());
    assert!(!is_drive_file(&store, notebook, page).unwrap());
    assert!(!is_drive_file(&store, notebook, file).unwrap());
    assert!(!is_drive_file(&store, drive, Uuid::new_v4()).unwrap());

    let copy = saved(&mut store, drive, FILE);

    assert!(may_copy(&store, drive, file, copy).unwrap());
    assert!(!may_copy(&store, drive, file, file).unwrap());
    assert!(!may_copy(&store, drive, file, folder).unwrap());
    assert!(!may_copy(&store, drive, page, copy).unwrap());
    assert!(!may_copy(&store, notebook, file, copy).unwrap());

    drop(store);
    let _ = std::fs::remove_dir_all(dir);
}

fn ids(count: usize) -> Vec<Uuid> {
    let mut ids: Vec<Uuid> = (0..count).map(|_| Uuid::new_v4()).collect();

    ids.sort();

    ids
}

#[test]
fn the_drive_known_to_the_account_wins_and_local_ones_join_it() {
    let ids = ids(3);
    let drives: BTreeSet<Uuid> = ids.iter().copied().collect();
    let status = choose(&drives, &BTreeSet::from([ids[2]]));

    assert_eq!(status.local, Some(ids[2]));
    assert_eq!(status.stray, vec![ids[0], ids[1]]);
}

#[test]
fn without_an_account_the_oldest_id_wins() {
    let ids = ids(2);
    let drives: BTreeSet<Uuid> = ids.iter().copied().collect();
    let status = choose(&drives, &BTreeSet::new());

    assert_eq!(status.local, Some(ids[0]));
    assert_eq!(status.stray, vec![ids[1]]);
}

#[test]
fn a_second_drive_already_on_the_server_is_never_moved() {
    let ids = ids(2);
    let drives: BTreeSet<Uuid> = ids.iter().copied().collect();
    let status = choose(&drives, &drives);

    assert_eq!(status.local, Some(ids[0]));
    assert!(status.stray.is_empty());
}

#[test]
fn no_drive_means_nothing_to_choose() {
    let status = choose(&BTreeSet::new(), &BTreeSet::new());

    assert_eq!(status.local, None);
    assert!(status.stray.is_empty());
}

#[test]
fn thumbnails_are_drawn_only_for_files_up_to_eight_parts() {
    assert!(small_enough_for_thumbnail(1));
    assert!(small_enough_for_thumbnail(8));
    assert!(!small_enough_for_thumbnail(9));
    assert!(!small_enough_for_thumbnail(2048));
}

fn relay_usage(value: serde_json::Value) -> RelayUsage {
    serde_json::from_value(value).unwrap()
}

#[test]
fn server_usage_names_the_drive_share_and_refuses_nonsense() {
    let (drive, other) = (Uuid::new_v4(), Uuid::new_v4());
    let usage = relay_usage(serde_json::json!({
        "used": 900,
        "quota": 5000,
        "blobs": 3,
        "max_blobs": 10,
        "spaces": [[other, 300, 1], [drive, 600, 2]],
    }));
    let shown = serde_json::to_value(reported(usage, drive).unwrap()).unwrap();

    assert_eq!(
        shown,
        serde_json::json!({"used": 900, "quota": 5000, "drive": 600})
    );

    let unlimited = relay_usage(serde_json::json!({"used": 5, "quota": null, "spaces": []}));
    let shown = serde_json::to_value(reported(unlimited, drive).unwrap()).unwrap();

    assert_eq!(
        shown,
        serde_json::json!({"used": 5, "quota": null, "drive": 0})
    );

    for broken in [
        serde_json::json!({"used": -1, "quota": null, "spaces": []}),
        serde_json::json!({"used": 1, "quota": 0, "spaces": []}),
        serde_json::json!({"used": 1, "quota": null, "spaces": [[drive, -5, 0]]}),
    ] {
        assert!(reported(relay_usage(broken), drive).is_none());
    }

    let many: Vec<_> = (0..300).map(|_| (Uuid::new_v4(), 1, 1)).collect();
    let crowded = relay_usage(serde_json::json!({"used": 1, "quota": null, "spaces": many}));

    assert!(reported(crowded, drive).is_none());
}

#[test]
fn exported_folders_stay_inside_and_never_become_bundles() {
    let root = std::path::Path::new("/exports/Urlaub");
    let folders: Vec<String> = ["..", "a/b", "Evil.app", "Plug.Bundle", "v1.2"]
        .iter()
        .map(|name| name.to_string())
        .collect();
    let path = folder_path(root, &folders);

    assert!(path.starts_with(root));
    assert_eq!(
        path.strip_prefix(root).unwrap(),
        std::path::Path::new("Kladde/a_b/Evil.app_/Plug.Bundle_/v1.2")
    );
    assert_eq!(folder_name("Notizen"), "Notizen");
}

#[test]
fn folder_exports_have_limits() {
    let entry = |depth: usize, name: &str| -> ExportEntry {
        serde_json::from_value(serde_json::json!({
            "folders": vec!["x"; depth],
            "file": {"name": name, "doc": Uuid::new_v4(), "revision": Uuid::new_v4()},
        }))
        .unwrap()
    };

    assert!(checked(&[entry(32, "a.txt")]).is_ok());
    assert!(checked(&[entry(33, "a.txt")]).is_err());
    assert!(checked(&[entry(1, &"n".repeat(2000))]).is_err());

    let many: Vec<ExportEntry> = (0..10_001).map(|_| entry(0, "a")).collect();

    assert!(checked(&many).is_err());
}

#[test]
fn a_file_is_in_the_cloud_until_every_part_is_here() {
    assert_eq!(
        state_of(&[true, false], Some(&[true, true])),
        FileState::Cloud
    );
    assert_eq!(
        state_of(&[true, true], Some(&[true, false])),
        FileState::Waiting
    );
    assert_eq!(
        state_of(&[true, true], Some(&[true, true])),
        FileState::Synced
    );
    assert_eq!(state_of(&[true], None), FileState::Local);
    assert_eq!(state_of(&[], Some(&[])), FileState::Synced);
}

#[test]
fn quick_look_shows_documents_but_never_markup_or_scripts() {
    for name in [
        "Bericht.DOCX",
        "Zahlen.numbers",
        "Foto.heic",
        "Archiv.zip",
        "Film.mov",
    ] {
        assert!(quick_lookable(name), "{name}");
    }

    for name in [
        "seite.html",
        "logo.svg",
        "run.sh",
        "App.app",
        "kein-punkt",
        "x.webarchive",
    ] {
        assert!(!quick_lookable(name), "{name}");
    }

    assert!(!quick_lookable(&format!("{}.docx", "a".repeat(2000))));
}

#[test]
fn the_drive_turns_off_here_only_when_everything_is_on_the_server() {
    assert!(may_switch_off(true, 0, false).is_ok());
    assert!(may_switch_off(false, 0, false).is_err());
    assert!(may_switch_off(true, 1, false).is_err());
    assert!(may_switch_off(true, 0, true).is_err());
}

fn made(status: &'static str, text: &str, labels: &[&str]) -> Made {
    Made {
        found: Found {
            extraction: crate::attachments::text_and_previews::Extraction::new(status, text.into()),
            labels: labels.iter().map(|label| label.to_string()).collect(),
        },
        thumb: vec![0xFF, 0xD8, 0xFF, 0xE0],
    }
}

#[test]
fn a_short_text_travels_inside_the_card() {
    let (card, text) = sealed(&made("ready", "Rechnung 4711", &["receipt"])).unwrap();
    let opened = kladde_store::drive_text::open_card(&card).unwrap();

    assert!(text.is_none());
    assert_eq!(opened.text, "Rechnung 4711");
    assert_eq!(opened.labels, vec!["receipt".to_string()]);
    assert_eq!(opened.status, "ready");
    assert!(!opened.pad.is_empty());
}

#[test]
fn a_long_text_gets_its_own_blob() {
    let long = "Seite\u{c}".repeat(10_000);
    let (card, text) = sealed(&made("partial", &long, &[])).unwrap();
    let opened = kladde_store::drive_text::open_card(&card).unwrap();
    let text = kladde_store::drive_text::open_text(&text.unwrap()).unwrap();

    assert!(opened.text.is_empty());
    assert_eq!(opened.status, "partial");
    assert_eq!(text.text, long);
}

#[test]
fn padding_hides_the_exact_text_length() {
    let sizes: BTreeSet<usize> = (1000..1100)
        .map(|length| {
            sealed(&made("ready", &"a".repeat(length), &[]))
                .unwrap()
                .0
                .len()
        })
        .collect();

    assert!(sizes.len() <= 8, "{sizes:?}");
}
