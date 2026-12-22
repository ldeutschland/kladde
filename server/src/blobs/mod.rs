pub mod audit;
pub mod mirror;
pub mod scrub;
pub mod storage;
pub(crate) mod transfers;

use crate::{
    App, BLOB_CHARGE_FLOOR, Fault, Result, Shared,
    auth::checks::{request_signed, require_active_device},
    bad,
    blobs::storage::{BlobStorage, Staged},
    compat::unproven,
    request_owner, require_member,
    space_documents::MAX_LISTED,
    space_owner,
};

use axum::{
    Extension, Json,
    extract::{Path, Query, Request, State},
    http::{HeaderMap, StatusCode, header::CONTENT_LENGTH},
    response::{IntoResponse, Response},
};

use kladde_protocol::{
    self as p,
    account::{BLOB_PAGE, BlobPage, erase_blob_message},
    compat::Peer,
};

use sqlx_core::{query::query, row::Row};
use sqlx_postgres::PgConnection;
use transfers::{
    DOWNLOADS, TRANSFER_IDLE, UPLOADS, file_chunks, paced, take_slot, transfer_deadline,
};

use uuid::Uuid;

const MIN_BLOB: usize = 16;
const SIZES_LISTED: u8 = 1;

pub(crate) async fn owner_for_member(relay: &Shared, account: Uuid, space: Uuid) -> Result<Uuid> {
    require_member(relay, account, space).await?;

    space_owner(relay, space).await
}

pub async fn put_blob(
    State(relay): State<App>,
    Path((space, id)): Path<(Uuid, Uuid)>,
    request: Request,
) -> Result<StatusCode> {
    if id.get_version_num() != 4 {
        return Err(bad());
    }

    let (account, device) = request_owner(&relay, request.headers()).await?;
    let owner = owner_for_member(&relay, account, space).await?;
    let declared = declared_size(request.headers())?;

    ensure_room(&relay, owner, space, id, declared).await?;
    let _slot = take_slot(&relay, account, &UPLOADS)?;
    let staged = stage_upload(&relay, owner, request, declared).await?;

    record_blob(&relay, owner, (account, device), space, id, &staged).await?;
    relay.counts.note_upload(staged.size);

    Ok(StatusCode::CREATED)
}

fn failed_stage(kind: std::io::ErrorKind) -> Fault {
    use std::io::ErrorKind;

    match kind {
        ErrorKind::FileTooLarge => Fault(StatusCode::PAYLOAD_TOO_LARGE),
        ErrorKind::TimedOut => Fault(StatusCode::REQUEST_TIMEOUT),
        ErrorKind::ConnectionAborted => bad(),
        _ => Fault(StatusCode::INTERNAL_SERVER_ERROR),
    }
}

async fn stage_upload(
    relay: &Shared,
    owner: Uuid,
    request: Request,
    declared: usize,
) -> Result<Staged> {
    let body = paced(
        request.into_body(),
        transfer_deadline(declared as u64),
        TRANSFER_IDLE,
    );
    let staged = relay
        .blobs
        .stage(owner, body, declared)
        .await
        .map_err(|error| failed_stage(error.kind()))?;

    if staged.size != declared {
        return Err(bad());
    }

    Ok(staged)
}

async fn lock_account(tx: &mut PgConnection, account: Uuid) -> Result<()> {
    query("SELECT id FROM accounts WHERE id=$1 FOR UPDATE")
        .bind(account)
        .fetch_one(&mut *tx)
        .await?;

    Ok(())
}

fn unstored(_: std::io::Error) -> Fault {
    Fault(StatusCode::INTERNAL_SERVER_ERROR)
}

async fn record_blob(
    relay: &Shared,
    owner: Uuid,
    (account, device): (Uuid, Uuid),
    space: Uuid,
    id: Uuid,
    staged: &Staged,
) -> Result<()> {
    let mut tx = relay.pool.begin().await?;

    lock_account(&mut tx, owner).await?;
    require_active_device(&mut tx, account, device).await?;
    refuse_other_space(&mut tx, owner, space, id).await?;

    if !relay.blobs.exists(owner, id).await.map_err(unstored)? {
        remove_blob_row(&mut tx, owner, space, id).await?;
    }

    charge_blob(&mut tx, relay, owner, staged.size).await?;
    query("INSERT INTO blobs(id,space,size,digest,checked) VALUES($1,$2,$3,$4,now())")
        .bind(id)
        .bind(space)
        .bind(staged.size as i64)
        .bind(staged.digest.as_slice())
        .execute(&mut *tx)
        .await?;
    relay
        .blobs
        .keep(staged, owner, id)
        .await
        .map_err(unstored)?;
    tx.commit().await?;

    Ok(())
}

