use super::account_zone::{delete_quietly, save_removal};
use super::db::{CloudDb, Failure, Modify, Record, Value};
use super::names::{
    self, AUTHOR, BASE, HEAD, PROOF, SEQ, TOMBSTONE, expect_kind, invalid, seq_and_base, text_of,
};

use super::pushes::update_names;
use super::shared::Shared;
use super::{BATCH_RECORDS, Scope};
use crate::{
    Error,
    remote::{Discard, Erased},
};

use kladde_protocol::account::{Erasures, MAX_ERASURES};
use uuid::Uuid;

const PROOF_BYTES: usize = 64;

const DISCARD_LIMIT: usize = 2500;

fn hex_digit(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        _ => None,
    }
}

pub fn proof_bytes(proof: &str) -> Result<Vec<u8>, Error> {
    let text = proof.as_bytes();

    if text.len() != PROOF_BYTES * 2 {
        return Err(Error::Denied);
    }

    text.chunks(2)
        .map(|pair| Some(hex_digit(pair[0])? * 16 + hex_digit(pair[1])?))
        .collect::<Option<Vec<u8>>>()
        .ok_or(Error::Denied)
}

pub async fn erase<D: CloudDb>(
    shared: &Shared<D>,
    scope: &Scope,
    erased: Erased,
    id: Uuid,
    proof: &str,
) -> Result<(), Error> {
    let proof = proof_bytes(proof)?;

    match erased {
        Erased::Docs => purge(shared, scope, &[(id, proof)]).await,
        Erased::Blobs => erase_blobs(shared, scope, &[id]).await,
    }
}

pub async fn erase_many<D: CloudDb>(
    shared: &Shared<D>,
    scope: &Scope,
    erasures: &Erasures,
) -> Result<(), Error> {
    if erasures.count() > MAX_ERASURES {
        return Err(Error::Denied);
    }

    let docs = erasures
        .docs
        .iter()
        .map(|signed| Ok((signed.id, proof_bytes(&signed.proof)?)))
        .collect::<Result<Vec<_>, Error>>()?;
    let blobs: Vec<Uuid> = erasures.blobs.iter().map(|signed| signed.id).collect();

    for signed in &erasures.blobs {
        proof_bytes(&signed.proof)?;
    }

    purge(shared, scope, &docs).await?;

    erase_blobs(shared, scope, &blobs).await
}

async fn purge<D: CloudDb>(
    shared: &Shared<D>,
    scope: &Scope,
    docs: &[(Uuid, Vec<u8>)],
) -> Result<(), Error> {
    if docs.is_empty() {
        return Ok(());
    }

    shared.ensure_space_zone(&scope.zone(), scope.space).await?;
    write_tombstones(shared, scope, docs).await?;
    let ids: Vec<Uuid> = docs.iter().map(|(doc, _)| *doc).collect();
    let doomed = doc_records(shared, &scope.zone(), &ids).await?;

    delete_quietly(shared, &scope.zone(), doomed).await
}

async fn write_tombstones<D: CloudDb>(
    shared: &Shared<D>,
    scope: &Scope,
    docs: &[(Uuid, Vec<u8>)],
) -> Result<(), Error> {
    for chunk in docs.chunks(BATCH_RECORDS) {
        let save = chunk
            .iter()
            .map(|(doc, proof)| {
                Record::new(names::tombstone(*doc), TOMBSTONE)
                    .with(AUTHOR, text_of(scope.device))
                    .with(PROOF, Value::Bytes(proof.clone()))
            })
            .collect();
        let modify = Modify {
            zone: scope.zone(),
            save,
            ..Modify::default()
        };

        match shared.modify(modify).await {
            Ok(()) => {}
            Err(Failure::Partial(failures))
                if failures
                    .values()
                    .all(|failure| *failure == Failure::Changed) => {}
            Err(failure) => return Err(shared.lost(failure)),
        }
    }

    Ok(())
}

async fn doc_records<D: CloudDb>(
    shared: &Shared<D>,
    zone: &str,
    docs: &[Uuid],
) -> Result<Vec<String>, Error> {
    let heads: Vec<String> = docs.iter().map(|doc| names::head(*doc)).collect();
    let found = shared.fetch(zone, &heads, Some(&[SEQ, BASE])).await?;
    let mut doomed = Vec::new();

    for ((doc, name), head) in docs.iter().zip(heads).zip(found) {
        let Some(head) = head else {
            continue;
        };

        expect_kind(&head, HEAD)?;
        let (last, base) = seq_and_base(&head)?;
        let end = last.checked_add(1).ok_or_else(invalid)?;

        doomed.extend(update_names(shared, zone, *doc, base.max(1)..end).await?);
        doomed.push(name);
    }

    Ok(doomed)
}

async fn erase_blobs<D: CloudDb>(
    shared: &Shared<D>,
    scope: &Scope,
    ids: &[Uuid],
) -> Result<(), Error> {
    if ids.is_empty() {
        return Ok(());
    }

    let doomed = ids.iter().map(|id| names::blob(*id)).collect();

    delete_quietly(shared, &scope.parts(), doomed).await
}

pub async fn discard<D: CloudDb>(
    shared: &Shared<D>,
    scope: &Scope,
    discard: Discard<'_>,
) -> Result<(), Error> {
    if discard.ids.len() > DISCARD_LIMIT {
        return Err(Error::Denied);
    }

    proof_bytes(discard.proof)?;
    let owner = names::tombstone(discard.owner);

    if shared
        .fetch_one(&scope.zone(), owner, Some(&[]))
        .await?
        .is_none()
    {
        return Err(Error::Denied);
    }

    let doomed = doc_records(shared, &scope.zone(), discard.ids).await?;

    delete_quietly(shared, &scope.zone(), doomed).await
}

pub async fn remove_space<D: CloudDb>(
    shared: &Shared<D>,
    scope: &Scope,
    space: Uuid,
    proof: &str,
) -> Result<(), Error> {
    save_removal(shared, space, scope.device, proof_bytes(proof)?).await?;
    shared.drop_zone(&names::space_zone(space)).await?;

    shared.drop_zone(&names::parts_zone(space)).await
}
