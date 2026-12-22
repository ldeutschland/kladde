use kladde_store::{
    DRIVE, Error, FILE, KEPT, Limits, Note, PRUNE_GRACE_SECONDS, PruneRun, Retention, Revision,
    Store, deletable, file_state, heads_of, prunable, retention_of,
};

use serde_json::Value;
use std::collections::{BTreeSet, HashMap};
use std::time::{SystemTime, UNIX_EPOCH};
use tempfile::TempDir;
use uuid::Uuid;
use yrs::{Any, Doc, Map, ReadTxn, StateVector, Transact, Update};

const KEY: [u8; 32] = [4; 32];
const PART_KEY: [u8; 32] = [6; 32];
const HASH: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
const RETENTION_FIXTURE: &str = include_str!("fixtures/drive_retention.json");
const NOW: i64 = 1_700_000_000;
const OLD_MS: i64 = 1_600_000_000_000;
const DAY_MS: i64 = 24 * 60 * 60 * 1000;
const PART_BYTES: i64 = 8 * 1024 * 1024;
const OFF: Retention = Retention { days: 0, max: 5 };

fn ids<const N: usize>() -> [Uuid; N] {
    std::array::from_fn(|_| Uuid::new_v4())
}

fn revision(id: Uuid, base: Option<Uuid>, at: i64, parts: Vec<Uuid>) -> Revision {
    Revision {
        id,
        name: "Bericht.pdf".into(),
        media: "application/pdf".into(),
        size: 1,
        parts,
        base,
        at,
        modified: at,
        dropped: false,
    }
}

fn plain(id: Uuid, base: Option<Uuid>, at: i64) -> Revision {
    revision(id, base, at, vec![Uuid::new_v4()])
}

fn kept_heads(revisions: &[Revision], removed: &BTreeSet<Uuid>) -> Vec<Uuid> {
    let kept: Vec<Revision> = revisions
        .iter()
        .filter(|r| !removed.contains(&r.id))
        .cloned()
        .collect();
    let mut heads = heads_of(&kept);

    heads.sort();

    heads
}

fn sorted_heads(revisions: &[Revision]) -> Vec<Uuid> {
    let mut heads = heads_of(revisions);

    heads.sort();

    heads
}

fn any_of(value: &Value) -> Any {
    match value {
        Value::Null => Any::Null,
        Value::Bool(flag) => Any::from(*flag),
        Value::Number(n) if n.is_i64() => Any::from(n.as_i64().unwrap()),
        Value::Number(n) => Any::from(n.as_f64().unwrap()),
        Value::String(text) => Any::from(text.as_str()),
        Value::Array(items) => Any::from(items.iter().map(any_of).collect::<Vec<_>>()),
        Value::Object(fields) => Any::from(
            fields
                .iter()
                .map(|(key, value)| (key.clone(), any_of(value)))
                .collect::<HashMap<_, _>>(),
        ),
    }
}

fn state(doc: &Doc) -> Vec<u8> {
    doc.transact()
        .encode_state_as_update_v1(&StateVector::default())
}

fn root_data(retention: Option<Any>) -> Vec<u8> {
    let doc = Doc::new();
    let settings = doc.get_or_insert_map("settings");

    if let Some(value) = retention {
        settings.insert(&mut doc.transact_mut(), "retention", value);
    }

    state(&doc)
}

fn retention(days: i64, max: i64) -> Any {
    Any::from(HashMap::from([
        ("days".to_string(), Any::from(days)),
        ("max".to_string(), Any::from(max)),
    ]))
}

fn entry(base: Option<Uuid>, at: i64, parts: &[Uuid]) -> Any {
    let size = (parts.len() as i64 - 1) * PART_BYTES + 1;

    Any::from(HashMap::from([
        ("name".to_string(), Any::from("Bericht.pdf")),
        ("type".to_string(), Any::from("application/pdf")),
        ("size".to_string(), Any::from(size as f64)),
        (
            "parts".to_string(),
            Any::from(
                parts
                    .iter()
                    .map(|p| Any::from(p.to_string()))
                    .collect::<Vec<_>>(),
            ),
        ),
        (
            "sha256".to_string(),
            Any::from(vec![Any::from(HASH); parts.len()]),
        ),
        (
            "base".to_string(),
            base.map_or(Any::Null, |id| Any::from(id.to_string())),
        ),
        ("at".to_string(), Any::from(at as f64)),
        ("modified".to_string(), Any::from(at as f64)),
    ]))
}

fn file_data(entries: &[(Uuid, Any)]) -> Vec<u8> {
    let doc = Doc::new();
    let files = doc.get_or_insert_map("files");

    for (id, value) in entries {
        files.insert(&mut doc.transact_mut(), id.to_string(), value.clone());
    }

    state(&doc)
}