async fn refuse_other_space(
    tx: &mut PgConnection,
    owner: Uuid,
    space: Uuid,
    id: Uuid,
) -> Result<()> {
    let elsewhere = query("SELECT 1 FROM blobs b JOIN workspaces w ON w.id=b.space WHERE b.id=$1 AND w.owner=$2 AND b.space<>$3")
        .bind(id)
        .bind(owner)
        .bind(space)
        .fetch_optional(&mut *tx)
        .await?;
    if elsewhere.is_some() {
        return Err(Fault(StatusCode::CONFLICT));
    }

    Ok(())
}

fn charged(size: usize) -> i64 {
    (size as i64).max(BLOB_CHARGE_FLOOR)
}

async fn charge_blob(
    tx: &mut PgConnection,
    relay: &Shared,
    owner: Uuid,
    size: usize,
) -> Result<()> {
    let consumed = query(
        "UPDATE accounts SET used=used+$1,blobs=blobs+1 WHERE id=$2 AND used+$1<=$3 AND blobs<$4",
    )
    .bind(charged(size))
    .bind(owner)
    .bind(relay.quota)
    .bind(relay.max_blobs)
    .execute(&mut *tx)
    .await?;

    if consumed.rows_affected() != 1 {
        return Err(Fault(StatusCode::INSUFFICIENT_STORAGE));
    }

    Ok(())
}

pub(crate) fn declared_size(headers: &HeaderMap) -> Result<usize> {
    let size: usize = headers
        .get(axum::http::header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse().ok())
        .ok_or(Fault(StatusCode::LENGTH_REQUIRED))?;
    if size > p::MAX_ENCODED_ATTACHMENT {
        return Err(Fault(StatusCode::PAYLOAD_TOO_LARGE));
    }

    if size < MIN_BLOB {
        return Err(bad());
    }

    Ok(size)
}

async fn ensure_room(
    relay: &Shared,
    owner: Uuid,
    space: Uuid,
    id: Uuid,
    size: usize,
) -> Result<()> {
    let fits: bool = query("SELECT a.used-COALESCE((SELECT GREATEST(b.size,$6) FROM blobs b WHERE b.id=$2 AND b.space=$3),0)+$4<=$5 FROM accounts a WHERE a.id=$1")
        .bind(owner)
        .bind(id)
        .bind(space)
        .bind(charged(size))
        .bind(relay.quota)
        .bind(BLOB_CHARGE_FLOOR)
        .fetch_one(&relay.pool)
        .await?
        .get(0);
    if !fits {
        return Err(Fault(StatusCode::INSUFFICIENT_STORAGE));
    }

    Ok(())
}

pub async fn erase_blob(
    State(relay): State<App>,
    Extension(peer): Extension<Peer>,
    headers: HeaderMap,
    Path((space, id)): Path<(Uuid, Uuid)>,
) -> Result<Response> {
    if let Some(outdated) = unproven(&peer) {
        return Ok(outdated);
    }

    let (account, device) = request_owner(&relay, &headers).await?;
    let owner = owner_for_member(&relay, account, space).await?;

    request_signed(
        &relay,
        &headers,
        account,
        device,
        &erase_blob_message(account, space, id)?,
    )
    .await?;
    let mut tx = relay.pool.begin().await?;

    lock_account(&mut tx, owner).await?;
    require_active_device(&mut tx, account, device).await?;

    if remove_blob_row(&mut tx, owner, space, id).await? {
        relay.blobs.erase_file(owner, id).await.map_err(unstored)?;
    }

    tx.commit().await?;

    Ok(StatusCode::NO_CONTENT.into_response())
}

