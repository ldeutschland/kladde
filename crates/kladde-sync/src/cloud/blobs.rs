use super::Scope;
use super::db::{Changes, CloudDb, Failure, Modify, Record, Value, Watcher};
use super::files::{outgoing, take};
use super::names::{
    self, BLOB, DIGEST, FILE, SIZE, asset, digest, expect_kind, int, invalid, named_id,
};

use super::shared::Shared;
use crate::Error;
use kladde_crypto as c;
use kladde_protocol::account::{BLOB_PAGE, BlobPage};
use std::path::PathBuf;
use uuid::Uuid;

#[derive(Debug, PartialEq, Eq)]
pub enum BlobPut {
    Stored,
    Exists,
}

const BLOB_KEYS: [&str; 3] = [FILE, DIGEST, SIZE];

const MAX_LISTED: usize = 4_000_000;

const MAX_LISTING_PAGES: usize = 10_000;

const BLOB_PREFIX: &str = "b.";

fn blob_ids<'a>(names: impl Iterator<Item = &'a str>) -> Vec<Uuid> {
    names
        .filter_map(|name| named_id(name, BLOB_PREFIX))
        .collect()
}

pub async fn listing<D: CloudDb>(shared: &Shared<D>, scope: &Scope) -> Result<Vec<Uuid>, Error> {
    for _ in 0..MAX_LISTING_PAGES {
        let token = shared.listing_token(scope.space);
        let page = match shared.changes(&scope.parts(), token.as_deref(), &[]).await {
            Ok(page) => page,
            Err(Failure::ZoneMissing) => {
                shared.forget_listing(scope.space);

                return Ok(Vec::new());
            }
            Err(Failure::Expired) => {
                shared.forget_listing(scope.space);
                continue;
            }
            Err(failure) => return Err(shared.lost(failure)),
        };

        if !take_listed(shared, scope, token.as_deref(), page)? {
            return Ok(shared.listing(scope.space).unwrap_or_default());
        }
    }

    Err(Error::Denied)
}

fn take_listed<D: CloudDb>(
    shared: &Shared<D>,
    scope: &Scope,
    token: Option<&[u8]>,
    page: Changes,
) -> Result<bool, Error> {
    if page.more && token == Some(page.token.as_slice()) {
        return Err(Error::Denied);
    }

    let more = page.more;
    let added = blob_ids(page.changed.iter().map(|record| record.name.as_str()));
    let gone = blob_ids(page.deleted.iter().map(String::as_str));

    if shared.update_listing(scope.space, page.token, added, gone) > MAX_LISTED {
        shared.forget_listing(scope.space);

        return Err(Error::Denied);
    }

    Ok(more)
}

pub async fn blob_page<D: CloudDb>(
    shared: &Shared<D>,
    scope: &Scope,
    after: Option<Uuid>,
) -> Result<Option<BlobPage<Uuid>>, Error> {
    let listed = match (after, shared.listing(scope.space)) {
        (Some(_), Some(cached)) => cached,
        _ => listing(shared, scope).await?,
    };

    let start = after.map_or(0, |after| listed.partition_point(|id| *id <= after));
    let blobs: Vec<Uuid> = listed[start..]
        .iter()
        .take(BLOB_PAGE as usize)
        .copied()
        .collect();
    let more = start + blobs.len() < listed.len();

    Ok(Some(BlobPage {
        next: more.then(|| blobs.last().copied()).flatten(),
        blobs,
    }))
}

pub async fn stored_bytes<D: CloudDb>(shared: &Shared<D>, scope: &Scope) -> Result<u64, Error> {
    let records = match shared.collect_changes(&scope.parts(), None, &[SIZE]).await {
        Ok(collected) => collected.changed,
        Err(Failure::ZoneMissing) => return Ok(0),
        Err(failure) => return Err(shared.lost(failure)),
    };

    records
        .iter()
        .filter(|record| named_id(&record.name, BLOB_PREFIX).is_some())
        .try_fold(0_u64, |sum, record| {
            let size = u64::try_from(int(record, SIZE)?).map_err(|_| invalid())?;

            Ok(sum.saturating_add(size))
        })
}

pub fn blob_record(id: Uuid, size: usize, hash: [u8; 32], file: PathBuf) -> Record {
    Record::new(names::blob(id), BLOB)
        .with(SIZE, Value::Int(size as i64))
        .with(DIGEST, Value::Bytes(hash.to_vec()))
        .with(FILE, Value::Asset(file))
}

pub async fn put_blob<D: CloudDb>(
    shared: &Shared<D>,
    scope: &Scope,
    id: Uuid,
    body: &[u8],
    watcher: Option<Watcher>,
) -> Result<BlobPut, Error> {
    shared
        .ensure_space_zone(&scope.parts(), scope.space)
        .await?;
    let file = outgoing(&shared.folder, body).await?;
    let record = blob_record(id, body.len(), c::digest(body), file.path());
    let modify = Modify {
        zone: scope.parts(),
        save: vec![record],
        atomic: true,
        watcher,
        ..Modify::default()
    };

    match shared.modify(modify).await {
        Ok(()) => Ok(BlobPut::Stored),
        Err(failure) if failure.of_single() == Some(&Failure::Changed) => Ok(BlobPut::Exists),
        Err(failure) => Err(shared.lost(failure)),
    }
}

pub async fn get_blob<D: CloudDb>(
    shared: &Shared<D>,
    scope: &Scope,
    id: Uuid,
    limit: usize,
    watcher: Option<Watcher>,
) -> Result<Option<Vec<u8>>, Error> {
    let name = names::blob(id);
    let found = match watcher {
        Some(watcher) => {
            shared
                .fetch_one_watched(&scope.parts(), name, Some(&BLOB_KEYS), watcher)
                .await?
        }
        None => {
            shared
                .fetch_one(&scope.parts(), name, Some(&BLOB_KEYS))
                .await?
        }
    };

    let Some(record) = found else {
        return Ok(None);
    };

    expect_kind(&record, BLOB)?;
    let path = asset(&record, FILE)?.ok_or_else(invalid)?;
    let body = take(path, limit).await?;

    if c::digest(&body) != digest(&record)? {
        return Err(invalid());
    }

    Ok(Some(body))
}
