use super::{
    lock_account, remove_blob_row,
    storage::{BlobStorage, Volume},
};

use crate::{App, Shared};
use sqlx_core::{query::query, row::Row};
use std::time::Duration;
use uuid::Uuid;

pub const DEFAULT_CHECK_DAYS: i64 = 30;
pub const MAX_CHECK_DAYS: i64 = 3650;
const BATCH: i64 = 64;
const BYTES_PER_SECOND: u64 = 16 * 1024 * 1024;
const BETWEEN_BLOBS: Duration = Duration::from_millis(20);
const NOTHING_DUE: Duration = Duration::from_secs(600);
const AFTER_FAILURE: Duration = Duration::from_secs(60);
const DUE_BLOBS: &str = "SELECT b.id,b.space,b.size,b.digest,w.owner FROM blobs b JOIN workspaces w ON w.id=b.space WHERE b.checked IS NULL OR b.checked<now()-make_interval(days=>$1) ORDER BY b.checked NULLS FIRST LIMIT $2";

struct Due {
    id: Uuid,
    space: Uuid,
    size: i64,
    digest: Option<Vec<u8>>,
    owner: Uuid,
}

type Stored = Option<(u64, [u8; 32])>;

#[derive(Debug, PartialEq)]
pub(super) enum Finding {
    Intact,
    FirstSeen,
    Damaged,
    Absent,
}

pub(super) fn finding(listed: (i64, Option<&[u8]>), stored: Stored) -> Finding {
    let (size, digest) = listed;
    let Some((stored_size, stored_digest)) = stored else {
        return Finding::Absent;
    };

    if i64::try_from(stored_size) != Ok(size) {
        return Finding::Damaged;
    }

    match digest {
        None => Finding::FirstSeen,
        Some(known) if known == stored_digest => Finding::Intact,
        Some(_) => Finding::Damaged,
    }
}

fn reading_time(bytes: u64) -> Duration {
    BETWEEN_BLOBS + Duration::from_millis(bytes.saturating_mul(1000) / BYTES_PER_SECOND)
}

async fn due_blobs(relay: &Shared, days: i64) -> Result<Vec<Due>, sqlx_core::Error> {
    Ok(query(DUE_BLOBS)
        .bind(days as i32)
        .bind(BATCH)
        .fetch_all(&relay.pool)
        .await?
        .iter()
        .map(|row| Due {
            id: row.get(0),
            space: row.get(1),
            size: row.get(2),
            digest: row.get(3),
            owner: row.get(4),
        })
        .collect())
}

async fn mark_checked(
    relay: &Shared,
    due: &Due,
    digest: Option<&[u8]>,
) -> Result<(), sqlx_core::Error> {
    query("UPDATE blobs SET checked=now(),digest=COALESCE($3,digest) WHERE id=$1 AND space=$2")
        .bind(due.id)
        .bind(due.space)
        .bind(digest)
        .execute(&relay.pool)
        .await?;

    Ok(())
}

async fn drop_damaged(relay: &Shared, volume: &Volume, due: &Due) -> Result<(), sqlx_core::Error> {
    let mut tx = relay.pool.begin().await?;
    let removed = match lock_account(&mut tx, due.owner).await {
        Ok(()) => remove_blob_row(&mut tx, due.owner, due.space, due.id).await,
        Err(fault) => Err(fault),
    };

    if !matches!(removed, Ok(true)) {
        return Ok(());
    }

    let _ = volume.erase_file(due.owner, due.id).await;

    tx.commit().await?;
    relay.counts.note_damaged();
    eprintln!("damaged blob removed, a device that holds the file uploads it again");

    Ok(())
}

async fn examined(volume: &Volume, due: &Due) -> (Finding, Stored) {
    let stored = volume.digest(due.owner, due.id).await.ok().flatten();

    (finding((due.size, due.digest.as_deref()), stored), stored)
}

async fn confirmed(volume: &Volume, due: &Due) -> (Finding, Stored) {
    match examined(volume, due).await {
        (Finding::Damaged, _) => examined(volume, due).await,
        seen => seen,
    }
}

async fn check(relay: &Shared, volume: &Volume, due: &Due) -> Result<(), sqlx_core::Error> {
    let (found, stored) = confirmed(volume, due).await;
    let digest = stored.as_ref().map(|(_, digest)| digest.as_slice());

    match found {
        Finding::Damaged => drop_damaged(relay, volume, due).await,
        Finding::Intact | Finding::FirstSeen => mark_checked(relay, due, digest).await,
        Finding::Absent => {
            relay.counts.note_unchecked();

            mark_checked(relay, due, None).await
        }
    }
}

async fn check_due(relay: &Shared, days: i64) -> Result<bool, sqlx_core::Error> {
    let due = due_blobs(relay, days).await?;

    for blob in &due {
        check(relay, &relay.blobs, blob).await?;
        tokio::time::sleep(reading_time(blob.size.max(0) as u64)).await;
    }

    Ok(!due.is_empty())
}

async fn scrub(relay: &Shared, days: i64) {
    loop {
        let pause = match check_due(relay, days).await {
            Ok(true) => continue,
            Ok(false) => NOTHING_DUE,
            Err(_) => AFTER_FAILURE,
        };

        tokio::time::sleep(pause).await;
    }
}

pub async fn scrub_until_closing(relay: App, days: i64) {
    let mut closing = relay.closing.subscribe();

    tokio::select! {
        () = scrub(&relay, days) => {}
        _ = closing.changed() => {}
    }
}