fn note(space: Uuid, id: Uuid, kind: &str, parent: Option<Uuid>, data: Vec<u8>) -> Note {
    Note {
        id,
        space,
        kind: kind.into(),
        title: "Bericht.pdf".into(),
        body: String::new(),
        parent,
        archived: false,
        props: "{}".into(),
        links: vec![],
        data,
        rev: 0,
    }
}

struct Drive {
    _dir: TempDir,
    store: Store,
    space: Uuid,
    file: Uuid,
}

fn open_drive(root: Vec<u8>, entries: &[(Uuid, Any)]) -> Drive {
    let dir = tempfile::tempdir().unwrap();
    let mut store = Store::open(&dir.path().join("notebook.db"), &KEY).unwrap();
    let [space, file] = ids();

    store
        .save(&[note(space, space, DRIVE, None, root)], false)
        .unwrap();
    store
        .save(&[note(space, file, FILE, None, file_data(entries))], false)
        .unwrap();

    Drive {
        _dir: dir,
        store,
        space,
        file,
    }
}

fn chain(parts: [Uuid; 3]) -> ([Uuid; 3], Vec<(Uuid, Any)>) {
    let [r1, r2, r3] = ids();
    let entries = vec![
        (r1, entry(None, OLD_MS, &[parts[0]])),
        (r2, entry(Some(r1), OLD_MS + 1, &[parts[1]])),
        (r3, entry(Some(r2), OLD_MS + 2, &[parts[2]])),
    ];

    ([r1, r2, r3], entries)
}

fn run(docs: &[Uuid], now: i64) -> PruneRun<'_> {
    PruneRun {
        now,
        grace: PRUNE_GRACE_SECONDS,
        limits: KEPT,
        docs,
    }
}

fn stored_state(drive: &Drive) -> kladde_store::FileState {
    file_state(&drive.store.get(drive.file).unwrap().unwrap().data).unwrap()
}

fn merged(first: &[u8], second: &[u8]) -> Vec<u8> {
    let doc = Doc::new();

    for data in [first, second] {
        doc.transact_mut()
            .apply_update(Update::decode_complete_v1(data).unwrap())
            .unwrap();
    }

    state(&doc)
}

fn merge_into(drive: &mut Drive, update: &[u8]) {
    let mut stored = drive.store.get(drive.file).unwrap().unwrap();

    stored.data = merged(&stored.data, update);
    drive.store.save(&[stored], true).unwrap();
}

fn with_revision(data: &[u8], id: Uuid, value: Any) -> Vec<u8> {
    let doc = Doc::new();
    let files = doc.get_or_insert_map("files");

    doc.transact_mut()
        .apply_update(Update::decode_complete_v1(data).unwrap())
        .unwrap();
    files.insert(&mut doc.transact_mut(), id.to_string(), value);

    state(&doc)
}

fn pruned_ids(drive: &Drive) -> BTreeSet<Uuid> {
    let rows = drive.store.pruned_blobs(drive.space).unwrap();

    rows.into_iter().map(|(id, _)| id).collect()
}

fn real_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
}

#[test]
fn retention_matches_the_shared_fixture() {
    let fixture: Value = serde_json::from_str(RETENTION_FIXTURE).unwrap();

    for case in fixture["cases"].as_array().unwrap() {
        let root = root_data(case.get("retention").map(any_of));
        let expected = match &case["expected"] {
            Value::Null => None,
            limits => Some(Retention {
                days: limits["days"].as_i64().unwrap(),
                max: limits["max"].as_i64().unwrap(),
            }),
        };

        assert_eq!(retention_of(&root), expected, "{}", case["case"]);
    }
}

#[test]
fn removing_a_revision_removes_its_whole_base_chain() {
    let [r1, r2, r3, r4] = ids();
    let revisions = [
        plain(r1, None, OLD_MS),
        plain(r2, Some(r1), OLD_MS + 1),
        plain(r3, Some(r2), OLD_MS + 2),
        plain(r4, Some(r3), OLD_MS + 3),
    ];
    let removed = prunable(&revisions, OFF, &BTreeSet::new(), NOW * 1000, KEPT);

    assert_eq!(removed, BTreeSet::from([r1, r2, r3]));
    assert_eq!(kept_heads(&revisions, &removed), vec![r4]);
}

