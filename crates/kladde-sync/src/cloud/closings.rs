use super::Scope;
use super::account_zone::{certificate, devices, save_one};
use super::db::{CloudDb, Record, Value};
use super::files::{outgoing, take};
use super::history::drop_assets;
use super::names::{
    self, AUTHOR, CLOSING, HEADS, HEADS_FILE, PROOF, ROTATION_CLOSING, asset, expect_kind, invalid,
    optional_bytes, optional_uuid, text_of,
};

use super::pushes::INLINE_LIMIT;
use super::shared::Shared;
use crate::Error;
use kladde_protocol::account::{Closing, DeviceClosing, MAX_SHARED_BYTES};

const PROOF_LIMIT: usize = 128;

const ROTATION_LIMIT: usize = 64 * 1024 * 1024;

pub async fn put_closing<D: CloudDb>(
    shared: &Shared<D>,
    scope: &Scope,
    closing: &DeviceClosing,
) -> Result<(), Error> {
    if closing.heads.len() > MAX_SHARED_BYTES || closing.proof.len() > PROOF_LIMIT {
        return Err(Error::Denied);
    }

    shared.ensure_space_zone(&scope.zone(), scope.space).await?;
    let record = Record::new(names::closing(scope.device), CLOSING)
        .with(AUTHOR, text_of(scope.device))
        .with(PROOF, Value::Bytes(closing.proof.clone()));

    save_heads(shared, scope, record, &closing.heads).await
}

pub async fn put_rotation<D: CloudDb>(
    shared: &Shared<D>,
    scope: &Scope,
    heads: &[u8],
    proof: &[u8],
) -> Result<(), Error> {
    shared.ensure_space_zone(&scope.zone(), scope.space).await?;
    let record =
        Record::new(ROTATION_CLOSING.into(), CLOSING).with(PROOF, Value::Bytes(proof.to_vec()));

    save_heads(shared, scope, record, heads).await
}

async fn save_heads<D: CloudDb>(
    shared: &Shared<D>,
    scope: &Scope,
    record: Record,
    heads: &[u8],
) -> Result<(), Error> {
    if heads.len() <= INLINE_LIMIT {
        let record = record.with(HEADS, Value::Bytes(heads.to_vec()));

        return save_one(shared, &scope.zone(), record, true).await;
    }

    let file = outgoing(&shared.folder, heads).await?;
    let record = record.with(HEADS_FILE, Value::Asset(file.path()));

    save_one(shared, &scope.zone(), record, true).await
}

pub async fn closings<D: CloudDb>(
    shared: &Shared<D>,
    scope: &Scope,
) -> Result<Vec<Closing>, Error> {
    let mut wanted: Vec<String> = devices(shared)
        .await?
        .iter()
        .map(|entry| names::closing(entry.cert.device))
        .collect();

    wanted.push(ROTATION_CLOSING.into());
    let found = shared.fetch(&scope.zone(), &wanted, None).await?;
    let mut lists = Vec::new();
    let mut found = found.into_iter().flatten();

    while let Some(record) = found.next() {
        match closing_of(shared, &record).await {
            Ok(list) => lists.push(list),
            Err(error) => {
                drop_assets(found);

                return Err(error);
            }
        }
    }

    Ok(lists)
}

async fn closing_of<D: CloudDb>(shared: &Shared<D>, record: &Record) -> Result<Closing, Error> {
    expect_kind(record, CLOSING)?;
    let signer = match optional_uuid(record, AUTHOR)? {
        Some(device) if record.name == names::closing(device) => {
            Some(certificate(shared, device).await?)
        }
        Some(_) => return Err(invalid()),
        None if record.name == ROTATION_CLOSING => None,
        None => return Err(invalid()),
    };

    let limit = match signer {
        Some(_) => MAX_SHARED_BYTES,
        None => ROTATION_LIMIT,
    };

    Ok(Closing {
        signer,
        heads: heads_of(record, limit).await?,
        proof: names::bytes(record, PROOF, PROOF_LIMIT)?.to_vec(),
    })
}

async fn heads_of(record: &Record, limit: usize) -> Result<Vec<u8>, Error> {
    if let Some(inline) = optional_bytes(record, HEADS, limit)? {
        return Ok(inline.to_vec());
    }

    let path = asset(record, HEADS_FILE)?.ok_or_else(invalid)?;

    take(path, limit).await
}
