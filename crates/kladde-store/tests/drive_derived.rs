use kladde_store::{
    AttachmentJob, DRIVE, Derived, DerivedBlob, DerivedBlobs, DrivePlan, Error, FILE, Listing,
    Note, Recognized, Role, Store,
    drive_text::{
        CARD_VERSION, DriveCard, DriveText, MAX_CARD_TEXT_BYTES, MAX_LABELS, MAX_TEXT_BYTES,
        MAX_THUMB_BYTES, TEXT_VERSION, open_card, open_text, seal_card, seal_text,
    },
};

use std::collections::HashMap;
use tempfile::TempDir;
use uuid::Uuid;
use yrs::{Any, Doc, Map, ReadTxn, StateVector, Transact};

const KEY: [u8; 32] = [5; 32];
const PART_KEY: [u8; 32] = [9; 32];
const CONTENT_HASH: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
const CARD_HASH: [u8; 32] = [0xab; 32];
const TEXT_HASH: [u8; 32] = [0xcd; 32];
const THUMBED_HASH: [u8; 32] = [0xef; 32];
const JPEG: [u8; 4] = [0xFF, 0xD8, 0xFF, 0xE0];

struct Drive {
    _dir: TempDir,
    store: Store,
    space: Uuid,
    file: Uuid,
    revision: Uuid,
    part: Uuid,
}

fn state_of(doc: &Doc) -> Vec<u8> {
    doc.transact()
        .encode_state_as_update_v1(&StateVector::default())
}

fn note(space: Uuid, id: Uuid, kind: &str, data: Vec<u8>) -> Note {
    Note {
        id,
        space,
        kind: kind.into(),
        title: "Urlaub.jpg".into(),
        body: String::new(),
        parent: None,
        archived: false,
        props: "{}".into(),
        links: vec![],
        data,
        rev: 0,
    }
}

fn revision_entry(part: Uuid) -> Any {
    Any::from(HashMap::from([
        ("name".to_string(), Any::from("Urlaub.jpg")),
        ("type".to_string(), Any::from("image/jpeg")),
        ("size".to_string(), Any::from(10.0)),
        (
            "parts".to_string(),
            Any::from(vec![Any::from(part.to_string())]),
        ),
        (
            "sha256".to_string(),
            Any::from(vec![Any::from(CONTENT_HASH)]),
        ),
        ("at".to_string(), Any::from(1_700_000_000_000.0)),
        ("modified".to_string(), Any::from(1_700_000_000_000.0)),
    ]))
}

fn file_doc(revision: Uuid, part: Uuid, derived: &[(String, Any)]) -> Vec<u8> {
    let doc = Doc::new();
    let files = doc.get_or_insert_map("files");
    let listed = doc.get_or_insert_map("derived");
    let mut txn = doc.transact_mut();

    files.insert(&mut txn, revision.to_string(), revision_entry(part));

    for (key, value) in derived {
        listed.insert(&mut txn, key.clone(), value.clone());
    }

    drop(txn);

    state_of(&doc)
}

fn derived_entry(of: Uuid, role: &str, hash: &str) -> Any {
    Any::from(HashMap::from([
        ("of".to_string(), Any::from(of.to_string())),
        ("role".to_string(), Any::from(role)),
        ("sha256".to_string(), Any::from(vec![Any::from(hash)])),
    ]))
}

fn drive_with(derived: &[(String, Any)], revision: Uuid, part: Uuid) -> Drive {
    let dir = tempfile::tempdir().unwrap();
    let mut store = Store::open(&dir.path().join("notebook.db"), &KEY).unwrap();
    let (space, file) = (Uuid::new_v4(), Uuid::new_v4());

    store
        .save(&[note(space, space, DRIVE, state_of(&Doc::new()))], false)
        .unwrap();
    store
        .save(
            &[note(space, file, FILE, file_doc(revision, part, derived))],
            false,
        )
        .unwrap();

    Drive {
        _dir: dir,
        store,
        space,
        file,
        revision,
        part,
    }
}

fn drive() -> Drive {
    drive_with(&[], Uuid::new_v4(), Uuid::new_v4())
}

