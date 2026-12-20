use super::{
    relay_blobs::Refusal,
    transfers::{self, Direction, Watched},
};

use crate::{drive::offline::PART_ESTIMATE, sync::icloud::IcloudRemote};
use kladde_protocol::MAX_ENCODED_ATTACHMENT;
use kladde_sync::{
    Error,
    account::Access,
    cloud::{BlobPut, Watcher},
};

use reqwest::StatusCode;
use std::sync::atomic::{AtomicU64, Ordering};
use uuid::Uuid;

const UPLOAD_FAILED: &str = "Upload failed";

fn upload_status(outcome: Result<BlobPut, Error>) -> Result<StatusCode, String> {
    Ok(match outcome {
        Ok(BlobPut::Stored) => StatusCode::CREATED,
        Ok(BlobPut::Exists) => StatusCode::CONFLICT,
        Err(Error::Full) => StatusCode::INSUFFICIENT_STORAGE,
        Err(Error::Busy) => StatusCode::TOO_MANY_REQUESTS,
        Err(Error::Auth | Error::Denied | Error::CloudAccount | Error::CloudReset) => {
            StatusCode::UNAUTHORIZED
        }
        Err(_) => return Err(UPLOAD_FAILED.into()),
    })
}

fn moved_bytes(direction: Direction, part: Uuid, size: u64) -> Watcher {
    let reached = AtomicU64::new(0);

    Watcher::new(move |share| {
        let now = (share * size as f64) as u64;
        let before = reached.fetch_max(now, Ordering::Relaxed);

        if now > before {
            transfers::advance(direction, part, (now - before) as usize);
        }
    })
}

pub async fn put_sealed(
    remote: &IcloudRemote,
    access: &Access,
    id: Uuid,
    body: &[u8],
) -> Result<StatusCode, String> {
    let watcher = moved_bytes(Direction::Up, id, body.len() as u64);
    let status = upload_status(remote.put_blob_watched(access, id, body, watcher).await)?;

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

fn sealed(outcome: Result<Option<Vec<u8>>, Error>) -> Result<Vec<u8>, Refusal> {
    match outcome {
        Ok(Some(bytes)) => Ok(bytes),
        Ok(None) => Err(Refusal::Missing),
        Err(error) => Err(refusal_of(error)),
    }
}

pub async fn get_sealed(
    remote: &IcloudRemote,
    access: &Access,
    id: Uuid,
    limit: usize,
) -> Result<Vec<u8>, Refusal> {
    sealed(remote.get_blob(access, id, limit).await)
}

pub async fn get_watched(
    remote: &IcloudRemote,
    access: &Access,
    doc: Uuid,
    id: Uuid,
) -> Result<Vec<u8>, Refusal> {
    let watched = Watched::new(Direction::Down, access.space, doc, id, PART_ESTIMATE);
    let watcher = moved_bytes(Direction::Down, id, PART_ESTIMATE);
    let fetched = remote.get_blob_watched(access, id, MAX_ENCODED_ATTACHMENT, watcher);
    let bytes = sealed(fetched.await)?;

    watched.advance(bytes.len());
    watched.finish();

    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use kladde_protocol::compat::Side;

    const RETRIED: [StatusCode; 3] = [
        StatusCode::UNAUTHORIZED,
        StatusCode::TOO_MANY_REQUESTS,
        StatusCode::INSUFFICIENT_STORAGE,
    ];

    fn every_error() -> Vec<Error> {
        vec![
            Error::Url,
            Error::Auth,
            Error::Network,
            Error::Conflict,
            Error::Denied,
            Error::Busy,
            Error::Stale,
            Error::Storage,
            Error::Full,
            Error::Outdated(Side::Server),
            Error::Newer,
            Error::Unreadable,
            Error::Uncovered,
            Error::CloudReset,
            Error::CloudAccount,
            Error::Crypto(kladde_crypto::Invalid),
            Error::Protocol(kladde_protocol::Invalid),
        ]
    }

    #[test]
    fn a_stored_part_counts_as_uploaded_and_an_existing_one_is_compared() {
        assert_eq!(upload_status(Ok(BlobPut::Stored)), Ok(StatusCode::CREATED));
        assert_eq!(upload_status(Ok(BlobPut::Exists)), Ok(StatusCode::CONFLICT));
    }

    #[test]
    fn full_icloud_storage_and_a_signed_out_device_stop_uploads() {
        assert_eq!(
            upload_status(Err(Error::Full)),
            Ok(StatusCode::INSUFFICIENT_STORAGE)
        );

        for stopping in [
            Error::Auth,
            Error::Denied,
            Error::CloudAccount,
            Error::CloudReset,
        ] {
            assert_eq!(upload_status(Err(stopping)), Ok(StatusCode::UNAUTHORIZED));
        }

        assert_eq!(
            upload_status(Err(Error::Busy)),
            Ok(StatusCode::TOO_MANY_REQUESTS)
        );
    }

    #[test]
    fn no_icloud_problem_marks_a_file_as_failed_for_good() {
        for error in every_error() {
            match upload_status(Err(error)) {
                Ok(status) => assert!(RETRIED.contains(&status), "{status}"),
                Err(problem) => assert_eq!(problem, UPLOAD_FAILED),
            }
        }
    }

    #[test]
    fn a_downloaded_part_is_handed_over_unchanged() {
        assert_eq!(sealed(Ok(Some(vec![1, 2, 3]))), Ok(vec![1, 2, 3]));
    }

    #[test]
    fn a_part_missing_in_icloud_is_reported_as_not_uploaded() {
        assert_eq!(sealed(Ok(None)), Err(Refusal::Missing));
    }

    #[test]
    fn download_problems_keep_their_meaning() {
        assert_eq!(sealed(Err(Error::Busy)), Err(Refusal::Busy));
        assert_eq!(sealed(Err(Error::Network)), Err(Refusal::Unreachable));
        assert_eq!(
            sealed(Err(Error::Protocol(kladde_protocol::Invalid))),
            Err(Refusal::Invalid)
        );

        for refused in [Error::CloudAccount, Error::CloudReset, Error::Denied] {
            assert_eq!(sealed(Err(refused)), Err(Refusal::Denied));
        }
    }
}
