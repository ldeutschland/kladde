use super::Scope;
use super::account_zone::{certificate, delete_quietly};
use super::db::{Changes, CloudDb, Failure, Record};
use super::names::{
    self, AUTHOR, BASE, HEAD, Name, PROOF, SEQ, TOMBSTONE, expect_kind, optional_int, seq_and_base,
};

use super::shared::Shared;
use crate::Error;
use kladde_protocol::{
    self as p,
    account::{SpaceState, Tombstone},
};

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

const KEPT_TOKENS: i64 = 8;

const PROOF_LIMIT: usize = 128;

const MAX_PAGES: u32 = 10_000;

const MAX_RECORDS: u64 = 1_000_000;

const FEED_KEYS: [&str; 4] = [SEQ, BASE, AUTHOR, PROOF];

#[derive(Default, Serialize, Deserialize)]
struct Scan {
    heads: BTreeMap<Uuid, (i64, i64)>,
    tombstones: BTreeMap<Uuid, (Uuid, Vec<u8>)>,
    updates: Vec<(Uuid, i64, String)>,
    counters: Vec<(Uuid, i64, String)>,
}

#[derive(Clone, Serialize, Deserialize)]
struct Progress {
    after: i64,
    token: Option<Vec<u8>>,
    pages: u32,
    records: u64,
}

enum Fed {
    Scanned(Scan, Vec<u8>),
    Expired,
    NoZone,
}

impl Scan {
    fn absorb(&mut self, later: Scan) {
        self.heads.extend(later.heads);
        self.tombstones.extend(later.tombstones);
        self.updates.extend(later.updates);
        self.counters.extend(later.counters);
    }
}

impl Progress {
    fn advance(&mut self, page: Changes) -> Result<(), Error> {
        let stalled = page.more && self.token.as_deref() == Some(page.token.as_slice());

        self.records = self.records.saturating_add(page.changed.len() as u64);

        if stalled || self.records > MAX_RECORDS || self.pages >= MAX_PAGES {
            return Err(Error::Denied);
        }

        self.token = Some(page.token);

        Ok(())
    }
}

fn key(scope: &Scope, name: &str) -> String {
    format!("cloud:{}:{}:{name}", scope.account, scope.space)
}

fn mark_key(scope: &Scope) -> String {
    key(scope, "mark")
}

fn token_key(scope: &Scope, mark: i64) -> String {
    key(scope, &format!("token:{mark}"))
}

fn kept_key(scope: &Scope) -> String {
    key(scope, "kept")
}

fn scan_key(scope: &Scope) -> String {
    key(scope, "scan")
}

fn page_key(scope: &Scope, page: u32) -> String {
    key(scope, &format!("scan:{page}"))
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
    let Some((progress, scan)) = scan_start(shared, scope, after)? else {
        return Ok(restart());
    };

    let (scan, token) = match feed(shared, scope, progress, scan).await? {
        Fed::Scanned(scan, token) => (scan, token),
        Fed::Expired | Fed::NoZone => return Ok(restart()),
    };

    if after == 0 {
        collect_garbage(shared, scope, &scan).await;
    }

    let mark = remember_token(shared, scope, &token, after)?;

    state_of(shared, scan, mark).await
}

fn scan_start<D: CloudDb>(
    shared: &Shared<D>,
    scope: &Scope,
    after: i64,
) -> Result<Option<(Progress, Scan)>, Error> {
    let saved = saved_progress(shared, scope)?;

    if let Some(progress) = saved.as_ref().filter(|saved| saved.after == after)
        && let Some(scan) = saved_pages(shared, scope, progress)?
    {
        return Ok(Some((progress.clone(), scan)));
    }

    let Some(fresh) = fresh_start(shared, scope, after)? else {
        return Ok(None);
    };

    if let Some(stale) = saved {
        discard(shared, scope, &stale)?;
    }

    Ok(Some((fresh, Scan::default())))
}

fn fresh_start<D: CloudDb>(
    shared: &Shared<D>,
    scope: &Scope,
    after: i64,
) -> Result<Option<Progress>, Error> {
    let token = match after {
        0 => None,
        mark => match shared.memo.recall(&token_key(scope, mark))? {
            Some(token) => Some(token),
            None => return Ok(None),
        },
    };

    Ok(Some(Progress {
        after,
        token,
        pages: 0,
        records: 0,
    }))
}

