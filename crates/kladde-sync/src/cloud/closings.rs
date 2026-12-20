use super::Scope;
use super::account_zone::{certificate, devices, save_one};
use super::db::{CloudDb, Record, Value};
use super::files::{outgoing, take};
use super::history::drop_assets;
use super::names::{
    self, AUTHOR, CLOSING, HEADS, HEADS_FILE, PROOF, asset, expect_kind, invalid, optional_bytes,
    optional_uuid, text_of,
};

use super::pushes::INLINE_LIMIT;
use super::shared::Shared;
use crate::Error;
use kladde_protocol::account::{Closing, DeviceClosing, MAX_SHARED_BYTES};

const PROOF_LIMIT: usize = 128;

const ROTATION_LIMIT: usize = 64 * 1024 * 1024;

const CLOSING_KEYS: [&str; 4] = [AUTHOR, PROOF, HEADS, HEADS_FILE];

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
    identity: &[u8; 32],
    (heads, proof): (&[u8], &[u8]),
) -> Result<(), Error> {
    shared.ensure_space_zone(&scope.zone(), scope.space).await?;
    let record = Record::new(names::rotation_closing(identity), CLOSING)
        .with(PROOF, Value::Bytes(proof.to_vec()));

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
    identity: &[u8; 32],
) -> Result<Vec<Closing>, Error> {
    let rotation = names::rotation_closing(identity);
    let mut wanted: Vec<String> = devices(shared)
        .await?
        .iter()
        .map(|entry| names::closing(entry.cert.device))
        .collect();

    wanted.push(rotation.clone());
    let found = shared
        .fetch(&scope.zone(), &wanted, Some(&CLOSING_KEYS))
        .await?;
    let mut lists = Vec::new();
    let mut found = found.into_iter().flatten();

    while let Some(record) = found.next() {
        match closing_of(shared, &record, &rotation).await {
            Ok(list) => lists.push(list),
            Err(Error::Protocol(_)) => drop_assets(std::iter::once(record)),
            Err(error) => {
                drop_assets(found);

                return Err(error);
            }
        }
    }

    Ok(lists)
}

async fn closing_of<D: CloudDb>(
    shared: &Shared<D>,
    record: &Record,
    rotation: &str,
) -> Result<Closing, Error> {
    expect_kind(record, CLOSING)?;
    let signer = match optional_uuid(record, AUTHOR)? {
        Some(device) if record.name == names::closing(device) => {
            Some(certificate(shared, device).await?)
        }
        Some(_) => return Err(invalid()),
        None if record.name == rotation => None,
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