#[test]
fn heads_and_listed_revisions_are_never_pruned() {
    let [r1, r2, r3] = ids();
    let revisions = [
        plain(r1, None, OLD_MS),
        plain(r2, Some(r1), OLD_MS + 1),
        plain(r3, Some(r2), OLD_MS + 2),
    ];
    let listed_middle = prunable(&revisions, OFF, &BTreeSet::from([r2]), NOW * 1000, KEPT);
    let listed_oldest = prunable(&revisions, OFF, &BTreeSet::from([r1]), NOW * 1000, KEPT);

    assert_eq!(listed_middle, BTreeSet::from([r1]));
    assert!(listed_oldest.is_empty());
}

#[test]
fn a_skewed_clock_never_turns_an_ancestor_into_a_head() {
    let [r1, r2, r3] = ids();
    let revisions = [
        plain(r1, None, OLD_MS + 10 * DAY_MS),
        plain(r2, Some(r1), OLD_MS),
        plain(r3, Some(r2), OLD_MS + DAY_MS),
    ];
    let week = Retention { days: 7, max: 20 };
    let now_ms = OLD_MS + 9 * DAY_MS;
    let removed = prunable(&revisions, week, &BTreeSet::new(), now_ms, KEPT);

    assert_eq!(removed, BTreeSet::from([r1, r2]));
    assert_eq!(kept_heads(&revisions, &removed), sorted_heads(&revisions));
}

#[test]
fn pruning_different_siblings_on_two_devices_adds_no_head() {
    let [base, left, right, left_head, right_head] = ids();
    let revisions = [
        plain(base, None, OLD_MS),
        plain(left, Some(base), OLD_MS + 1),
        plain(right, Some(base), OLD_MS + 2),
        plain(left_head, Some(left), OLD_MS + 3),
        plain(right_head, Some(right), OLD_MS + 4),
    ];
    let none = BTreeSet::new();
    let on_a = deletable(&revisions, &none, left).unwrap();
    let on_b = deletable(&revisions, &none, right).unwrap();
    let union: BTreeSet<Uuid> = on_a.union(&on_b).copied().collect();

    assert_eq!(kept_heads(&revisions, &on_a), sorted_heads(&revisions));
    assert_eq!(kept_heads(&revisions, &on_b), sorted_heads(&revisions));
    assert_eq!(kept_heads(&revisions, &union), sorted_heads(&revisions));
}

#[test]
fn max_keeps_the_newest_versions_within_the_period() {
    let ids: Vec<Uuid> = (0..30).map(|_| Uuid::new_v4()).collect();
    let revisions: Vec<Revision> = ids
        .iter()
        .enumerate()
        .map(|(n, id)| {
            plain(
                *id,
                n.checked_sub(1).map(|b| ids[b]),
                NOW * 1000 - 30 + n as i64,
            )
        })
        .collect();
    let five = Retention { days: 365, max: 5 };
    let removed = prunable(&revisions, five, &BTreeSet::new(), NOW * 1000, KEPT);

    assert_eq!(revisions.len() - removed.len(), 6);
    assert!(ids[24..].iter().all(|id| !removed.contains(id)));
}

#[test]
fn a_replaced_version_is_kept_for_the_period_after_its_replacement() {
    const DAY_MS: i64 = 86_400_000;

    let [old, replacing] = ids();
    let now = NOW * 1000;
    let month = Retention { days: 30, max: 50 };
    let removed_after = |days: i64| {
        let revisions = [
            plain(old, None, now - 400 * DAY_MS),
            plain(replacing, Some(old), now - days * DAY_MS),
        ];

        prunable(&revisions, month, &BTreeSet::new(), now, KEPT)
    };

    assert!(removed_after(0).is_empty());
    assert!(removed_after(29).is_empty());
    assert_eq!(removed_after(31), BTreeSet::from([old]));
}

#[test]
fn a_version_set_aside_in_a_conflict_is_kept_for_the_period_after_the_choice() {
    let [shared, offline, online, chosen] = ids();
    let now = NOW * 1000;
    let month = Retention { days: 30, max: 20 };
    let removed_after = |days: i64| {
        let at = now - days * DAY_MS;
        let revisions = [
            plain(shared, None, at - 40 * DAY_MS),
            Revision {
                dropped: true,
                ..plain(offline, Some(shared), at - 35 * DAY_MS)
            },
            plain(online, Some(shared), at - DAY_MS),
            plain(chosen, Some(online), at),
        ];

        prunable(&revisions, month, &BTreeSet::new(), now, KEPT)
    };

    assert!(removed_after(0).is_empty());
    assert!(removed_after(29).is_empty());
    assert_eq!(removed_after(31), BTreeSet::from([shared, offline, online]));
}