fn card_of(drive: &Drive) -> Derived {
    Derived {
        of: drive.revision,
        role: Role::Card,
        blob: DerivedBlob {
            id: Uuid::new_v4(),
            hash: CARD_HASH,
        },
    }
}

fn card() -> DriveCard {
    DriveCard {
        version: CARD_VERSION,
        status: "ready".into(),
        labels: vec!["beach".into(), "water_body".into()],
        thumb: JPEG.to_vec(),
        text: "Rechnung 4711".into(),
        pad: vec![0; 7],
    }
}

#[test]
fn a_recorded_card_is_listed_with_its_hash() {
    let mut drive = drive();
    let card = card_of(&drive);

    assert!(
        drive
            .store
            .record_derived(drive.space, drive.file, &[card])
            .unwrap()
    );

    let listing = drive
        .store
        .blob_listing(drive.space, drive.file, card.blob.id);
    let found = drive
        .store
        .derived_of(drive.space, drive.file, drive.revision)
        .unwrap();

    assert_eq!(listing.unwrap(), Listing::Hashed(CARD_HASH));
    assert_eq!(found.card, Some(card.blob));
    assert_eq!(found.text, None);
}

#[test]
fn a_blob_nobody_derived_stays_unlisted() {
    let drive = drive();
    let listing = drive
        .store
        .blob_listing(drive.space, drive.file, Uuid::new_v4());

    assert_eq!(listing.unwrap(), Listing::Unlisted);
}

#[test]
fn recording_the_same_role_again_keeps_the_first_blob() {
    let mut drive = drive();
    let first = card_of(&drive);
    let second = card_of(&drive);

    assert!(
        drive
            .store
            .record_derived(drive.space, drive.file, &[first])
            .unwrap()
    );
    assert!(
        !drive
            .store
            .record_derived(drive.space, drive.file, &[second])
            .unwrap()
    );

    let found = drive
        .store
        .derived_of(drive.space, drive.file, drive.revision)
        .unwrap();
    let listing = drive
        .store
        .blob_listing(drive.space, drive.file, second.blob.id)
        .unwrap();

    assert_eq!(found.card, Some(first.blob));
    assert_eq!(listing, Listing::Unlisted);
}

#[test]
fn a_card_and_a_text_are_recorded_together() {
    let mut drive = drive();
    let card = card_of(&drive);
    let text = Derived {
        role: Role::Text,
        blob: DerivedBlob {
            id: Uuid::new_v4(),
            hash: TEXT_HASH,
        },
        ..card
    };

    assert!(
        drive
            .store
            .record_derived(drive.space, drive.file, &[card, text])
            .unwrap()
    );

    let found = drive
        .store
        .derived_of(drive.space, drive.file, drive.revision)
        .unwrap();

    assert_eq!(found.card, Some(card.blob));
    assert_eq!(found.text, Some(text.blob));
}

#[test]
fn a_derived_blob_for_an_unknown_revision_is_refused() {
    let mut drive = drive();
    let stray = Derived {
        of: Uuid::new_v4(),
        ..card_of(&drive)
    };

    let refused = drive
        .store
        .record_derived(drive.space, drive.file, &[stray]);

    assert!(matches!(refused, Err(Error::Invalid)));
}

#[test]
fn a_derived_blob_cannot_take_the_place_of_a_content_part() {
    let mut drive = drive();
    let stolen = Derived {
        blob: DerivedBlob {
            id: drive.part,
            hash: CARD_HASH,
        },
        ..card_of(&drive)
    };

    let refused = drive
        .store
        .record_derived(drive.space, drive.file, &[stolen]);
    let listing = drive
        .store
        .blob_listing(drive.space, drive.file, drive.part)
        .unwrap();

    assert!(matches!(refused, Err(Error::Invalid)));
    assert_ne!(listing, Listing::Hashed(CARD_HASH));
}

#[test]
fn only_files_of_the_drive_take_derived_blobs() {
    let mut drive = drive();
    let card = card_of(&drive);

    let wrong_space = drive
        .store
        .record_derived(Uuid::new_v4(), drive.file, &[card]);
    let root = drive
        .store
        .record_derived(drive.space, drive.space, &[card]);

    assert!(matches!(wrong_space, Err(Error::Invalid)));
    assert!(matches!(root, Err(Error::Invalid)));
}

