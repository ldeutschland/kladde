use crate::{App, BLOB_CHARGE_FLOOR, ROW_CHARGE, Result, Shared, UNLIMITED_QUOTA, request_owner};
use axum::{Json, extract::State, http::HeaderMap};
use sqlx_core::{query::query, row::Row};
use sqlx_postgres::PgConnection;
use uuid::Uuid;

const MAX_REPORTED_SPACES: i64 = 256;

const STORED_IN_SPACES: &str = "SELECT w.id,(COALESCE((SELECT SUM(COALESCE(octet_length(u.wire),0)+$3) FROM updates u WHERE u.space=w.id),0)+COALESCE((SELECT SUM(GREATEST(b.size,$4)) FROM blobs b WHERE b.space=w.id),0)+COALESCE((SELECT COUNT(*)*$3 FROM deletions x WHERE x.space=w.id),0))::bigint,(SELECT COUNT(*) FROM blobs b WHERE b.space=w.id) FROM workspaces w WHERE w.owner=$1 AND w.id=ANY($2) ORDER BY w.id";

#[derive(serde::Serialize)]
pub struct Usage {
    used: i64,
    quota: Option<i64>,
    blobs: i64,
    max_blobs: i64,
    spaces: Vec<(Uuid, i64, i64)>,
}

pub(crate) async fn stored_in_spaces(
    connection: &mut PgConnection,
    owner: Uuid,
    spaces: &[Uuid],
) -> Result<Vec<(Uuid, i64, i64)>> {
    Ok(query(STORED_IN_SPACES)
        .bind(owner)
        .bind(spaces)
        .bind(ROW_CHARGE)
        .bind(BLOB_CHARGE_FLOOR)
        .fetch_all(&mut *connection)
        .await?
        .iter()
        .map(|r| (r.get(0), r.get(1), r.get(2)))
        .collect())
}

async fn owned_spaces(relay: &Shared, account: Uuid) -> Result<Vec<Uuid>> {
    Ok(
        query("SELECT id FROM workspaces WHERE owner=$1 ORDER BY id LIMIT $2")
            .bind(account)
            .bind(MAX_REPORTED_SPACES)
            .fetch_all(&relay.pool)
            .await?
            .iter()
            .map(|r| r.get(0))
            .collect(),
    )
}

pub(crate) fn reported_quota(quota: i64) -> Option<i64> {
    (quota != UNLIMITED_QUOTA).then_some(quota)
}

pub async fn usage(State(relay): State<App>, headers: HeaderMap) -> Result<Json<Usage>> {
    let (account, _) = request_owner(&relay, &headers).await?;
    let totals = query("SELECT used,blobs FROM accounts WHERE id=$1")
        .bind(account)
        .fetch_one(&relay.pool)
        .await?;
    let owned = owned_spaces(&relay, account).await?;
    let mut connection = relay.pool.acquire().await?;

    Ok(Json(Usage {
        used: totals.get(0),
        quota: reported_quota(relay.quota),
        blobs: totals.get(1),
        max_blobs: relay.max_blobs,
        spaces: stored_in_spaces(&mut connection, account, &owned).await?,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_relay::{TEST_BLOB_LIMIT, TEST_QUOTA, start};
    use serde_json::{Value, json};

    const BLOB: &[u8] = &[3; 5000];

    #[test]
    fn an_unlimited_quota_is_reported_as_missing() {
        assert_eq!(reported_quota(UNLIMITED_QUOTA), None);
        assert_eq!(reported_quota(TEST_QUOTA), Some(TEST_QUOTA));
    }

    #[tokio::test]
    #[ignore = "uses a disposable PostgreSQL; set TEST_DATABASE_URL"]
    async fn usage_reports_the_account_totals_and_each_owned_space() {
        let relay = start(TEST_QUOTA, TEST_BLOB_LIMIT).await;
        let owner = relay.member().await;
        let (notebook, drive) = (relay.own_space(&owner).await, relay.own_space(&owner).await);
        let stranger = relay.member().await;
        let elsewhere = relay.own_space(&stranger).await;

        for _ in 0..2 {
            assert_eq!(relay.upload(&owner, drive, Uuid::new_v4(), BLOB).await, 201);
        }

        assert_eq!(
            relay
                .upload(&stranger, elsewhere, Uuid::new_v4(), BLOB)
                .await,
            201
        );
        let mut spaces = vec![json!([notebook, 0, 0]), json!([drive, 10000, 2])];

        spaces.sort_by_key(|entry| entry[0].as_str().map(str::to_owned));
        let reply = relay.call("GET", "/v1/usage", &owner.headers(), &[]).await;

        assert_eq!(reply.status, 200);
        assert_eq!(
            reply.json::<Value>(),
            json!({
                "used": 10000,
                "quota": TEST_QUOTA,
                "blobs": 2,
                "max_blobs": TEST_BLOB_LIMIT,
                "spaces": spaces,
            })
        );
        assert_eq!(relay.call("GET", "/v1/usage", &[], &[]).await.status, 401);
        relay.finish().await;
    }
}
