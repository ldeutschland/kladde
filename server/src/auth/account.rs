use super::{
    challenges::take_ticket,
    checks::{device_signed, request_signed},
    recovery::{drop_spaces, erase_unreferenced, hold_spaces},
};

use crate::{
    App, Fault, Result, bad, blobs::storage::BlobStorage, denied, request_owner,
    sync_socket::change_feed::close_watchers, token_hash,
};

use axum::{
    Extension, Json,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
};

use kladde_protocol::{account::*, compat::Peer, decode};
use sqlx_core::{query::query, row::Row};
use sqlx_postgres::PgConnection;
use uuid::Uuid;

pub async fn devices(State(relay): State<App>, headers: HeaderMap) -> Result<Json<Vec<Uuid>>> {
    let (account, _) = request_owner(&relay, &headers).await?;

    Ok(Json(
        query("SELECT id FROM devices WHERE account=$1 AND NOT revoked")
            .bind(account)
            .fetch_all(&relay.pool)
            .await?
            .iter()
            .map(|r| r.get(0))
            .collect(),
    ))
}

pub async fn erase(
    State(relay): State<App>,
    headers: HeaderMap,
    Json(confirmed): Json<Erase>,
) -> Result<StatusCode> {
    let (account, _) = request_owner(&relay, &headers).await?;

    if take_ticket(&relay, &confirmed.ticket)? != account {
        return Err(denied());
    }

    let mut tx = relay.pool.begin().await?;

    hold_spaces(&mut tx, account).await?;
    query("DELETE FROM accounts WHERE id=$1")
        .bind(account)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    let _ = relay.blobs.erase_account(account).await;

    Ok(StatusCode::NO_CONTENT)
}

pub async fn add_space(
    State(relay): State<App>,
    headers: HeaderMap,
    Json(input): Json<NewSpace>,
) -> Result<Json<bool>> {
    if input.space.get_version_num() != 4 || !(48..=1024).contains(&input.wrapped.len()) {
        return Err(bad());
    }

    let hash = token_hash(&headers)?;
    let (account, device) = request_owner(&relay, &headers).await?;
    let message = space_key_message(account, input.space, &input.wrapped)?;

    device_signed(&relay, account, device, &message, &input.proof).await?;
    let mut tx = relay.pool.begin().await?;

    lock_session(&mut tx, account, &hash).await?;
    relay.pauses.check(account)?;
    let count: i64 = query("SELECT COUNT(*) FROM workspaces WHERE owner=$1")
        .bind(account)
        .fetch_one(&mut *tx)
        .await?
        .get(0);
    if count >= 128 {
        return Err(bad());
    }

    query("INSERT INTO workspaces VALUES($1,$2)")
        .bind(input.space)
        .bind(account)
        .execute(&mut *tx)
        .await?;
    query("INSERT INTO memberships VALUES($1,$2)")
        .bind(input.space)
        .bind(account)
        .execute(&mut *tx)
        .await?;
    query("INSERT INTO workspace_keys VALUES($1,$2)")
        .bind(input.space)
        .bind(input.wrapped)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;

    Ok(Json(true))
}

async fn lock_session(tx: &mut PgConnection, account: Uuid, hash: &[u8]) -> Result<()> {
    query("SELECT id FROM accounts WHERE id=$1 FOR UPDATE")
        .bind(account)
        .fetch_one(&mut *tx)
        .await?;
    query("SELECT 1 FROM sessions WHERE token=$1 AND account=$2 AND expires>now()")
        .bind(hash)
        .bind(account)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(denied)?;

    Ok(())
}

async fn primary_space(tx: &mut PgConnection, account: Uuid) -> Result<Uuid> {
    let row = query("SELECT bundle FROM key_blobs WHERE account=$1")
        .bind(account)
        .fetch_one(&mut *tx)
        .await?;
    let bundle: AccountBundle = decode(&row.get::<Vec<u8>, _>(0))?;

    Ok(bundle.space)
}

async fn owns_space(tx: &mut PgConnection, account: Uuid, space: Uuid) -> Result<bool> {
    let owned = query("SELECT 1 FROM workspaces WHERE id=$1 AND owner=$2 FOR UPDATE")
        .bind(space)
        .bind(account)
        .fetch_optional(&mut *tx)
        .await?;

    Ok(owned.is_some())
}