pub(crate) async fn erase_listed(
    relay: &Shared,
    owner: Uuid,
    (account, device): (Uuid, Uuid),
    space: Uuid,
    ids: Vec<Uuid>,
) -> Result<()> {
    if ids.is_empty() {
        return Ok(());
    }

    let mut tx = relay.pool.begin().await?;

    lock_account(&mut tx, owner).await?;
    require_active_device(&mut tx, account, device).await?;
    let removed =
        query("DELETE FROM blobs WHERE space=$1 AND id=ANY($2) RETURNING id,GREATEST(size,$3)")
            .bind(space)
            .bind(&ids)
            .bind(BLOB_CHARGE_FLOOR)
            .fetch_all(&mut *tx)
            .await?;
    let freed: i64 = removed.iter().map(|row| row.get::<i64, _>(1)).sum();

    query("UPDATE accounts SET used=GREATEST(0,used-$1),blobs=GREATEST(0,blobs-$2) WHERE id=$3")
        .bind(freed)
        .bind(removed.len() as i64)
        .bind(owner)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;

    for row in &removed {
        relay
            .blobs
            .erase_file(owner, row.get(0))
            .await
            .map_err(unstored)?;
    }

    Ok(())
}

async fn remove_blob_row(
    tx: &mut PgConnection,
    owner: Uuid,
    space: Uuid,
    id: Uuid,
) -> Result<bool> {
    let removed = query("DELETE FROM blobs WHERE id=$1 AND space=$2 RETURNING GREATEST(size,$3)")
        .bind(id)
        .bind(space)
        .bind(BLOB_CHARGE_FLOOR)
        .fetch_optional(&mut *tx)
        .await?;
    let Some(row) = removed else {
        return Ok(false);
    };

    query("UPDATE accounts SET used=GREATEST(0,used-$1),blobs=GREATEST(0,blobs-1) WHERE id=$2")
        .bind(row.get::<i64, _>(0))
        .bind(owner)
        .execute(&mut *tx)
        .await?;

    Ok(true)
}

#[derive(serde::Deserialize)]
pub struct Listing {
    sizes: Option<u8>,
    after: Option<Uuid>,
    limit: Option<u32>,
}

struct Span {
    after: Uuid,
    limit: i64,
    paged: bool,
}

struct Listed {
    blobs: Vec<(Uuid, i64)>,
    next: Option<Uuid>,
}

fn listed_span(listing: &Listing) -> Result<Span> {
    if listing.limit == Some(0) {
        return Err(bad());
    }

    let paged = listing.limit.is_some() || listing.after.is_some();
    let page = listing.limit.unwrap_or(BLOB_PAGE).min(BLOB_PAGE);

    Ok(Span {
        after: listing.after.unwrap_or(Uuid::nil()),
        limit: if paged { i64::from(page) } else { MAX_LISTED },
        paged,
    })
}

fn listing_reply<T: serde::Serialize>(blobs: Vec<T>, next: Option<Uuid>, paged: bool) -> Response {
    if paged {
        return Json(BlobPage { blobs, next }).into_response();
    }

    Json(blobs).into_response()
}

fn lists_sizes(listing: &Listing) -> Result<bool> {
    match listing.sizes {
        None => Ok(false),
        Some(SIZES_LISTED) => Ok(true),
        Some(_) => Err(bad()),
    }
}

pub async fn list_blobs(
    State(relay): State<App>,
    headers: HeaderMap,
    Path(space): Path<Uuid>,
    Query(listing): Query<Listing>,
) -> Result<Response> {
    let (account, _) = request_owner(&relay, &headers).await?;
    let owner = owner_for_member(&relay, account, space).await?;
    let with_sizes = lists_sizes(&listing)?;
    let span = listed_span(&listing)?;
    let listed = stored_blobs(&relay, owner, space, &span).await?;

    if with_sizes {
        return Ok(listing_reply(listed.blobs, listed.next, span.paged));
    }

    let ids: Vec<Uuid> = listed.blobs.into_iter().map(|(id, _)| id).collect();

    Ok(listing_reply(ids, listed.next, span.paged))
}

async fn stored_blobs(relay: &Shared, owner: Uuid, space: Uuid, span: &Span) -> Result<Listed> {
    let rows: Vec<(Uuid, i64)> =
        query("SELECT id,size FROM blobs WHERE space=$1 AND id>$2 ORDER BY id LIMIT $3")
            .bind(space)
            .bind(span.after)
            .bind(span.limit)
            .fetch_all(&relay.pool)
            .await?
            .iter()
            .map(|r| (r.get(0), r.get(1)))
            .collect();
    let full = rows.len() as i64 == span.limit;
    let next = rows.last().filter(|_| full).map(|(id, _)| *id);
    let ids = rows.iter().map(|(id, _)| *id).collect();
    let present = relay.blobs.present(owner, ids).await.map_err(unstored)?;

    Ok(Listed {
        blobs: rows
            .into_iter()
            .filter(|(id, _)| present.contains(id))
            .collect(),
        next,
    })
}

