use super::{
    challenges::{Challenge, open_challenge, take_challenge, take_ticket},
    checks::{admit_client, charge_password_attempt, check_username},
    sessions::issue_session,
};

use crate::{App, Result, bad, client_network, denied};
use axum::{Json, extract::State, http::HeaderMap};
use ed25519_dalek::{Signature, VerifyingKey};
use kladde_crypto::{device_key, opaque::*};

use kladde_protocol::{account::*, decode, encode};
use rand::rngs::OsRng;
use sha2::{Digest, Sha256};
use sqlx_core::{query::query, row::Row};
use sqlx_postgres::PgConnection;
use uuid::Uuid;

fn login_parameters() -> ServerLoginParameters<'static, 'static> {
    ServerLoginParameters {
        context: Some(CONTEXT),
        ..Default::default()
    }
}

pub async fn login_start(
    State(relay): State<App>,
    headers: HeaderMap,
    Json(input): Json<Start>,
) -> Result<Json<Reply>> {
    admit_client(&relay, &headers)?;
    check_username(&input.user)?;
    let row = query("SELECT record,id FROM accounts WHERE username=$1")
        .bind(&input.user)
        .fetch_optional(&relay.pool)
        .await?;

    charge_password_attempt(&relay, &headers, row.as_ref().map(|login| login.get(1)))?;

    let record = row
        .map(|login| {
            ServerRegistration::<Suite>::deserialize(login.get::<Vec<u8>, _>(0).as_slice())
        })
        .transpose()
        .map_err(|_| denied())?;
    let login = ServerLogin::start(
        &mut OsRng,
        &relay.setup,
        record,
        CredentialRequest::deserialize(&input.message).map_err(|_| bad())?,
        input.user.as_bytes(),
        login_parameters(),
    )
    .map_err(|_| denied())?;

    Ok(Json(Reply {
        challenge: open_challenge(&relay, Challenge::Login(input.user, Box::new(login.state)))?,
        message: login.message.serialize().to_vec(),
    }))
}

pub async fn login_finish(
    State(relay): State<App>,
    headers: HeaderMap,
    Json(input): Json<Login>,
) -> Result<Json<GetKeys>> {
    let Challenge::Login(name, state) = take_challenge(&relay, input.challenge)? else {
        return Err(denied());
    };

    state
        .finish(
            CredentialFinalization::deserialize(&input.message).map_err(|_| denied())?,
            login_parameters(),
        )
        .map_err(|_| denied())?;
    let row=query("SELECT a.id,b.bundle FROM accounts a JOIN key_blobs b ON a.id=b.account WHERE a.username=$1").bind(name).fetch_one(&relay.pool).await?;
    let account = row.get(0);
    let network = client_network(&relay, &headers);

    relay.sign_ins.succeeded(account, network.as_deref());
    let secret = hex::encode(kladde_crypto::random::<32>());
    let ticket = open_challenge(
        &relay,
        Challenge::Ticket(account, Sha256::digest(secret.as_bytes()).into()),
    )?;

    Ok(Json(GetKeys {
        ticket: format!("{ticket}:{secret}"),
        bundle: decode(row.get::<Vec<u8>, _>(1).as_slice())?,
    }))
}

async fn locked_identity(tx: &mut PgConnection, account: Uuid) -> Result<VerifyingKey> {
    let row = query("SELECT identity FROM accounts WHERE id=$1 FOR UPDATE")
        .bind(account)
        .fetch_one(&mut *tx)
        .await?;
    let identity: [u8; 32] = row.get::<Vec<u8>, _>(0).try_into().map_err(|_| bad())?;

    VerifyingKey::from_bytes(&identity).map_err(|_| bad())
}

pub async fn enroll(State(relay): State<App>, Json(input): Json<Enroll>) -> Result<Json<Session>> {
    let account = take_ticket(&relay, &input.ticket)?;
    let mut tx = relay.pool.begin().await?;
    let public = locked_identity(&mut tx, account).await?;
    let device = device_key(&public, account, &input.cert).map_err(|_| denied())?;

    device
        .verify_strict(
            &encode(&(b"kladde/v1/enroll", &input.ticket, &input.cert))?,
            &Signature::from_slice(&input.proof).map_err(|_| denied())?,
        )
        .map_err(|_| denied())?;
    let cert = encode(&input.cert)?;

    query("INSERT INTO devices VALUES($1,$2,$3,false) ON CONFLICT DO NOTHING")
        .bind(input.cert.device)
        .bind(account)
        .bind(&cert)
        .execute(&mut *tx)
        .await?;
    if query(
        "SELECT 1 FROM devices WHERE id=$1 AND account=$2 AND cert=$3 AND NOT revoked FOR UPDATE",
    )
    .bind(input.cert.device)
    .bind(account)
    .bind(cert)
    .fetch_optional(&mut *tx)
    .await?
    .is_none()
    {
        return Err(denied());
    }

    let token = issue_session(&mut tx, account, input.cert.device).await?;

    tx.commit().await?;

    Ok(Json(Session { token }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_relay::{Member, TEST_BLOB_LIMIT, TEST_QUOTA, start};
    use ed25519_dalek::{Signer, SigningKey};

    const SECRET: &str = "ticket";

    fn enrollment(relay: &App, owner: &Member) -> Vec<u8> {
        let signer = SigningKey::generate(&mut OsRng);
        let public = signer.verifying_key().to_bytes();
        let cert =
            kladde_crypto::certify(&owner.identity, owner.account, Uuid::new_v4(), public).unwrap();
        let digest = Sha256::digest(SECRET.as_bytes()).into();
        let id = open_challenge(relay, Challenge::Ticket(owner.account, digest)).unwrap();
        let ticket = format!("{id}:{SECRET}");
        let message = encode(&(b"kladde/v1/enroll", &ticket, &cert)).unwrap();
        let proof = signer.sign(&message).to_bytes().to_vec();

        serde_json::to_vec(&Enroll {
            ticket,
            cert,
            proof,
        })
        .unwrap()
    }

    #[tokio::test]
    #[ignore = "uses a disposable PostgreSQL; set TEST_DATABASE_URL"]
    async fn a_device_certified_with_replaced_keys_is_not_enrolled() {
        let relay = start(TEST_QUOTA, TEST_BLOB_LIMIT).await;
        let owner = relay.member().await;
        let mut headers = kladde_protocol::compat::client_headers().to_vec();

        headers.push(("content-type", "application/json".into()));
        let enrolled = enrollment(&relay.app, &owner);
        let reply = relay.call("POST", "/v1/enroll", &headers, &enrolled).await;

        assert_eq!(reply.status, 200);
        let next = SigningKey::generate(&mut OsRng).verifying_key().to_bytes();
        let change = format!(
            "UPDATE accounts SET identity='\\x{}' WHERE id='{}'",
            hex::encode(next),
            owner.account
        );
        let late = enrollment(&relay.app, &owner);
        let request = relay.call("POST", "/v1/enroll", &headers, &late);

        assert_eq!(relay.changed_during(&change, request).await.status, 401);
        relay.finish().await;
    }
}