async fn feed<D: CloudDb>(
    shared: &Shared<D>,
    scope: &Scope,
    mut progress: Progress,
    mut scan: Scan,
) -> Result<Fed, Error> {
    loop {
        if shared.db.pause_requested() {
            return Err(Error::Busy);
        }

        let page = match shared
            .changes(&scope.zone(), progress.token.as_deref(), &FEED_KEYS)
            .await
        {
            Ok(page) => page,
            Err(failure) => return ended(shared, scope, &progress, failure),
        };

        let more = page.more;
        let taken = scan_of(&page.changed)?;

        if let Err(error) = progress.advance(page) {
            discard(shared, scope, &progress)?;

            return Err(error);
        }

        if !more {
            scan.absorb(taken);
            discard(shared, scope, &progress)?;

            return Ok(Fed::Scanned(scan, progress.token.unwrap_or_default()));
        }

        keep_page(shared, scope, &mut progress, &taken)?;
        scan.absorb(taken);
    }
}

fn ended<D: CloudDb>(
    shared: &Shared<D>,
    scope: &Scope,
    progress: &Progress,
    failure: Failure,
) -> Result<Fed, Error> {
    let fed = match failure {
        Failure::Expired => Fed::Expired,
        Failure::ZoneMissing => Fed::NoZone,
        other => return Err(shared.lost(other)),
    };

    discard(shared, scope, progress)?;

    Ok(fed)
}

fn scan_of(records: &[Record]) -> Result<Scan, Error> {
    let mut scan = Scan::default();

    for record in records {
        take_record(&mut scan, record)?;
    }

    Ok(scan)
}

fn take_record(scan: &mut Scan, record: &Record) -> Result<(), Error> {
    match Name::parse(&record.name) {
        Name::Head(doc) => {
            expect_kind(record, HEAD)?;

            scan.heads.insert(doc, seq_and_base(record)?);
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

fn keep_page<D: CloudDb>(
    shared: &Shared<D>,
    scope: &Scope,
    progress: &mut Progress,
    taken: &Scan,
) -> Result<(), Error> {
    let page = p::encode(taken).map_err(|_| Error::Storage)?;

    shared.memo.keep(&page_key(scope, progress.pages), &page)?;
    progress.pages += 1;
    let saved = p::encode(&*progress).map_err(|_| Error::Storage)?;

    shared.memo.keep(&scan_key(scope), &saved)
}

fn saved_progress<D: CloudDb>(
    shared: &Shared<D>,
    scope: &Scope,
) -> Result<Option<Progress>, Error> {
    let Some(bytes) = shared.memo.recall(&scan_key(scope))? else {
        return Ok(None);
    };

    match p::decode::<Progress>(&bytes) {
        Ok(progress) => Ok(Some(progress)),
        Err(_) => shared.memo.forget(&scan_key(scope)).map(|()| None),
    }
}

fn saved_pages<D: CloudDb>(
    shared: &Shared<D>,
    scope: &Scope,
    progress: &Progress,
) -> Result<Option<Scan>, Error> {
    let mut scan = Scan::default();

    for page in 0..progress.pages {
        let Some(bytes) = shared.memo.recall(&page_key(scope, page))? else {
            return Ok(None);
        };

        let Ok(taken) = p::decode::<Scan>(&bytes) else {
            return Ok(None);
        };

        scan.absorb(taken);
    }

    Ok(Some(scan))
}

fn discard<D: CloudDb>(
    shared: &Shared<D>,
    scope: &Scope,
    progress: &Progress,
) -> Result<(), Error> {
    if progress.pages == 0 {
        return Ok(());
    }

    for page in 0..progress.pages {
        shared.memo.forget(&page_key(scope, page))?;
    }

    shared.memo.forget(&scan_key(scope))
}

fn recalled_mark<D: CloudDb>(shared: &Shared<D>, key: &str) -> Result<i64, Error> {
    Ok(shared
        .memo
        .recall(key)?
        .and_then(|bytes| bytes.try_into().ok())
        .map_or(0, i64::from_le_bytes))
}

fn remember_token<D: CloudDb>(
    shared: &Shared<D>,
    scope: &Scope,
    token: &[u8],
    after: i64,
) -> Result<i64, Error> {
    let mark = recalled_mark(shared, &mark_key(scope))?
        .checked_add(1)
        .ok_or(Error::Storage)?;
    let oldest = mark - KEPT_TOKENS;
    let kept = keep_base(shared, scope, after, oldest)?;

    shared.memo.keep(&token_key(scope, mark), token)?;
    shared.memo.keep(&mark_key(scope), &mark.to_le_bytes())?;

    if oldest != kept {
        shared.memo.forget(&token_key(scope, oldest))?;
    }

    Ok(mark)
}

fn keep_base<D: CloudDb>(
    shared: &Shared<D>,
    scope: &Scope,
    after: i64,
    oldest: i64,
) -> Result<i64, Error> {
    let kept = recalled_mark(shared, &kept_key(scope))?;

    if after == 0 || after == kept {
        return Ok(kept);
    }

    if kept > 0 && kept < oldest {
        shared.memo.forget(&token_key(scope, kept))?;
    }

    shared.memo.keep(&kept_key(scope), &after.to_le_bytes())?;

    Ok(after)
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