#[test]
fn limits_cap_revisions_and_parts() {
    let ids: Vec<Uuid> = (0..12).map(|_| Uuid::new_v4()).collect();
    let revisions: Vec<Revision> = ids
        .iter()
        .enumerate()
        .map(|(n, id)| {
            let parts = (0..1000).map(|_| Uuid::new_v4()).collect();

            revision(
                *id,
                n.checked_sub(1).map(|b| ids[b]),
                NOW * 1000 + n as i64,
                parts,
            )
        })
        .collect();
    let year = Retention { days: 365, max: 20 };
    let by_count = Limits {
        revisions: 10,
        parts: 1_000_000,
    };

    let by_parts = Limits {
        revisions: 100,
        parts: 4500,
    };

    let none = BTreeSet::new();

    let counted = prunable(&revisions, year, &none, NOW * 1000, by_count);
    let measured = prunable(&revisions, year, &none, NOW * 1000, by_parts);

    assert_eq!(revisions.len() - counted.len(), 10);
    assert_eq!(revisions.len() - measured.len(), 4);
    assert!(!counted.contains(&ids[11]) && !measured.contains(&ids[11]));
}

#[test]
fn without_heads_nothing_is_pruned() {
    let [r1, r2] = ids();
    let mut first = plain(r1, None, OLD_MS);
    let mut second = plain(r2, None, OLD_MS + 1);

    first.dropped = true;
    second.dropped = true;

    let removed = prunable(&[first, second], OFF, &BTreeSet::new(), NOW * 1000, KEPT);

    assert!(removed.is_empty());
}

#[test]
fn deleting_a_version_takes_older_ones_and_refuses_heads_and_the_listing() {
    let [r1, r2, r3] = ids();
    let revisions = [
        plain(r1, None, OLD_MS),
        plain(r2, Some(r1), OLD_MS + 1),
        plain(r3, Some(r2), OLD_MS + 2),
    ];
    let none = BTreeSet::new();

    assert_eq!(
        deletable(&revisions, &none, r2),
        Some(BTreeSet::from([r1, r2]))
    );
    assert_eq!(deletable(&revisions, &none, r3), None);
    assert_eq!(deletable(&revisions, &BTreeSet::from([r1]), r2), None);
    assert_eq!(deletable(&revisions, &none, Uuid::new_v4()), None);
}

#[test]
fn concurrent_revisions_give_two_heads_and_one_winner_on_both_devices() {
    let [r0, mine, theirs] = ids();
    let start = file_data(&[(r0, entry(None, OLD_MS, &[Uuid::new_v4()]))]);
    let on_a = with_revision(&start, mine, entry(Some(r0), OLD_MS + 5, &[Uuid::new_v4()]));
    let on_b = with_revision(
        &start,
        theirs,
        entry(Some(r0), OLD_MS + 5, &[Uuid::new_v4()]),
    );
    let mut a = open_drive(root_data(None), &[]);
    let mut b = open_drive(root_data(None), &[]);

    merge_into(&mut a, &merged(&on_a, &on_b));
    merge_into(&mut b, &merged(&on_b, &on_a));

    let (seen_a, seen_b) = (stored_state(&a), stored_state(&b));

    assert_eq!(seen_a.heads.len(), 2);
    assert_eq!(seen_a.current, seen_b.current);
    assert_eq!(seen_a.current, Some(mine.max(theirs)));
}

#[test]
fn pruned_parts_wait_for_the_grace_period() {
    let parts = ids();
    let (revisions, entries) = chain(parts);
    let mut drive = open_drive(root_data(Some(retention(0, 5))), &entries);
    let docs = [drive.file];
    let changed = drive
        .store
        .prune_drive(drive.space, &run(&docs, NOW))
        .unwrap();
    let pruned = &changed[&drive.file];

    assert_eq!(
        pruned.revisions,
        BTreeSet::from([revisions[0], revisions[1]])
    );
    assert_eq!(pruned.blobs, BTreeSet::from([parts[0], parts[1]]));
    assert_eq!(stored_state(&drive).revisions.len(), 1);

    let due = NOW + PRUNE_GRACE_SECONDS;

    assert!(
        drive
            .store
            .erase_due(drive.space, due - 1)
            .unwrap()
            .is_empty()
    );
    assert!(drive.store.erased_files(drive.space).unwrap().is_empty());

    let erased: BTreeSet<Uuid> = drive
        .store
        .erase_due(drive.space, due)
        .unwrap()
        .into_iter()
        .collect();

    assert_eq!(erased, BTreeSet::from([parts[0], parts[1]]));
    assert_eq!(drive.store.erased_files(drive.space).unwrap().len(), 2);
    assert!(pruned_ids(&drive).is_empty());
}