pub async fn head_blob(
    State(relay): State<App>,
    headers: HeaderMap,
    Path((space, id)): Path<(Uuid, Uuid)>,
) -> Result<Response> {
    let (account, _) = request_owner(&relay, &headers).await?;
    let owner = owner_for_member(&relay, account, space).await?;
    let Some(size) = stored_size(&relay, owner, space, id).await? else {
        return Ok(StatusCode::NOT_FOUND.into_response());
    };

    Ok([(CONTENT_LENGTH, size.to_string())].into_response())
}

async fn stored_size(relay: &Shared, owner: Uuid, space: Uuid, id: Uuid) -> Result<Option<u64>> {
    let listed = query("SELECT 1 FROM blobs WHERE id=$1 AND space=$2")
        .bind(id)
        .bind(space)
        .fetch_optional(&relay.pool)
        .await?;
    if listed.is_none() {
        return Ok(None);
    }

    relay.blobs.size(owner, id).await.map_err(unstored)
}

pub async fn get_blob(
    State(relay): State<App>,
    headers: HeaderMap,
    Path((space, id)): Path<(Uuid, Uuid)>,
) -> Result<Response> {
    let (account, _) = request_owner(&relay, &headers).await?;
    let owner = owner_for_member(&relay, account, space).await?;

    query("SELECT 1 FROM blobs WHERE id=$1 AND space=$2")
        .bind(id)
        .bind(space)
        .fetch_one(&relay.pool)
        .await?;
    let slot = take_slot(&relay, account, &DOWNLOADS)?;
    let (file, size) = relay.blobs.open(owner, id).await.map_err(|_| bad())?;
    let chunks = file_chunks(file, slot, transfer_deadline(size), TRANSFER_IDLE);

    relay.counts.note_download(size);
    let body = axum::body::Body::from_stream(chunks);

    Ok(([(CONTENT_LENGTH, size.to_string())], body).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_relay::{Member, Relay, Reply, TEST_BLOB_LIMIT, TEST_QUOTA, start};

    const BLOB: &[u8] = &[7; 4096];
    const SMALL_BLOB: &[u8] = &[9; 100];
    const CHARGED: i64 = BLOB_CHARGE_FLOOR;

    fn blob_path(space: Uuid, id: Uuid) -> String {
        format!("/v1/spaces/{space}/blobs/{id}")
    }

    #[test]
    fn only_a_refused_upload_answers_like_a_bad_request() {
        use std::io::ErrorKind;

        for (kind, status) in [
            (ErrorKind::FileTooLarge, StatusCode::PAYLOAD_TOO_LARGE),
            (ErrorKind::TimedOut, StatusCode::REQUEST_TIMEOUT),
            (ErrorKind::ConnectionAborted, StatusCode::BAD_REQUEST),
            (ErrorKind::StorageFull, StatusCode::INTERNAL_SERVER_ERROR),
        ] {
            assert_eq!(failed_stage(kind).0, status);
        }
    }

    async fn erase(relay: &Relay, member: &Member, space: Uuid, id: Uuid) -> u16 {
        let mut headers = member.headers();

        headers.push(member.signed(&erase_blob_message(member.account, space, id).unwrap()));
        relay
            .call("DELETE", &blob_path(space, id), &headers, &[])
            .await
            .status
    }

    async fn head(relay: &Relay, member: &Member, space: Uuid, id: Uuid) -> Reply {
        relay
            .call("HEAD", &blob_path(space, id), &member.headers(), &[])
            .await
    }

    #[tokio::test]
    #[ignore = "uses a disposable PostgreSQL; set TEST_DATABASE_URL"]
    async fn the_blob_counter_follows_uploads_repeats_and_erasures() {
        let relay = start(TEST_QUOTA, TEST_BLOB_LIMIT).await;
        let owner = relay.member().await;
        let space = relay.own_space(&owner).await;
        let (first, second) = (Uuid::new_v4(), Uuid::new_v4());

        assert_eq!(relay.upload(&owner, space, first, BLOB).await, 201);
        assert_eq!(relay.upload(&owner, space, second, SMALL_BLOB).await, 201);
        assert_eq!(relay.counters(owner.account).await, (2 * CHARGED, 2));
        assert_eq!(relay.upload(&owner, space, first, BLOB).await, 409);
        assert_eq!(relay.counters(owner.account).await, (2 * CHARGED, 2));
        assert_eq!(erase(&relay, &owner, space, first).await, 204);
        assert_eq!(erase(&relay, &owner, space, first).await, 204);
        assert_eq!(relay.counters(owner.account).await, (CHARGED, 1));
        assert!(!relay.stored_file(owner.account, first).exists());
        relay.finish().await;
    }

    #[tokio::test]
    #[ignore = "uses a disposable PostgreSQL; set TEST_DATABASE_URL"]
    async fn uploads_beyond_the_blob_limit_are_refused_until_one_is_erased() {
        let relay = start(TEST_QUOTA, 2).await;
        let owner = relay.member().await;
        let space = relay.own_space(&owner).await;
        let ids = [Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4()];

        assert_eq!(relay.upload(&owner, space, ids[0], BLOB).await, 201);
        assert_eq!(relay.upload(&owner, space, ids[1], BLOB).await, 201);
        assert_eq!(relay.upload(&owner, space, ids[2], BLOB).await, 507);
        assert_eq!(relay.counters(owner.account).await, (2 * CHARGED, 2));
        assert!(!relay.stored_file(owner.account, ids[2]).exists());
        assert_eq!(erase(&relay, &owner, space, ids[0]).await, 204);
        assert_eq!(relay.upload(&owner, space, ids[2], BLOB).await, 201);
        assert_eq!(relay.counters(owner.account).await, (2 * CHARGED, 2));
        relay.finish().await;
    }

    #[tokio::test]
    #[ignore = "uses a disposable PostgreSQL; set TEST_DATABASE_URL"]
    async fn a_lost_file_is_replaced_without_counting_twice() {
        let relay = start(TEST_QUOTA, TEST_BLOB_LIMIT).await;
        let owner = relay.member().await;
        let space = relay.own_space(&owner).await;
        let id = Uuid::new_v4();

        assert_eq!(relay.upload(&owner, space, id, BLOB).await, 201);
        std::fs::remove_file(relay.stored_file(owner.account, id)).unwrap();
        assert_eq!(head(&relay, &owner, space, id).await.status, 404);
        assert_eq!(relay.upload(&owner, space, id, SMALL_BLOB).await, 201);
        assert_eq!(relay.counters(owner.account).await, (CHARGED, 1));
        let reply = head(&relay, &owner, space, id).await;

        assert_eq!(reply.header("content-length"), Some("100"));
        relay.finish().await;
    }

    #[tokio::test]
    #[ignore = "uses a disposable PostgreSQL; set TEST_DATABASE_URL"]
    async fn head_answers_with_the_stored_length_without_a_transfer_slot() {
        let relay = start(TEST_QUOTA, TEST_BLOB_LIMIT).await;
        let owner = relay.member().await;
        let space = relay.own_space(&owner).await;
        let id = Uuid::new_v4();

        assert_eq!(relay.upload(&owner, space, id, BLOB).await, 201);
        let reply = head(&relay, &owner, space, id).await;

        assert_eq!(reply.status, 200);
        assert_eq!(reply.header("content-length"), Some("4096"));
        assert!(reply.body.is_empty());
        assert_eq!(
            head(&relay, &owner, space, Uuid::new_v4()).await.status,
            404
        );
        let stranger = relay.member().await;

        assert_eq!(head(&relay, &stranger, space, id).await.status, 401);
        let held: Vec<_> =
            std::iter::from_fn(|| take_slot(&relay.app, owner.account, &DOWNLOADS).ok()).collect();
        let path = blob_path(space, id);

        assert_eq!(
            relay.call("GET", &path, &owner.headers(), &[]).await.status,
            429
        );
        assert_eq!(head(&relay, &owner, space, id).await.status, 200);
        drop(held);
        let fetched = relay.call("GET", &path, &owner.headers(), &[]).await;

        assert_eq!((fetched.status, fetched.body.as_slice()), (200, BLOB));
        relay.finish().await;
    }

    #[tokio::test]
    #[ignore = "uses a disposable PostgreSQL; set TEST_DATABASE_URL"]
    async fn the_listing_pairs_sizes_only_when_asked() {
        let relay = start(TEST_QUOTA, TEST_BLOB_LIMIT).await;
        let owner = relay.member().await;
        let space = relay.own_space(&owner).await;
        let (large, small) = (Uuid::new_v4(), Uuid::new_v4());

        assert_eq!(relay.upload(&owner, space, large, BLOB).await, 201);
        assert_eq!(relay.upload(&owner, space, small, SMALL_BLOB).await, 201);
        let mut sized = vec![(large, 4096i64), (small, 100)];

        sized.sort();
        let ids: Vec<Uuid> = sized.iter().map(|(id, _)| *id).collect();
        let listing = format!("/v1/spaces/{space}/blobs");
        let plain = relay.call("GET", &listing, &owner.headers(), &[]).await;

        assert_eq!(plain.status, 200);
        assert_eq!(plain.body, serde_json::to_vec(&ids).unwrap());
        let with_sizes = format!("{listing}?sizes=1");
        let reply = relay.call("GET", &with_sizes, &owner.headers(), &[]).await;

        assert_eq!(reply.json::<Vec<(Uuid, i64)>>(), sized);

        for refused in ["?sizes=2", "?sizes=yes", "?sizes="] {
            let path = format!("{listing}{refused}");

            assert_eq!(
                relay.call("GET", &path, &owner.headers(), &[]).await.status,
                400,
                "{refused}"
            );
        }

        relay.finish().await;
    }

    #[tokio::test]
    #[ignore = "uses a disposable PostgreSQL; set TEST_DATABASE_URL"]
    async fn blobs_are_stored_and_charged_with_the_space_owner() {
        let relay = start(TEST_QUOTA, TEST_BLOB_LIMIT).await;
        let owner = relay.member().await;
        let space = relay.own_space(&owner).await;
        let (own, guests) = (Uuid::new_v4(), Uuid::new_v4());

        assert_eq!(relay.upload(&owner, space, own, BLOB).await, 201);
        assert!(relay.stored_file(owner.account, own).exists());
        assert_eq!(relay.counters(owner.account).await, (CHARGED, 1));
        let guest = relay.member().await;

        relay.join(space, &guest).await;
        assert_eq!(relay.upload(&guest, space, guests, BLOB).await, 201);
        assert!(relay.stored_file(owner.account, guests).exists());
        assert!(!relay.stored_file(guest.account, guests).exists());
        assert_eq!(relay.counters(owner.account).await, (2 * CHARGED, 2));
        assert_eq!(relay.counters(guest.account).await, (0, 0));
        assert_eq!(head(&relay, &guest, space, own).await.status, 200);
        assert_eq!(erase(&relay, &guest, space, guests).await, 204);
        assert!(!relay.stored_file(owner.account, guests).exists());
        assert_eq!(relay.counters(owner.account).await, (CHARGED, 1));
        relay.finish().await;
    }

    #[tokio::test]
    #[ignore = "uses a disposable PostgreSQL; set TEST_DATABASE_URL"]
    async fn unreadable_storage_is_reported_as_a_fault_of_the_relay() {
        let relay = start(TEST_QUOTA, TEST_BLOB_LIMIT).await;
        let owner = relay.member().await;
        let space = relay.own_space(&owner).await;
        let id = Uuid::new_v4();

        assert_eq!(relay.upload(&owner, space, id, BLOB).await, 201);
        let stored = relay.stored_file(owner.account, id);
        let shelf = stored.parent().unwrap();

        std::fs::remove_dir_all(shelf).unwrap();
        std::fs::write(shelf, b"no folder").unwrap();
        let listing = format!("/v1/spaces/{space}/blobs");
        let listed = relay.call("GET", &listing, &owner.headers(), &[]).await;

        assert_eq!(listed.status, 500);
        assert_eq!(head(&relay, &owner, space, id).await.status, 500);
        assert_eq!(relay.upload(&owner, space, id, BLOB).await, 500);
        assert_eq!(erase(&relay, &owner, space, id).await, 500);
        assert_eq!(relay.counters(owner.account).await, (CHARGED, 1));
        relay.finish().await;
    }
}
