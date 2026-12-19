use super::Scope;
use super::account_zone::{certificate, delete_quietly};
use super::db::{CloudDb, Failure, Record};
use super::names::{
    self, AUTHOR, BASE, HEAD, Name, PROOF, SEQ, TOMBSTONE, expect_kind, int, optional_int,
};

use super::shared::Shared;
use crate::Error;
use kladde_protocol::account::{SpaceState, Tombstone};
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

const KEPT_TOKENS: i64 = 8;

const PROOF_LIMIT: usize = 128;

const FEED_KEYS: [&str; 4] = [SEQ, BASE, AUTHOR, PROOF];

#[derive(Default)]
struct Scan {
    heads: BTreeMap<Uuid, (i64, i64)>,
    tombstones: BTreeMap<Uuid, (Uuid, Vec<u8>)>,
    updates: Vec<(Uuid, i64, String)>,
    counters: Vec<(Uuid, i64, String)>,
}

enum Fed {
    Scanned(Scan, Vec<u8>),
    Expired,
    NoZone,
}

fn mark_key(scope: &Scope) -> String {
    format!("cloud:{}:{}:mark", scope.account, scope.space)
}

fn token_key(scope: &Scope, mark: i64) -> String {
    format!("cloud:{}:{}:token:{mark}", scope.account, scope.space)
}

fn restart() -> SpaceState {
    SpaceState {
        docs: Vec::new(),
        deleted: Vec::new(),
        tombstones: Vec::new(),
        signers: Vec::new(),
        checkpoints: true,
        mark: Some(0),
    }
}

pub async fn space_state<D: CloudDb>(
    shared: &Shared<D>,
    scope: &Scope,
    after: i64,
) -> Result<SpaceState, Error> {
    let token = match after {
        0 => None,
        mark => match shared.memo.recall(&token_key(scope, mark))? {
            Some(token) => Some(token),
            None => return Ok(restart()),
        },
    };

    let (scan, token) = match feed(shared, scope, token.as_deref()).await? {
        Fed::Scanned(scan, token) => (scan, token),
        Fed::Expired | Fed::NoZone => return Ok(restart()),
    };

    if after == 0 {
        collect_garbage(shared, scope, &scan).await;
    }

    let mark = remember_token(shared, scope, &token)?;

    state_of(shared, scan, mark).await
}

async fn feed<D: CloudDb>(
    shared: &Shared<D>,
    scope: &Scope,
    from: Option<&[u8]>,
) -> Result<Fed, Error> {
    let mut scan = Scan::default();
    let mut token = from.map(<[u8]>::to_vec);
    let zone = scope.zone();

    loop {
        let page = match shared.changes(&zone, token.as_deref(), &FEED_KEYS).await {
            Ok(page) => page,
            Err(Failure::Expired) => return Ok(Fed::Expired),
            Err(Failure::ZoneMissing) => return Ok(Fed::NoZone),
            Err(failure) => return Err(shared.lost(failure)),
        };

        for record in &page.changed {
            take_record(&mut scan, record)?;
        }

        token = Some(page.token);

        if !page.more {
            return Ok(Fed::Scanned(scan, token.unwrap_or_default()));
        }
    }
}

fn take_record(scan: &mut Scan, record: &Record) -> Result<(), Error> {
    match Name::parse(&record.name) {
        Name::Head(doc) => {
            expect_kind(record, HEAD)?;
            let base = optional_int(record, BASE)?.unwrap_or(0);

            scan.heads.insert(doc, (int(record, SEQ)?, base));
        }
        Name::Tombstone(doc) => {
            expect_kind(record, TOMBSTONE)?;
            let device = names::uuid(record, AUTHOR)?;
            let proof = names::bytes(record, PROOF, PROOF_LIMIT)?.to_vec();

            scan.tombstones.insert(doc, (device, proof));
        }
        Name::Update(doc, seq) => scan.updates.push((doc, seq, record.name.clone())),
        Name::Counter(doc, ..) => {
            let seq = optional_int(record, SEQ)?.unwrap_or(0);

            scan.counters.push((doc, seq, record.name.clone()));
        }
        Name::Closing(_) | Name::Other => {}
    }

    Ok(())
}

fn remember_token<D: CloudDb>(
    shared: &Shared<D>,
    scope: &Scope,
    token: &[u8],
) -> Result<i64, Error> {
    let last = shared
        .memo
        .recall(&mark_key(scope))?
        .and_then(|bytes| bytes.try_into().ok())
        .map_or(0, i64::from_le_bytes);
    let mark = last.checked_add(1).ok_or(Error::Storage)?;

    shared.memo.keep(&token_key(scope, mark), token)?;
    shared.memo.keep(&mark_key(scope), &mark.to_le_bytes())?;
    shared.memo.forget(&token_key(scope, mark - KEPT_TOKENS))?;

    Ok(mark)
}

async fn state_of<D: CloudDb>(
    shared: &Shared<D>,
    scan: Scan,
    mark: i64,
) -> Result<SpaceState, Error> {
    let mut signers = BTreeMap::new();
    let mut tombstones = Vec::with_capacity(scan.tombstones.len());

    for (doc, (device, proof)) in &scan.tombstones {
        if !signers.contains_key(device) {
            signers.insert(*device, certificate(shared, *device).await?);
        }

        tombstones.push(Tombstone {
            doc: *doc,
            device: *device,
            proof: proof.clone(),
        });
    }

    let docs = scan
        .heads
        .iter()
        .filter(|(doc, _)| !scan.tombstones.contains_key(doc))
        .map(|(doc, (seq, _))| (*doc, *seq))
        .collect();

    Ok(SpaceState {
        docs,
        deleted: scan.tombstones.keys().copied().collect(),
        tombstones,
        signers: signers.into_values().collect(),
        checkpoints: true,
        mark: Some(mark),
    })
}

fn is_garbage(scan: &Scan, doc: &Uuid, seq: i64) -> bool {
    if scan.tombstones.contains_key(doc) {
        return true;
    }

    scan.heads
        .get(doc)
        .is_some_and(|(_, base)| seq > 0 && seq < *base)
}

async fn collect_garbage<D: CloudDb>(shared: &Shared<D>, scope: &Scope, scan: &Scan) {
    let doomed: BTreeSet<String> = scan
        .updates
        .iter()
        .chain(&scan.counters)
        .filter(|(doc, seq, _)| is_garbage(scan, doc, *seq))
        .map(|(.., name)| name.clone())
        .chain(
            scan.heads
                .keys()
                .filter(|doc| scan.tombstones.contains_key(doc))
                .map(|doc| names::head(*doc)),
        )
        .collect();

    if !doomed.is_empty() {
        let _ = delete_quietly(shared, &scope.zone(), doomed.into_iter().collect()).await;
    }
}