#[test]
fn a_part_reused_meanwhile_is_never_erased() {
    let parts = ids();
    let (revisions, entries) = chain(parts);
    let mut drive = open_drive(root_data(Some(retention(0, 5))), &entries);
    let before = drive.store.get(drive.file).unwrap().unwrap().data;
    let docs = [drive.file];

    drive
        .store
        .prune_drive(drive.space, &run(&docs, NOW))
        .unwrap();

    let reused = entry(Some(revisions[1]), OLD_MS + 3, &[parts[1]]);
    let from_b = with_revision(&before, Uuid::new_v4(), reused);

    merge_into(&mut drive, &from_b);

    let erased = drive
        .store
        .erase_due(drive.space, NOW + PRUNE_GRACE_SECONDS)
        .unwrap();

    assert_eq!(erased, vec![parts[0]]);
    assert_eq!(
        drive.store.erased_files(drive.space).unwrap(),
        vec![parts[0]]
    );
    assert!(pruned_ids(&drive).is_empty());
}

#[test]
fn a_vanished_file_lets_its_pruned_parts_go() {
    let parts = ids();
    let (_, entries) = chain(parts);
    let mut drive = open_drive(root_data(Some(retention(0, 5))), &entries);
    let docs = [drive.file];

    drive
        .store
        .prune_drive(drive.space, &run(&docs, NOW))
        .unwrap();
    drive.store.drop_synced(drive.space, drive.file).unwrap();

    let erased = drive
        .store
        .erase_due(drive.space, NOW + PRUNE_GRACE_SECONDS)
        .unwrap();

    assert_eq!(erased.len(), 2);
}

#[test]
fn invalid_retention_prunes_nothing() {
    let (_, entries) = chain(ids());
    let mut drive = open_drive(root_data(Some(retention(14, 5))), &entries);
    let docs = [drive.file];
    let changed = drive
        .store
        .prune_drive(drive.space, &run(&docs, NOW))
        .unwrap();

    assert!(changed.is_empty());
    assert_eq!(stored_state(&drive).revisions.len(), 3);
}

#[test]
fn a_version_delete_refuses_the_current_revision() {
    let parts = ids();
    let (revisions, entries) = chain(parts);
    let mut drive = open_drive(root_data(None), &entries);
    let (space, file) = (drive.space, drive.file);
    let refused = drive
        .store
        .delete_versions(space, file, revisions[2], NOW, PRUNE_GRACE_SECONDS);
    let pruned = drive
        .store
        .delete_versions(space, file, revisions[1], NOW, PRUNE_GRACE_SECONDS)
        .unwrap();

    assert!(matches!(refused, Err(Error::Invalid)));
    assert_eq!(pruned.blobs, BTreeSet::from([parts[0], parts[1]]));
    assert_eq!(stored_state(&drive).revisions.len(), 1);
}

fn manifest(retention: Any, shard: Uuid, space: Uuid) -> Vec<u8> {
    let doc = Doc::new();
    let registry = doc.get_or_insert_map("index");
    let settings = doc.get_or_insert_map("settings");
    let mut txn = doc.transact_mut();

    registry.insert(
        &mut txn,
        shard.to_string(),
        format!("{space}/{}", shard.as_bytes()[0]),
    );
    settings.insert(&mut txn, "retention", retention);
    drop(txn);

    state(&doc)
}

fn shard_listing(file: Uuid, revision: Uuid) -> Vec<u8> {
    let doc = Doc::new();
    let pages = doc.get_or_insert_map("pages");
    let page = Any::from(HashMap::from([
        ("parent".to_string(), Any::Null),
        ("archived".to_string(), Any::Null),
        ("updated".to_string(), Any::from(1_700_000_000_000.0)),
        ("revision".to_string(), Any::from(revision.to_string())),
    ]));

    pages.insert(&mut doc.transact_mut(), file.to_string(), page);

    state(&doc)
}

#[test]
fn the_listing_revision_survives_pruning() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = Store::open(&dir.path().join("notebook.db"), &KEY).unwrap();
    let [space, shard, file] = ids();
    let (revisions, entries) = chain(ids());

    store
        .save(
            &[
                note(
                    space,
                    space,
                    DRIVE,
                    None,
                    manifest(retention(0, 5), shard, space),
                ),
                note(
                    space,
                    shard,
                    "index",
                    Some(space),
                    shard_listing(file, revisions[1]),
                ),
                note(space, file, FILE, None, file_data(&entries)),
            ],
            false,
        )
        .unwrap();

    let docs = [file];
    let changed = store.prune_drive(space, &run(&docs, NOW)).unwrap();

    assert_eq!(changed[&file].revisions, BTreeSet::from([revisions[0]]));
}