#[test]
fn malformed_derived_entries_never_block_a_save_and_are_never_listed() {
    let (revision, part) = (Uuid::new_v4(), Uuid::new_v4());
    let good = "ab".repeat(32);
    let mut with_parts = HashMap::from([
        ("of".to_string(), Any::from(revision.to_string())),
        ("role".to_string(), Any::from("card")),
        (
            "sha256".to_string(),
            Any::from(vec![Any::from(good.as_str())]),
        ),
    ]);

    with_parts.insert(
        "parts".into(),
        Any::from(vec![Any::from(Uuid::new_v4().to_string())]),
    );

    let broken: Vec<(String, Any)> = vec![
        (
            Uuid::new_v4().to_string(),
            derived_entry(revision, "poster", &good),
        ),
        (
            Uuid::new_v4().to_string(),
            derived_entry(Uuid::new_v4(), "card", &good),
        ),
        (
            Uuid::new_v4().to_string(),
            derived_entry(revision, "card", "kurz"),
        ),
        (
            Uuid::new_v4().to_string(),
            derived_entry(revision, "card", &good.to_uppercase()),
        ),
        (Uuid::new_v4().to_string(), Any::from(with_parts)),
        (Uuid::new_v4().to_string(), Any::from("card")),
        (part.to_string(), derived_entry(revision, "card", &good)),
        (
            "kein-schluessel".to_string(),
            derived_entry(revision, "card", &good),
        ),
    ];
    let drive = drive_with(&broken, revision, part);

    for (key, _) in &broken {
        let Ok(id) = key.parse::<Uuid>() else {
            continue;
        };

        let listing = drive
            .store
            .blob_listing(drive.space, drive.file, id)
            .unwrap();

        assert_ne!(listing, Listing::Hashed([0xab; 32]), "{key}");
    }

    let found = drive
        .store
        .derived_of(drive.space, drive.file, revision)
        .unwrap();

    assert_eq!(found.card, None);
}

#[test]
fn recorded_parts_are_marked_as_derived() {
    let mut drive = drive();
    let card = card_of(&drive);

    drive
        .store
        .keep_part(drive.space, drive.file, card.blob.id, &PART_KEY)
        .unwrap();
    drive
        .store
        .keep_part(drive.space, drive.file, drive.part, &PART_KEY)
        .unwrap();
    drive
        .store
        .record_derived(drive.space, drive.file, &[card])
        .unwrap();

    let derived = drive.store.derived_parts(drive.space).unwrap();

    assert!(derived.contains(&card.blob.id));
    assert!(!derived.contains(&drive.part));
}

#[test]
fn forgetting_a_file_erases_its_derived_blobs_too() {
    let mut drive = drive();
    let card = card_of(&drive);

    drive
        .store
        .record_derived(drive.space, drive.file, &[card])
        .unwrap();
    drive.store.forget(drive.file).unwrap();
    drive.store.deleted(drive.file).unwrap();

    let erased = drive.store.erased_files(drive.space).unwrap();

    assert!(erased.contains(&drive.part));
    assert!(erased.contains(&card.blob.id));
}

#[test]
fn a_card_round_trips_and_refuses_what_it_does_not_allow() {
    let sealed = seal_card(&card()).unwrap();

    assert_eq!(open_card(&sealed).unwrap(), card());

    let mut broken: Vec<DriveCard> = (0..10).map(|_| card()).collect();

    broken[0].version = CARD_VERSION + 1;
    broken[1].status = "ok".into();
    broken[2].status = "unsupported".into();
    broken[3].labels = vec!["Strand".into()];
    broken[4].labels = vec!["beach".into(), "beach".into()];
    broken[5].labels = (0..=MAX_LABELS)
        .map(|i| format!("label_{}", "x".repeat(i % 5 + 1)))
        .collect();
    broken[6].thumb = vec![0x89, b'P', b'N', b'G'];
    broken[7].thumb = [JPEG.to_vec(), vec![0; MAX_THUMB_BYTES]].concat();
    broken[8].text = "x".repeat(MAX_CARD_TEXT_BYTES + 1);
    broken[9].pad = vec![0, 1];

    for (index, card) in broken.iter().enumerate() {
        assert!(seal_card(card).is_err(), "{index}");
    }
}

