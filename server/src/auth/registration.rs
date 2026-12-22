use super::checks::{admit_client, charge_password_attempt, check_bundle, check_username};
use crate::{App, Fault, Result, Shared, bad};
use axum::{
    Json,
    extract::State,
    http::{HeaderMap, StatusCode},
};

use kladde_crypto::opaque::*;
use kladde_protocol::{account::*, encode};
use sqlx_core::{query::query, row::Row};
use uuid::Uuid;

fn require_open(relay: &Shared) -> Result<()> {
    if !relay.registration {
        return Err(Fault(StatusCode::FORBIDDEN));
    }

    Ok(())
}

pub async fn register_start(
    State(relay): State<App>,
    headers: HeaderMap,
    Json(input): Json<Start>,
) -> Result<Json<Reply>> {
    admit_client(&relay, &headers)?;
    check_username(&input.user)?;
    let known = query("SELECT id FROM accounts WHERE username=$1")
        .bind(&input.user)
        .fetch_optional(&relay.pool)
        .await?
        .map(|account| account.get(0));

    charge_password_attempt(&relay, &headers, known)?;
    let msg = RegistrationRequest::deserialize(&input.message).map_err(|_| bad())?;
    let registration = ServerRegistration::<Suite>::start(&relay.setup, msg, input.user.as_bytes())
        .map_err(|_| bad())?;
    Ok(Json(Reply {
        challenge: Uuid::new_v4(),
        message: registration.message.serialize().to_vec(),
    }))
}

pub async fn register_finish(
    State(relay): State<App>,
    headers: HeaderMap,
    Json(input): Json<Register>,
) -> Result<Json<bool>> {
    require_open(&relay)?;
    admit_client(&relay, &headers)?;
    check_username(&input.user)?;
    check_bundle(&input.bundle)?;
    let record = ServerRegistration::<Suite>::finish(
        RegistrationUpload::deserialize(&input.record).map_err(|_| bad())?,
    );
    let bundle = input.bundle;
    let mut tx = relay.pool.begin().await?;

    query("INSERT INTO accounts(id,username,record,identity,recovery) VALUES($1,$2,$3,$4,$5)")
        .bind(bundle.account)
        .bind(input.user)
        .bind(record.serialize().as_slice())
        .bind(bundle.identity.as_slice())
        .bind(bundle.recovery_public.as_slice())
        .execute(&mut *tx)
        .await?;
    query("INSERT INTO key_blobs VALUES($1,$2)")
        .bind(bundle.account)
        .bind(encode(&bundle)?)
        .execute(&mut *tx)
        .await?;
    query("INSERT INTO workspaces VALUES($1,$2)")
        .bind(bundle.space)
        .bind(bundle.account)
        .execute(&mut *tx)
        .await?;
    query("INSERT INTO memberships VALUES($1,$2)")
        .bind(bundle.space)
        .bind(bundle.account)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;

    Ok(Json(true))
}

#[cfg(test)]
mod tests {
    use crate::test_relay::{Member, Relay, start_behind_proxy};

    const HOME: &str = "198.51.100.9";

    async fn start_status(relay: &Relay, owner: &Member, network: &str) -> u16 {
        let mut headers = kladde_protocol::compat::client_headers().to_vec();
        let user = owner.account.simple().to_string();
        let body = serde_json::json!({ "user": user, "message": [] }).to_string();

        headers.push(("content-type", "application/json".into()));
        headers.push(("x-forwarded-for", network.into()));

        relay
            .call("POST", "/v1/register/start", &headers, body.as_bytes())
            .await
            .status
    }

    #[tokio::test]
    #[ignore = "uses a disposable PostgreSQL; set TEST_DATABASE_URL"]
    async fn strangers_cannot_keep_an_account_from_changing_its_keys() {
        let relay = start_behind_proxy().await;
        let owner = relay.member().await;
        let mut headers = owner.headers();

        headers.push(("x-forwarded-for", HOME.into()));
        assert_eq!(
            relay.call("GET", "/v1/usage", &headers, &[]).await.status,
            200
        );

        for n in 0..5 {
            for _ in 0..10 {
                let status = start_status(&relay, &owner, &format!("203.0.113.{n}")).await;

                assert_eq!(status, 400);
            }
        }

        assert_eq!(start_status(&relay, &owner, "203.0.113.99").await, 429);
        assert_eq!(start_status(&relay, &owner, HOME).await, 400);
        relay.finish().await;
    }
}