#[test]
fn orphaned_derived_entries_and_stale_parts_are_swept() {
    let parts = ids();
    let (_, entries) = chain(parts);
    let mut drive = open_drive(root_data(None), &entries);
    let [orphan_blob, unnamed] = ids();
    let mut stored = drive.store.get(drive.file).unwrap().unwrap();
    let doc = Doc::new();
    let derived = doc.get_or_insert_map("derived");
    let orphan = Any::from(HashMap::from([
        ("of".to_string(), Any::from(Uuid::new_v4().to_string())),
        ("role".to_string(), Any::from("card")),
        ("sha256".to_string(), Any::from(vec![Any::from(HASH)])),
    ]));

    doc.transact_mut()
        .apply_update(Update::decode_complete_v1(&stored.data).unwrap())
        .unwrap();
    derived.insert(&mut doc.transact_mut(), orphan_blob.to_string(), orphan);
    stored.data = state(&doc);
    drive.store.save(&[stored], false).unwrap();

    let (space, file) = (drive.space, drive.file);

    drive
        .store
        .keep_part(space, file, parts[2], &PART_KEY)
        .unwrap();
    drive
        .store
        .keep_part(space, file, unnamed, &PART_KEY)
        .unwrap();

    let later = real_now() + 2 * 24 * 60 * 60;
    let docs = [file];
    let changed = drive.store.sweep_drive(space, &run(&docs, later)).unwrap();

    assert_eq!(changed, vec![file]);
    assert_eq!(pruned_ids(&drive), BTreeSet::from([orphan_blob, unnamed]));

    drive
        .store
        .erase_due(space, later + PRUNE_GRACE_SECONDS)
        .unwrap();

    assert!(!drive.store.has_part(space, unnamed).unwrap());
    assert!(drive.store.has_part(space, parts[2]).unwrap());
}

#[test]
fn fresh_parts_are_not_swept() {
    let (_, entries) = chain(ids());
    let mut drive = open_drive(root_data(None), &entries);
    let [unnamed] = ids();
    let (space, file) = (drive.space, drive.file);

    drive
        .store
        .keep_part(space, file, unnamed, &PART_KEY)
        .unwrap();

    let docs = [file];
    let changed = drive
        .store
        .sweep_drive(space, &run(&docs, real_now()))
        .unwrap();

    assert!(changed.is_empty());
    assert!(pruned_ids(&drive).is_empty());
}

#[test]
fn deleting_the_space_forgets_pruned_blobs() {
    let (_, entries) = chain(ids());
    let mut drive = open_drive(root_data(Some(retention(0, 5))), &entries);
    let docs = [drive.file];

    drive
        .store
        .prune_drive(drive.space, &run(&docs, NOW))
        .unwrap();
    assert_eq!(pruned_ids(&drive).len(), 2);

    drive.store.delete_space(drive.space).unwrap();

    assert!(pruned_ids(&drive).is_empty());
}

#[test]
fn a_notebook_is_never_pruned() {
    let (_, entries) = chain(ids());
    let mut drive = open_drive(root_data(None), &entries);
    let [notebook] = ids();

    drive
        .store
        .save(
            &[note(notebook, notebook, "workspace", None, root_data(None))],
            false,
        )
        .unwrap();

    let docs = [drive.file];
    let refused = drive.store.prune_drive(notebook, &run(&docs, NOW));

    assert!(matches!(refused, Err(Error::Invalid)));
    assert!(matches!(
        drive.store.erase_due(notebook, NOW),
        Err(Error::Invalid)
    ));
}

#[test]
fn adoption_moves_pruned_blobs_into_the_account_drive() {
    let (_, entries) = chain(ids());
    let mut drive = open_drive(root_data(Some(retention(0, 5))), &entries);
    let docs = [drive.file];
    let [account] = ids();

    drive
        .store
        .prune_drive(drive.space, &run(&docs, NOW))
        .unwrap();
    drive
        .store
        .save(
            &[note(account, account, DRIVE, None, root_data(None))],
            false,
        )
        .unwrap();
    drive.store.adopt_drive(drive.space, account).unwrap();

    assert!(pruned_ids(&drive).is_empty());
    assert_eq!(drive.store.pruned_blobs(account).unwrap().len(), 2);
}

