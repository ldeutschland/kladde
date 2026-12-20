use super::Local;
use super::relay_requests::proof;
use crate::remote::{Discard, Erased, Remote};
use crate::{Error, account::Access};
use kladde_protocol::account::{
    Erasures, MAX_ERASURES, SignedErasure, discard_message, erase_blob_message, purge_message,
    remove_space_message,
};

use kladde_store::Store;
use std::collections::BTreeSet;
use uuid::Uuid;

fn erasure_message(access: &Access, erased: Erased, id: Uuid) -> Result<Vec<u8>, Error> {
    Ok(match erased {
        Erased::Docs => purge_message(access.account, access.space, id)?,
        Erased::Blobs => erase_blob_message(access.account, access.space, id)?,
    })
}

async fn erase(
    remote: &impl Remote,
    access: &Access,
    erased: Erased,
    id: Uuid,
) -> Result<(), Error> {
    let message = erasure_message(access, erased, id)?;

    remote
        .erase(access, erased, id, &proof(access, &message))
        .await
}

pub async fn erase_blob(remote: &impl Remote, access: &Access, id: Uuid) -> Result<(), Error> {
    erase(remote, access, Erased::Blobs, id).await
}

pub async fn remove_space(remote: &impl Remote, access: &Access, space: Uuid) -> Result<(), Error> {
    let message = remove_space_message(access.account, space)?;

    remote
        .remove_space(access, space, &proof(access, &message))
        .await
}

type Done<'a> = dyn Fn(&mut Store, Uuid) -> Result<(), kladde_store::Error> + Sync + 'a;

async fn purge_all(
    remote: &impl Remote,
    access: &Access,
    ids: Vec<Uuid>,
    erased: Erased,
    done: &Done<'_>,
    local: &impl Local,
) -> Result<Vec<Uuid>, Error> {
    let mut refused = Vec::new();

    for id in ids {
        match erase(remote, access, erased, id).await {
            Ok(()) => local.with(|store| done(store, id))?,
            Err(Error::Denied) => refused.push(id),
            Err(e) => return Err(e),
        }
    }

    Ok(refused)
}

fn signed_erasures(
    access: &Access,
    erased: Erased,
    ids: &[Uuid],
) -> Result<Vec<SignedErasure>, Error> {
    ids.iter()
        .map(|id| {
            let message = erasure_message(access, erased, *id)?;

            Ok(SignedErasure {
                id: *id,
                proof: proof(access, &message),
            })
        })
        .collect()
}

async fn erase_batch(
    remote: &impl Remote,
    access: &Access,
    erased: Erased,
    ids: &[Uuid],
) -> Result<(), Error> {
    let signed = signed_erasures(access, erased, ids)?;
    let body = match erased {
        Erased::Docs => Erasures {
            docs: signed,
            blobs: Vec::new(),
        },
        Erased::Blobs => Erasures {
            docs: Vec::new(),
            blobs: signed,
        },
    };

    remote.erase_many(access, &body).await
}

async fn purge_batched(
    remote: &impl Remote,
    access: &Access,
    ids: Vec<Uuid>,
    erased: Erased,
    done: &Done<'_>,
    local: &impl Local,
) -> Result<Vec<Uuid>, Error> {
    let mut refused = Vec::new();

    for batch in ids.chunks(MAX_ERASURES) {
        match erase_batch(remote, access, erased, batch).await {
            Ok(()) => local.with(|store| batch.iter().try_for_each(|id| done(store, *id)))?,
            Err(Error::Denied) => refused
                .extend(purge_all(remote, access, batch.to_vec(), erased, done, local).await?),
            Err(e) => return Err(e),
        }
    }

    Ok(refused)
}

async fn discard_rows(
    local: &impl Local,
    remote: &impl Remote,
    access: &Access,
) -> Result<Vec<Uuid>, Error> {
    loop {
        let Some((owner, ids)) = local.with(|store| store.discards(access.space))? else {
            return Ok(Vec::new());
        };

        let message = discard_message(access.account, access.space, owner, &ids)?;
        let signed = proof(access, &message);
        let discard = Discard {
            owner,
            ids: &ids,
            proof: &signed,
        };

        match remote.discard(access, discard).await {
            Ok(()) => local.with(|store| store.discarded(&ids))?,
            Err(Error::Denied) => return purge_singly(local, remote, access, ids).await,
            Err(e) => return Err(e),
        }
    }
}

async fn purge_singly(
    local: &impl Local,
    remote: &impl Remote,
    access: &Access,
    ids: Vec<Uuid>,
) -> Result<Vec<Uuid>, Error> {
    let done = |store: &mut Store, id: Uuid| store.discarded(&[id]);

    purge_all(remote, access, ids, Erased::Docs, &done, local).await
}

fn locate_texts(local: &impl Local, access: &Access) -> Result<(), Error> {
    let texts = local.with(|store| store.erased_texts(access.space))?;

    if texts.is_empty() {
        return Ok(());
    }

    let blobs = texts
        .into_iter()
        .map(|(doc, file)| Ok((doc, file, access.text_id(doc, file)?)))
        .collect::<Result<Vec<_>, Error>>()?;

    local.with(|store| store.erase_text_blobs(access.space, &blobs))
}

fn publishable_deletions(local: &impl Local, space: Uuid) -> Result<Vec<Uuid>, Error> {
    if local.with(|store| store.listing_waits(space))? {
        return Ok(Vec::new());
    }

    let pending = local.with(|store| store.deletions(space))?;

    Ok(listed_among(local, space, pending)?.1)
}

pub(super) fn listed_among(
    local: &impl Local,
    space: Uuid,
    ids: impl IntoIterator<Item = Uuid>,
) -> Result<(BTreeSet<Uuid>, Vec<Uuid>), Error> {
    let mut listed = BTreeSet::new();
    let mut unlisted = Vec::new();

    for id in ids {
        if local.with(|store| store.is_listed(space, id))? {
            listed.insert(id);
        } else {
            unlisted.push(id);
        }
    }

    Ok((listed, unlisted))
}

pub(super) async fn push_deletions(
    local: &impl Local,
    remote: &impl Remote,
    access: &Access,
) -> Result<Vec<Uuid>, Error> {
    let space = access.space;
    let docs = publishable_deletions(local, space)?;
    let deleted = |store: &mut Store, id: Uuid| store.deleted(id);
    let mut refused = purge_batched(remote, access, docs, Erased::Docs, &deleted, local).await?;

    refused.extend(discard_rows(local, remote, access).await?);
    locate_texts(local, access)?;
    let files = local.with(|store| store.erased_files(space))?;
    let erase = |store: &mut Store, id: Uuid| store.file_erased(space, id);

    refused.extend(purge_batched(remote, access, files, Erased::Blobs, &erase, local).await?);

    Ok(refused)
}