pub async fn remove_space(
    State(relay): State<App>,
    headers: HeaderMap,
    Path(space): Path<Uuid>,
) -> Result<StatusCode> {
    let hash = token_hash(&headers)?;
    let (account, device) = request_owner(&relay, &headers).await?;
    let message = remove_space_message(account, space)?;

    request_signed(&relay, &headers, account, device, &message).await?;
    let mut tx = relay.pool.begin().await?;

    hold_spaces(&mut tx, account).await?;
    lock_session(&mut tx, account, &hash).await?;
    relay.pauses.check(account)?;

    if space == primary_space(&mut tx, account).await? {
        return Err(Fault(StatusCode::CONFLICT));
    }

    if !owns_space(&mut tx, account, space).await? {
        return Ok(StatusCode::NO_CONTENT);
    }

    let files = drop_spaces(&mut tx, account, &[space]).await?;

    tx.commit().await?;
    erase_unreferenced(&relay, account, files).await;
    close_watchers(&relay, space);

    Ok(StatusCode::NO_CONTENT)
}

pub async fn list_spaces(
    State(relay): State<App>,
    Extension(peer): Extension<Peer>,
    headers: HeaderMap,
) -> Result<Json<Vec<(Uuid, Option<Vec<u8>>)>>> {
    let (account, _) = request_owner(&relay, &headers).await?;
    let rows = query("SELECT w.id,k.key_blob FROM workspaces w LEFT JOIN workspace_keys k ON k.space=w.id WHERE w.owner=$1 AND w.format<=$2 ORDER BY w.id")
        .bind(account)
        .bind(i16::from(peer.format))
        .fetch_all(&relay.pool)
        .await?;

    Ok(Json(rows.iter().map(|r| (r.get(0), r.get(1))).collect()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_relay::{Member, Relay, TEST_BLOB_LIMIT, TEST_QUOTA, start};
    use kladde_protocol::compat::FORMAT_HEADER;

    async fn listed(relay: &Relay, headers: &[(&str, String)]) -> Vec<Uuid> {
        let reply = relay.call("GET", "/v1/workspaces", headers, &[]).await;

        assert_eq!(reply.status, 200);
        reply
            .json::<Vec<(Uuid, Option<Vec<u8>>)>>()
            .into_iter()
            .map(|(id, _)| id)
            .collect()
    }

    fn with_format(member: &Member, format: &str) -> Vec<(&'static str, String)> {
        vec![member.authorization(), (FORMAT_HEADER, format.to_owned())]
    }

    #[tokio::test]
    #[ignore = "uses a disposable PostgreSQL; set TEST_DATABASE_URL"]
    async fn the_space_list_leaves_out_spaces_a_device_cannot_read() {
        let relay = start(TEST_QUOTA, TEST_BLOB_LIMIT).await;
        let owner = relay.member().await;
        let (notebook, drive) = (relay.own_space(&owner).await, relay.own_space(&owner).await);

        query("UPDATE workspaces SET format=2 WHERE id=$1")
            .bind(drive)
            .execute(&relay.app.pool)
            .await
            .unwrap();
        let mut both = vec![notebook, drive];

        both.sort();
        assert_eq!(listed(&relay, &owner.headers()).await, both);
        assert_eq!(listed(&relay, &with_format(&owner, "2")).await, both);
        assert_eq!(
            listed(&relay, &with_format(&owner, "1")).await,
            vec![notebook]
        );
        assert_eq!(
            listed(&relay, &[owner.authorization()]).await,
            vec![notebook]
        );
        relay.finish().await;
    }

    #[tokio::test]
    #[ignore = "uses a disposable PostgreSQL; set TEST_DATABASE_URL"]
    async fn removing_a_notebook_waits_for_a_device_that_is_syncing() {
        let relay = start(TEST_QUOTA, TEST_BLOB_LIMIT).await;
        let owner = relay.member().await;

        relay.open_account(&owner, [0; 32]).await;
        let space = relay.own_space(&owner).await;
        let path = format!("/v1/workspaces/{space}");
        let mut headers = owner.headers();

        headers.push(owner.signed(&remove_space_message(owner.account, space).unwrap()));
        let request = relay.call("DELETE", &path, &headers, &[]);

        assert_eq!(relay.synced_during(&owner, request).await.status, 204);
        assert!(!listed(&relay, &owner.headers()).await.contains(&space));
        relay.finish().await;
    }
}