#[test]
fn lost_parts_are_uploaded_again_only_while_named() {
    let parts = ids();
    let (_, entries) = chain(parts);
    let mut drive = open_drive(root_data(Some(retention(0, 5))), &entries);
    let docs = [drive.file];

    assert!(drive.store.may_reupload(drive.file, parts[0]).unwrap());

    drive
        .store
        .prune_drive(drive.space, &run(&docs, NOW))
        .unwrap();

    assert!(!drive.store.may_reupload(drive.file, parts[0]).unwrap());
    assert!(drive.store.may_reupload(drive.file, parts[2]).unwrap());
    assert!(!drive.store.may_reupload(Uuid::new_v4(), parts[2]).unwrap());
}

#[test]
fn revision_hashes_pair_parts_with_their_digests() {
    let parts = ids();
    let (revisions, entries) = chain(parts);
    let drive = open_drive(root_data(None), &entries);
    let listed = drive
        .store
        .revision_hashes(drive.space, drive.file, revisions[1])
        .unwrap()
        .unwrap();

    assert_eq!(listed.parts, vec![parts[1]]);
    assert_eq!(listed.sha256, vec![HASH.to_string()]);
    assert!(
        drive
            .store
            .revision_hashes(drive.space, drive.file, Uuid::new_v4())
            .unwrap()
            .is_none()
    );
}

const DAY_SECONDS: i64 = 24 * 60 * 60;
const LATER: i64 = NOW + 7 * DAY_SECONDS;

fn second_file(drive: &mut Drive, entries: &[(Uuid, Any)]) -> Uuid {
    let [file] = ids();

    drive
        .store
        .save(
            &[note(drive.space, file, FILE, None, file_data(entries))],
            false,
        )
        .unwrap();

    file
}

fn notebook_page(drive: &mut Drive) -> (Uuid, Uuid) {
    let [notebook, page] = ids();

    drive
        .store
        .save(
            &[
                note(notebook, notebook, "workspace", None, root_data(None)),
                note(notebook, page, "page", None, file_data(&[])),
            ],
            false,
        )
        .unwrap();

    (notebook, page)
}

fn orphan_card() -> Any {
    Any::from(HashMap::from([
        ("of".to_string(), Any::from(Uuid::new_v4().to_string())),
        ("role".to_string(), Any::from("card")),
        ("sha256".to_string(), Any::from(vec![Any::from(HASH)])),
    ]))
}

fn with_orphan(data: &[u8], blob: Uuid) -> Vec<u8> {
    let doc = Doc::new();
    let derived = doc.get_or_insert_map("derived");

    doc.transact_mut()
        .apply_update(Update::decode_complete_v1(data).unwrap())
        .unwrap();
    derived.insert(&mut doc.transact_mut(), blob.to_string(), orphan_card());

    state(&doc)
}

fn add_orphan(drive: &mut Drive, blob: Uuid) {
    let stored = drive.store.get(drive.file).unwrap().unwrap();

    merge_into(drive, &with_orphan(&stored.data, blob));
}

#[test]
fn a_part_another_file_keeps_here_is_never_remembered_for_erasing() {
    let parts = ids();
    let (_, entries) = chain(parts);
    let mut drive = open_drive(root_data(Some(retention(0, 5))), &entries);
    let other = second_file(&mut drive, &[]);
    let (space, docs) = (drive.space, [drive.file]);

    drive
        .store
        .keep_part(space, other, parts[0], &PART_KEY)
        .unwrap();
    drive.store.prune_drive(space, &run(&docs, NOW)).unwrap();

    assert_eq!(pruned_ids(&drive), BTreeSet::from([parts[1]]));

    let erased = drive
        .store
        .erase_due(space, NOW + PRUNE_GRACE_SECONDS)
        .unwrap();

    assert_eq!(erased, vec![parts[1]]);
    assert!(drive.store.has_part(space, parts[0]).unwrap());
}

#[test]
fn a_part_another_file_claims_after_pruning_is_not_erased() {
    let parts = ids();
    let (_, entries) = chain(parts);
    let mut drive = open_drive(root_data(Some(retention(0, 5))), &entries);
    let other = second_file(&mut drive, &[]);
    let (space, docs) = (drive.space, [drive.file]);

    drive.store.prune_drive(space, &run(&docs, NOW)).unwrap();
    drive
        .store
        .keep_part(space, other, parts[0], &PART_KEY)
        .unwrap();

    let erased = drive
        .store
        .erase_due(space, NOW + PRUNE_GRACE_SECONDS)
        .unwrap();

    assert_eq!(erased, vec![parts[1]]);
    assert_eq!(drive.store.erased_files(space).unwrap(), vec![parts[1]]);
    assert!(drive.store.has_part(space, parts[0]).unwrap());
    assert!(pruned_ids(&drive).is_empty());
}