#[test]
fn an_opened_card_must_be_canonical_and_complete() {
    let sealed = seal_card(&card()).unwrap();
    let mut trailing = sealed.clone();

    trailing.push(0);

    assert!(open_card(&trailing).is_err());
    assert!(open_card(&sealed[..sealed.len() - 1]).is_err());
    assert!(open_card(&[]).is_err());
}

#[test]
fn a_long_text_round_trips_within_its_limit() {
    let text = DriveText {
        version: TEXT_VERSION,
        text: "Seite\u{c}".repeat(1000),
        pad: vec![0; 16],
    };

    let sealed = seal_text(&text).unwrap();

    assert_eq!(open_text(&sealed).unwrap(), text);

    let long = DriveText {
        version: TEXT_VERSION,
        text: "x".repeat(MAX_TEXT_BYTES + 1),
        pad: vec![],
    };

    let nul = DriveText {
        version: TEXT_VERSION,
        text: "a\0b".into(),
        pad: vec![],
    };

    assert!(seal_text(&long).is_err());
    assert!(seal_text(&nul).is_err());
}

#[test]
fn without_a_card_and_without_local_parts_nothing_is_fetched() {
    let drive = drive();
    let asked = std::cell::Cell::new(0);
    let plan = drive
        .store
        .drive_plan(drive.space, drive.file, drive.revision, |_| {
            asked.set(asked.get() + 1);

            false
        })
        .unwrap();

    assert_eq!(plan, DrivePlan::Remote);
    assert_eq!(asked.get(), 1);
}

#[test]
fn a_device_with_every_part_derives_the_file() {
    let drive = drive();
    let plan = drive
        .store
        .drive_plan(drive.space, drive.file, drive.revision, |_| true)
        .unwrap();

    assert_eq!(plan, DrivePlan::Derive(vec![drive.part]));
}

#[test]
fn a_listed_card_is_read_even_where_the_parts_are_local() {
    let mut drive = drive();
    let card = card_of(&drive);

    drive
        .store
        .record_derived(drive.space, drive.file, &[card])
        .unwrap();

    let plan = drive
        .store
        .drive_plan(drive.space, drive.file, drive.revision, |_| true)
        .unwrap();

    assert_eq!(
        plan,
        DrivePlan::Read(DerivedBlobs {
            card: Some(card.blob),
            text: None,
        })
    );
}

#[test]
fn an_unknown_revision_waits_for_the_document() {
    let drive = drive();
    let plan = drive
        .store
        .drive_plan(drive.space, drive.file, Uuid::new_v4(), |_| true)
        .unwrap();

    assert_eq!(plan, DrivePlan::Remote);
}

#[test]
fn a_waiting_file_names_its_revision() {
    let mut drive = drive();
    let job = AttachmentJob {
        space: drive.space,
        doc: drive.file,
        file: drive.revision,
        name: String::new(),
    };

    let found = Recognized {
        status: "remote",
        text: "",
        labels: &[],
        words: "",
    };

    assert_eq!(drive.store.remote_revision(drive.file).unwrap(), None);
    drive.store.finish_drive_file(&job, &found).unwrap();
    assert_eq!(
        drive.store.remote_revision(drive.file).unwrap(),
        Some(drive.revision)
    );
}

fn thumbed_card_of(drive: &Drive) -> Derived {
    Derived {
        blob: DerivedBlob {
            id: Uuid::new_v4(),
            hash: THUMBED_HASH,
        },
        ..card_of(drive)
    }
}

fn text_of(card: Derived) -> Derived {
    Derived {
        role: Role::Text,
        blob: DerivedBlob {
            id: Uuid::new_v4(),
            hash: TEXT_HASH,
        },
        ..card
    }
}

