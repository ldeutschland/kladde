use crate::{
    App, Result, auth::checks::device_public, bad, blobs, compat::unproven, denied, request_owner,
    space_documents,
};

use axum::{
    Extension, Json,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};

use ed25519_dalek::{Signature, VerifyingKey};
use kladde_protocol::{
    account::{Erasures, MAX_ERASURES, SignedErasure, erase_blob_message, purge_message},
    compat::Peer,
};

use std::collections::BTreeMap;
use uuid::Uuid;

const PROOF_BYTES: usize = 64;

pub(crate) type Signed = BTreeMap<Uuid, Vec<u8>>;

fn proof_bytes(text: &str) -> Result<Vec<u8>> {
    hex::decode(text)
        .ok()
        .filter(|proof| proof.len() == PROOF_BYTES)
        .ok_or_else(denied)
}

fn verified(
    key: &VerifyingKey,
    items: &[SignedErasure],
    message: impl Fn(Uuid) -> Result<Vec<u8>>,
) -> Result<Signed> {
    items
        .iter()
        .map(|item| {
            let proof = proof_bytes(&item.proof)?;
            let signature = Signature::from_slice(&proof).map_err(|_| denied())?;

            key.verify_strict(&message(item.id)?, &signature)
                .map_err(|_| denied())?;

            Ok((item.id, proof))
        })
        .collect()
}

pub async fn erase_many(
    State(relay): State<App>,
    Extension(peer): Extension<Peer>,
    headers: HeaderMap,
    Path(space): Path<Uuid>,
    Json(erasures): Json<Erasures>,
) -> Result<Response> {
    if let Some(outdated) = unproven(&peer) {
        return Ok(outdated);
    }

    if erasures.count() > MAX_ERASURES {
        return Err(bad());
    }

    let (account, device) = request_owner(&relay, &headers).await?;
    let owner = blobs::owner_for_member(&relay, account, space).await?;
    let key = device_public(&relay, account, device).await?;
    let docs = verified(&key, &erasures.docs, |id| {
        Ok(purge_message(account, space, id)?)
    })?;
    let erased = verified(&key, &erasures.blobs, |id| {
        Ok(erase_blob_message(account, space, id)?)
    })?;

    space_documents::purge_signed(&relay, (account, device), space, docs).await?;
    let blobs = erased.into_keys().collect();

    blobs::erase_listed(&relay, owner, (account, device), space, blobs).await?;

    Ok(StatusCode::NO_CONTENT.into_response())
}