#[test]
fn a_part_a_notebook_page_holds_on_this_device_is_neither_remembered_nor_erased() {
    let parts = ids();
    let (_, entries) = chain(parts);
    let mut drive = open_drive(root_data(Some(retention(0, 5))), &entries);
    let (notebook, page) = notebook_page(&mut drive);
    let (space, docs) = (drive.space, [drive.file]);

    drive
        .store
        .store_asset(notebook, page, parts[0], b"Anhang")
        .unwrap();
    drive.store.prune_drive(space, &run(&docs, NOW)).unwrap();

    assert_eq!(pruned_ids(&drive), BTreeSet::from([parts[1]]));

    drive
        .store
        .erase_due(space, NOW + PRUNE_GRACE_SECONDS)
        .unwrap();

    assert_eq!(drive.store.erased_files(space).unwrap(), vec![parts[1]]);
}

#[test]
fn a_part_pruned_again_waits_a_full_grace_period_from_the_second_pruning() {
    let parts = ids();
    let (revisions, entries) = chain(parts);
    let mut drive = open_drive(root_data(Some(retention(0, 5))), &entries);
    let before = drive.store.get(drive.file).unwrap().unwrap().data;
    let (space, docs) = (drive.space, [drive.file]);
    let [reusing, newest] = ids();

    drive.store.prune_drive(space, &run(&docs, NOW)).unwrap();

    let reused = with_revision(
        &before,
        reusing,
        entry(Some(revisions[2]), OLD_MS + 3, &[parts[0]]),
    );
    let from_b = with_revision(
        &reused,
        newest,
        entry(Some(reusing), OLD_MS + 4, &[Uuid::new_v4()]),
    );

    merge_into(&mut drive, &from_b);
    drive.store.prune_drive(space, &run(&docs, LATER)).unwrap();

    let remembered = drive.store.pruned_blobs(space).unwrap();
    let erased = drive
        .store
        .erase_due(space, NOW + PRUNE_GRACE_SECONDS)
        .unwrap();

    assert!(remembered.contains(&(parts[0], LATER + PRUNE_GRACE_SECONDS)));
    assert_eq!(erased, vec![parts[1]]);
}

#[test]
fn another_file_pruning_the_same_part_never_postpones_its_erasure() {
    let parts = ids();
    let (_, entries) = chain(parts);
    let mut drive = open_drive(root_data(Some(retention(0, 5))), &entries);
    let [first, second] = ids();
    let other = second_file(
        &mut drive,
        &[
            (first, entry(None, OLD_MS, &[parts[0]])),
            (second, entry(Some(first), OLD_MS + 1, &[Uuid::new_v4()])),
        ],
    );
    let space = drive.space;

    drive
        .store
        .prune_drive(space, &run(&[drive.file], NOW))
        .unwrap();
    drive
        .store
        .prune_drive(space, &run(&[other], LATER))
        .unwrap();

    let remembered = drive.store.pruned_blobs(space).unwrap();

    assert!(remembered.contains(&(parts[0], NOW + PRUNE_GRACE_SECONDS)));
}

#[test]
fn an_orphan_swept_again_waits_a_full_grace_period_from_the_second_sweep() {
    let (_, entries) = chain(ids());
    let mut drive = open_drive(root_data(None), &entries);
    let [orphan] = ids();
    let (space, docs) = (drive.space, [drive.file]);

    add_orphan(&mut drive, orphan);
    drive.store.sweep_drive(space, &run(&docs, NOW)).unwrap();
    add_orphan(&mut drive, orphan);

    let swept = drive.store.sweep_drive(space, &run(&docs, LATER)).unwrap();

    assert_eq!(swept, vec![drive.file]);
    assert_eq!(
        drive.store.pruned_blobs(space).unwrap(),
        vec![(orphan, LATER + PRUNE_GRACE_SECONDS)]
    );
    assert!(
        drive
            .store
            .erase_due(space, NOW + PRUNE_GRACE_SECONDS)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn a_stale_part_found_again_by_the_sweep_keeps_its_first_due_time() {
    let (_, entries) = chain(ids());
    let mut drive = open_drive(root_data(None), &entries);
    let [unnamed] = ids();
    let (space, file) = (drive.space, drive.file);
    let first = real_now() + 2 * DAY_SECONDS;
    let docs = [file];

    drive
        .store
        .keep_part(space, file, unnamed, &PART_KEY)
        .unwrap();
    drive.store.sweep_drive(space, &run(&docs, first)).unwrap();
    drive
        .store
        .sweep_drive(space, &run(&docs, first + DAY_SECONDS))
        .unwrap();

    assert_eq!(
        drive.store.pruned_blobs(space).unwrap(),
        vec![(unnamed, first + PRUNE_GRACE_SECONDS)]
    );
}
