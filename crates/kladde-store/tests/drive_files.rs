use kladde_store::{
    DRIVE, Error, FILE, MAX_REVISIONS, Note, PART_BYTES, Store, file_state, heads_of,
};

use serde::Deserialize;
use std::collections::HashMap;
use uuid::Uuid;
use yrs::{Any, Doc, Map, ReadTxn, StateVector, Transact};

const KEY: [u8; 32] = [7; 32];
const HASH: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
const FIXTURES: &str = include_str!("fixtures/drive_heads.json");

#[derive(Deserialize)]
struct Case {
    case: String,
    revisions: Vec<Listed>,
    heads: Vec<Uuid>,
    current: Option<Uuid>,
}

#[derive(Deserialize)]
struct Listed {
    id: Uuid,
    base: Option<Uuid>,
    at: i64,
    #[serde(default)]
    dropped: bool,
}

fn fields(parts: usize, size: u64) -> HashMap<String, Any> {
    let ids: Vec<Any> = (0..parts)
        .map(|_| Any::from(Uuid::new_v4().to_string()))
        .collect();

    HashMap::from([
        ("name".to_string(), Any::from("Bericht.pdf")),
        ("type".to_string(), Any::from("application/pdf")),
        ("size".to_string(), Any::from(size as f64)),
        ("parts".to_string(), Any::from(ids)),
        (
            "sha256".to_string(),
            Any::from(vec![Any::from(HASH); parts]),
        ),
        ("at".to_string(), Any::from(1_700_000_000_000.0)),
        ("modified".to_string(), Any::from(1_700_000_000_000.0)),
    ])
}

fn revision(listed: &Listed) -> Any {
    let mut entry = fields(1, 10);

    entry.insert("at".into(), Any::from(listed.at as f64));
    entry.insert(
        "base".into(),
        listed
            .base
            .map_or(Any::Null, |base| Any::from(base.to_string())),
    );
    entry.insert("dropped".into(), Any::from(listed.dropped));

    Any::from(entry)
}

fn data(entries: &[(String, Any)]) -> Vec<u8> {
    let doc = Doc::new();
    let files = doc.get_or_insert_map("files");

    for (id, entry) in entries {
        files.insert(&mut doc.transact_mut(), id.clone(), entry.clone());
    }

    doc.transact()
        .encode_state_as_update_v1(&StateVector::default())
}

fn one(entry: HashMap<String, Any>) -> Vec<u8> {
    data(&[(Uuid::new_v4().to_string(), Any::from(entry))])
}

fn note(space: Uuid, id: Uuid, kind: &str, data: Vec<u8>) -> Note {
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
        data,
        rev: 0,
    }
}

fn drive() -> (tempfile::TempDir, Store, Uuid) {
    let dir = tempfile::tempdir().unwrap();
    let mut store = Store::open(&dir.path().join("notebook.db"), &KEY).unwrap();
    let space = Uuid::new_v4();

    store
        .save(&[note(space, space, DRIVE, data(&[]))], false)
        .unwrap();

    (dir, store, space)
}

fn saves(data: Vec<u8>) -> bool {
    let (_dir, mut store, space) = drive();

    store
        .save(&[note(space, Uuid::new_v4(), FILE, data)], false)
        .is_ok()
}

#[test]
fn heads_and_current_revisions_match_the_shared_cases() {
    let cases: Vec<Case> = serde_json::from_str(FIXTURES).unwrap();

    for case in cases {
        let entries: Vec<(String, Any)> = case
            .revisions
            .iter()
            .map(|listed| (listed.id.to_string(), revision(listed)))
            .collect();
        let state = file_state(&data(&entries)).unwrap();
        let mut heads = state.heads.clone();

        heads.sort();
        assert_eq!(heads, case.heads, "{}", case.case);
        assert_eq!(state.current, case.current, "{}", case.case);
        assert_eq!(heads_of(&state.revisions).len(), case.heads.len());
    }
}

#[test]
fn revisions_come_newest_first_with_their_details() {
    let state = file_state(&one(fields(2, PART_BYTES + 1))).unwrap();
    let revision = &state.revisions[0];

    assert_eq!(revision.name, "Bericht.pdf");
    assert_eq!(revision.media, "application/pdf");
    assert_eq!(revision.size, PART_BYTES + 1);
    assert_eq!(revision.parts.len(), 2);
    assert_eq!(state.current, Some(revision.id));
}

#[test]
fn a_well_formed_file_and_an_empty_one_are_kept() {
    assert!(saves(one(fields(1, 0))));
    assert!(saves(one(fields(3, 3 * PART_BYTES))));
    assert!(saves(data(&[])));
}

#[test]
fn malformed_revisions_are_refused() {
    let broken: [(&str, Any); 9] = [
        ("name", Any::from("ordner/datei.pdf")),
        ("name", Any::from("datei\u{202E}fdp.exe")),
        ("name", Any::from("zeile\nzwei")),
        ("name", Any::from("x".repeat(256))),
        ("type", Any::from("text/html; charset=utf-8")),
        ("size", Any::from((2 * PART_BYTES) as f64)),
        ("size", Any::from(-1.0)),
        ("sha256", Any::from(vec![Any::from("kurz")])),
        ("at", Any::from(-5.0)),
    ];

    for (key, value) in broken {
        let mut entry = fields(1, 10);

        entry.insert(key.into(), value);
        assert!(!saves(one(entry)), "{key}");
    }
}

#[test]
fn a_revision_needs_its_own_part_list() {
    let mut entry = fields(1, 10);

    entry.remove("parts");
    assert!(!saves(one(entry)));
}

#[test]
fn a_revision_cannot_build_on_itself() {
    let id = Uuid::new_v4();
    let mut entry = fields(1, 10);

    entry.insert("base".into(), Any::from(id.to_string()));
    assert!(!saves(data(&[(id.to_string(), Any::from(entry))])));
}

#[test]
fn a_file_keeps_a_bounded_history() {
    let entries: Vec<(String, Any)> = (0..=MAX_REVISIONS)
        .map(|_| (Uuid::new_v4().to_string(), Any::from(fields(1, 10))))
        .collect();

    assert!(!saves(data(&entries)));
    assert!(matches!(file_state(&data(&entries)), Err(Error::Invalid)));
}

#[test]
fn notebook_pages_keep_their_own_file_rules() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = Store::open(&dir.path().join("notebook.db"), &KEY).unwrap();
    let space = Uuid::new_v4();
    let mut loose = fields(1, 10);

    loose.insert("name".into(), Any::from("ordner/datei.pdf"));
    store
        .save(&[note(space, space, "workspace", data(&[]))], false)
        .unwrap();

    assert!(
        store
            .save(&[note(space, Uuid::new_v4(), "page", one(loose))], false)
            .is_ok()
    );
}

#[test]
fn a_revision_counts_only_under_its_canonical_lowercase_id() {
    let (id, base) = (Uuid::new_v4(), Uuid::new_v4());
    let with_base = |spelled: String| {
        let mut entry = fields(1, 10);

        entry.insert("base".into(), Any::from(spelled));

        Any::from(entry)
    };

    assert!(!saves(data(&[(
        id.to_string().to_uppercase(),
        Any::from(fields(1, 10))
    )])));
    assert!(!saves(data(&[(
        id.to_string(),
        with_base(base.to_string().to_uppercase())
    )])));
    assert!(saves(data(&[(
        id.to_string(),
        with_base(base.to_string())
    )])));
}
