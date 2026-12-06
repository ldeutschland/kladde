#![no_main]
use arbitrary::{Arbitrary, Unstructured};
use kladde_fuzz::fixture::v4;
use kladde_store::{
    Limits, RETENTION_DAYS, RETENTION_MAX, Retention, Revision, heads_of, prunable, prune_doc,
    retention_of,
};

use libfuzzer_sys::fuzz_target;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use uuid::Uuid;
use yrs::{Any, Doc, Map, Out, ReadTxn, Transact};

const MAX_REVISIONS: usize = 40;
const MAX_PARTS: usize = 6;
const DAY_MS: i64 = 24 * 60 * 60 * 1000;
const PART_SLOT: u8 = 0x80;
const DERIVED_SLOT: u8 = 0xC0;
const HASH: &str = "0000000000000000000000000000000000000000000000000000000000000000";

#[derive(Arbitrary, Debug)]
struct Listed {
    slot: u8,
    base: Option<u8>,
    age_days: u16,
    dropped: bool,
    parts: Vec<u8>,
}

#[derive(Arbitrary, Debug)]
struct Input {
    revisions: Vec<Listed>,
    days: u8,
    max: u8,
    here: Vec<u8>,
    there: Vec<u8>,
    limit_revisions: u8,
    limit_parts: u8,
    derived: Vec<(u8, u8)>,
    #[arbitrary(with = rest)]
    settings: Vec<u8>,
}

fn rest(u: &mut Unstructured) -> arbitrary::Result<Vec<u8>> {
    let length = u.len();

    Ok(u.bytes(length)?.to_vec())
}

fn id(slot: u8, kind: u8) -> Uuid {
    let mut bytes = [kind; 16];

    bytes[15] = slot;

    v4(bytes)
}

fn revision(listed: &Listed, known: &BTreeSet<u8>, now_ms: i64) -> Revision {
    let parts: BTreeSet<Uuid> = listed
        .parts
        .iter()
        .take(MAX_PARTS)
        .map(|slot| id(*slot, PART_SLOT))
        .collect();

    Revision {
        id: id(listed.slot, 0),
        name: "x".into(),
        media: String::new(),
        size: 1,
        parts: parts.into_iter().collect(),
        base: listed
            .base
            .filter(|base| *base != listed.slot && known.contains(base))
            .map(|base| id(base, 0)),
        at: now_ms - i64::from(listed.age_days) * DAY_MS / 4,
        modified: 0,
        dropped: listed.dropped,
    }
}

fn revisions_of(input: &Input, now_ms: i64) -> Vec<Revision> {
    let mut seen = BTreeSet::new();
    let unique: Vec<&Listed> = input
        .revisions
        .iter()
        .filter(|listed| seen.insert(listed.slot))
        .take(MAX_REVISIONS)
        .collect();
    let known: BTreeSet<u8> = unique.iter().map(|listed| listed.slot).collect();

    unique
        .into_iter()
        .map(|listed| revision(listed, &known, now_ms))
        .collect()
}

fn protected(slots: &[u8]) -> BTreeSet<Uuid> {
    slots.iter().map(|slot| id(*slot, 0)).collect()
}

fn kept(revisions: &[Revision], removed: &BTreeSet<Uuid>) -> Vec<Revision> {
    revisions
        .iter()
        .filter(|revision| !removed.contains(&revision.id))
        .cloned()
        .collect()
}

fn sorted_heads(revisions: &[Revision]) -> BTreeSet<Uuid> {
    heads_of(revisions).into_iter().collect()
}

fn guarded_lineage(revisions: &[Revision], start: Uuid, guarded: &BTreeSet<Uuid>) -> bool {
    let by_id: BTreeMap<Uuid, &Revision> = revisions.iter().map(|r| (r.id, r)).collect();
    let mut seen = BTreeSet::new();
    let mut next = Some(start);

    while let Some(id) = next {
        if !seen.insert(id) {
            return false;
        }

        if guarded.contains(&id) {
            return true;
        }

        next = by_id
            .get(&id)
            .and_then(|r| r.base)
            .filter(|b| by_id.contains_key(b));
    }

    false
}

fn over(revisions: &[Revision], limits: Limits) -> bool {
    let parts: usize = revisions.iter().map(|r| r.parts.len()).sum();

    revisions.len() > limits.revisions || parts > limits.parts
}