#[test]
fn a_card_without_a_thumbnail_is_swapped_for_a_derived_one_and_the_text_stays() {
    let mut drive = drive();
    let (space, file) = (drive.space, drive.file);
    let old = card_of(&drive);
    let text = text_of(old);
    let thumbed = thumbed_card_of(&drive);

    drive
        .store
        .record_derived(space, file, &[old, text])
        .unwrap();
    drive
        .store
        .keep_part(space, file, thumbed.blob.id, &PART_KEY)
        .unwrap();

    assert!(
        drive
            .store
            .replace_card(space, file, old.blob.id, &thumbed)
            .unwrap()
    );

    let found = drive.store.derived_of(space, file, drive.revision).unwrap();
    let derived = drive.store.derived_parts(space).unwrap();

    assert_eq!(
        found,
        DerivedBlobs {
            card: Some(thumbed.blob),
            text: Some(text.blob),
        }
    );
    assert_eq!(
        drive.store.blob_listing(space, file, old.blob.id).unwrap(),
        Listing::Unlisted
    );
    assert_eq!(
        drive
            .store
            .blob_listing(space, file, thumbed.blob.id)
            .unwrap(),
        Listing::Hashed(THUMBED_HASH)
    );
    assert!(derived.contains(&thumbed.blob.id));
}

#[test]
fn a_card_that_is_no_longer_listed_is_not_replaced() {
    let mut drive = drive();
    let (space, file) = (drive.space, drive.file);
    let old = card_of(&drive);
    let text = text_of(old);
    let first = thumbed_card_of(&drive);
    let late = thumbed_card_of(&drive);
    let elsewhere = Derived {
        of: Uuid::new_v4(),
        ..thumbed_card_of(&drive)
    };

    drive
        .store
        .record_derived(space, file, &[old, text])
        .unwrap();

    let unknown = drive
        .store
        .replace_card(space, file, Uuid::new_v4(), &first);
    let not_a_card = drive.store.replace_card(space, file, text.blob.id, &first);
    let other_revision = drive
        .store
        .replace_card(space, file, old.blob.id, &elsewhere);

    assert!(!unknown.unwrap() && !not_a_card.unwrap() && !other_revision.unwrap());

    drive
        .store
        .replace_card(space, file, old.blob.id, &first)
        .unwrap();

    assert!(
        !drive
            .store
            .replace_card(space, file, old.blob.id, &late)
            .unwrap()
    );
    assert_eq!(
        drive
            .store
            .derived_of(space, file, drive.revision)
            .unwrap()
            .card,
        Some(first.blob)
    );
}

#[test]
fn a_replacement_must_be_a_new_card_that_takes_no_content_part() {
    let mut drive = drive();
    let (space, file) = (drive.space, drive.file);
    let old = card_of(&drive);
    let stolen = Derived {
        blob: DerivedBlob {
            id: drive.part,
            hash: THUMBED_HASH,
        },
        ..old
    };

    drive.store.record_derived(space, file, &[old]).unwrap();

    let refused = [
        drive
            .store
            .replace_card(space, file, old.blob.id, &text_of(old)),
        drive.store.replace_card(space, file, old.blob.id, &old),
        drive.store.replace_card(space, file, old.blob.id, &stolen),
        drive
            .store
            .replace_card(Uuid::new_v4(), file, old.blob.id, &thumbed_card_of(&drive)),
        drive
            .store
            .replace_card(space, space, old.blob.id, &thumbed_card_of(&drive)),
    ];

    for (index, outcome) in refused.into_iter().enumerate() {
        assert!(matches!(outcome, Err(Error::Invalid)), "{index}");
    }

    assert_eq!(
        drive
            .store
            .derived_of(space, file, drive.revision)
            .unwrap()
            .card,
        Some(old.blob)
    );
}

#[test]
fn a_file_with_an_unsent_card_still_waits_for_upload() {
    let mut drive = drive();
    let card = card_of(&drive);
    let sent = "sent:";

    drive
        .store
        .keep_part(drive.space, drive.file, card.blob.id, &PART_KEY)
        .unwrap();
    drive
        .store
        .record_derived(drive.space, drive.file, &[card])
        .unwrap();

    assert!(drive.store.has_unsent_derived(drive.file, sent).unwrap());
    assert!(
        drive
            .store
            .unsent_files(drive.space, sent)
            .unwrap()
            .contains(&drive.file)
    );

    drive
        .store
        .set_state(&format!("{sent}{}", card.blob.id), &[1])
        .unwrap();

    assert!(!drive.store.has_unsent_derived(drive.file, sent).unwrap());
    assert!(
        !drive
            .store
            .unsent_files(drive.space, sent)
            .unwrap()
            .contains(&drive.file)
    );
}
