use super::{
    relay_blobs::Refusal,
    transfers::{self, Direction, Watched},
};

use crate::{drive::offline::PART_ESTIMATE, sync::icloud::IcloudRemote};
use kladde_protocol::MAX_ENCODED_ATTACHMENT;
use kladde_sync::{Error, account::Access, cloud::BlobPut};
use reqwest::StatusCode;
use uuid::Uuid;

const UPLOAD_FAILED: &str = "Upload failed";

pub async fn put_sealed(
    remote: &IcloudRemote,
    access: &Access,
    id: Uuid,
    body: &[u8],
) -> Result<StatusCode, String> {
    let status = match remote.put_blob(access, id, body).await {
        Ok(BlobPut::Stored) => StatusCode::CREATED,
        Ok(BlobPut::Exists) => StatusCode::CONFLICT,
        Err(Error::Full) => StatusCode::INSUFFICIENT_STORAGE,
        Err(Error::Busy) => StatusCode::TOO_MANY_REQUESTS,
        Err(Error::Auth | Error::Denied | Error::CloudAccount | Error::CloudReset) => {
            StatusCode::UNAUTHORIZED
        }
        Err(_) => return Err(UPLOAD_FAILED.into()),
    };

    if status == StatusCode::CREATED {
        transfers::advance(Direction::Up, id, body.len());
    }

    Ok(status)
}

fn refusal_of(error: Error) -> Refusal {
    match error {
        Error::Busy => Refusal::Busy,
        Error::Network => Refusal::Unreachable,
        Error::Protocol(_) => Refusal::Invalid,
        _ => Refusal::Denied,
    }
}

pub async fn get_sealed(
    remote: &IcloudRemote,
    access: &Access,
    id: Uuid,
    limit: usize,
) -> Result<Vec<u8>, Refusal> {
    match remote.get_blob(access, id, limit).await {
        Ok(Some(bytes)) => Ok(bytes),
        Ok(None) => Err(Refusal::Missing),
        Err(error) => Err(refusal_of(error)),
    }
}

pub async fn get_watched(
    remote: &IcloudRemote,
    access: &Access,
    doc: Uuid,
    id: Uuid,
) -> Result<Vec<u8>, Refusal> {
    let watched = Watched::new(Direction::Down, access.space, doc, id, PART_ESTIMATE);
    let bytes = get_sealed(remote, access, id, MAX_ENCODED_ATTACHMENT).await?;

    watched.advance(bytes.len());
    watched.finish();

    Ok(bytes)
}