fn check_removal(
    revisions: &[Revision],
    protected: &BTreeSet<Uuid>,
    removed: &BTreeSet<Uuid>,
    limits: Limits,
) {
    let ids: BTreeSet<Uuid> = revisions.iter().map(|r| r.id).collect();
    let heads = sorted_heads(revisions);
    let left = kept(revisions, removed);
    let guarded: BTreeSet<Uuid> = heads.iter().chain(protected).copied().collect();

    assert!(removed.is_subset(&ids));
    assert!(removed.is_disjoint(&guarded));
    assert_eq!(sorted_heads(&left), heads);

    for revision in revisions.iter().filter(|r| removed.contains(&r.id)) {
        if let Some(base) = revision.base.filter(|base| ids.contains(base)) {
            assert!(removed.contains(&base));
        }
    }

    if over(&left, limits) && !heads.is_empty() {
        assert!(
            left.iter()
                .all(|r| guarded_lineage(revisions, r.id, &guarded))
        );
    }
}

fn entry(revision: &Revision) -> Any {
    let parts: Vec<Any> = revision
        .parts
        .iter()
        .map(|p| Any::from(p.to_string()))
        .collect();

    Any::from(HashMap::from([
        ("name".to_string(), Any::from("x")),
        ("size".to_string(), Any::from(1.0)),
        (
            "sha256".to_string(),
            Any::from(vec![Any::from(HASH); parts.len()]),
        ),
        ("parts".to_string(), Any::from(parts)),
        ("at".to_string(), Any::from(revision.at as f64)),
        ("modified".to_string(), Any::from(0.0)),
    ]))
}

fn derived_entry(of: Uuid) -> Any {
    Any::from(HashMap::from([
        ("of".to_string(), Any::from(of.to_string())),
        ("role".to_string(), Any::from("card")),
        ("sha256".to_string(), Any::from(vec![Any::from(HASH)])),
    ]))
}

fn doc_of(revisions: &[Revision], derived: &[(u8, u8)]) -> Doc {
    let doc = Doc::new();
    let files = doc.get_or_insert_map("files");
    let listed = doc.get_or_insert_map("derived");
    let mut txn = doc.transact_mut();

    for revision in revisions.iter().filter(|r| !r.parts.is_empty()) {
        files.insert(&mut txn, revision.id.to_string(), entry(revision));
    }

    for (blob, of) in derived.iter().take(MAX_REVISIONS) {
        listed.insert(
            &mut txn,
            id(*blob, DERIVED_SLOT).to_string(),
            derived_entry(id(*of, 0)),
        );
    }

    drop(txn);

    doc
}

fn strings<T: ReadTxn>(map: &yrs::MapRef, tx: &T) -> Vec<(String, Out)> {
    map.iter(tx)
        .map(|(key, value)| (key.to_string(), value))
        .collect()
}

fn named_after(doc: &Doc) -> BTreeSet<String> {
    let files = doc.get_or_insert_map("files");
    let derived = doc.get_or_insert_map("derived");
    let tx = doc.transact();
    let mut named = BTreeSet::new();

    for (key, value) in strings(&files, &tx) {
        named.insert(key);

        if let Out::Any(Any::Map(fields)) = value
            && let Some(Any::Array(parts)) = fields.get("parts")
        {
            named.extend(parts.iter().map(|part| part.to_string()));
        }
    }

    named.extend(strings(&derived, &tx).into_iter().map(|(key, _)| key));

    named
}

fn check_doc(revisions: &[Revision], removed: &BTreeSet<Uuid>, derived: &[(u8, u8)]) {
    let doc = doc_of(revisions, derived);
    let dropped = prune_doc(&doc, removed);
    let named = named_after(&doc);
    let files = doc.get_or_insert_map("files");
    let tx = doc.transact();

    assert!(
        removed
            .iter()
            .all(|id| files.get(&tx, &id.to_string()).is_none())
    );
    assert!(
        dropped
            .iter()
            .all(|blob| !named.contains(&blob.to_string()))
    );
}

fn retention(input: &Input) -> Retention {
    Retention {
        days: RETENTION_DAYS[usize::from(input.days) % RETENTION_DAYS.len()],
        max: RETENTION_MAX[usize::from(input.max) % RETENTION_MAX.len()],
    }
}

fn limits(input: &Input) -> Limits {
    Limits {
        revisions: usize::from(input.limit_revisions % 48),
        parts: usize::from(input.limit_parts) * 2,
    }
}

fuzz_target!(|input: Input| {
    let _ = retention_of(&input.settings);
    let now_ms = 1_700_000_000_000;
    let revisions = revisions_of(&input, now_ms);
    let (here, there) = (protected(&input.here), protected(&input.there));
    let chosen = retention(&input);
    let limits = limits(&input);
    let on_a = prunable(&revisions, chosen, &here, now_ms, limits);
    let on_b = prunable(&revisions, chosen, &there, now_ms, limits);
    let both: BTreeSet<Uuid> = on_a.union(&on_b).copied().collect();

    check_removal(&revisions, &here, &on_a, limits);
    check_removal(&revisions, &there, &on_b, limits);
    assert_eq!(
        sorted_heads(&kept(&revisions, &both)),
        sorted_heads(&revisions)
    );
    check_doc(&revisions, &on_a, &input.derived);
});
