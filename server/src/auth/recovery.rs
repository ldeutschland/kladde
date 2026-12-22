use super::{
    challenges::{Challenge, awaits_new_keys, open_challenge, take_challenge, take_ticket},
    checks::{admit_client, check_bundle, check_username, verify_signature},
};

use crate::{
    App, Fault, Result, Shared, bad,
    blobs::storage::BlobStorage,
    closings::{close_spaces, rotation_state},
    denied, json_body,
    usage::stored_in_spaces,
};

use axum::{
    Json,
    extract::{Request, State},
    http::{HeaderMap, StatusCode},
};

use kladde_crypto::opaque::*;
use kladde_protocol::{account::*, decode, encode};
use sqlx_core::{query::query, row::Row};
use uuid::Uuid;

pub const DECOY_SEED: &[u8] = b"kladde/v1/decoy-seed";
const DECOY_ACCOUNT: &[u8] = b"kladde/v1/decoy-account";

fn decoy_account(relay: &Shared, name: &str) -> Result<Uuid> {
    let bytes = kladde_crypto::derive(relay.decoys.as_ref(), name.as_bytes(), DECOY_ACCOUNT)
        .map_err(|_| bad())?;
    let mut id = [0u8; 16];

    id.copy_from_slice(&bytes[..16]);

    Ok(uuid::Builder::from_random_bytes(id).into_uuid())
}

pub async fn recovery_start(
    State(relay): State<App>,
    headers: HeaderMap,
    Json(input): Json<RecoveryStart>,
) -> Result<Json<RecoveryChallenge>> {
    admit_client(&relay, &headers)?;
    check_username(&input.user)?;
    let known = query("SELECT id FROM accounts WHERE username=$1")
        .bind(&input.user)
        .fetch_optional(&relay.pool)
        .await?;
    let account = match known {
        Some(row) => row.get(0),
        None => decoy_account(&relay, &input.user)?,
    };

    Ok(Json(RecoveryChallenge {
        nonce: open_challenge(&relay, Challenge::Recovery(account))?,
        account,
    }))
}

pub async fn recovery_keys(
    State(relay): State<App>,
    Json(input): Json<RecoveryKeys>,
) -> Result<Json<RecoveryInfo>> {
    let Challenge::Recovery(account) = take_challenge(&relay, input.nonce)? else {
        return Err(denied());
    };

    let row = query("SELECT a.recovery,a.identity,b.bundle FROM accounts a JOIN key_blobs b ON b.account=a.id WHERE a.id=$1")
        .bind(account)
        .fetch_optional(&relay.pool)
        .await?
        .ok_or_else(denied)?;
    let message = recovery_keys_message(input.nonce, account)?;
    let holds = |column: usize| {
        verify_signature(&row.get::<Vec<u8>, _>(column), &message, &input.proof).is_ok()
    };

    let holds_phrase = holds(0);

    if !holds_phrase && !holds(1) {
        return Err(denied());
    }

    let spaces: Vec<(Uuid, Vec<u8>)> = query("SELECT k.space,k.key_blob FROM workspace_keys k JOIN workspaces w ON w.id=k.space WHERE w.owner=$1 ORDER BY k.space")
        .bind(account)
        .fetch_all(&relay.pool)
        .await?
        .iter()
        .map(|r| (r.get(0), r.get(1)))
        .collect();
    let state = rotation_state(&relay, account).await?;
    let challenge = match holds_phrase {
        true => Challenge::Repair(account, spaces.iter().map(|(id, _)| *id).collect()),
        false => Challenge::Rekey(account),
    };

    Ok(Json(RecoveryInfo {
        nonce: open_challenge(&relay, challenge)?,
        bundle: decode(&row.get::<Vec<u8>, _>(2))?,
        spaces,
        heads: state.heads,
        closings: state.closings,
        signers: state.signers,
    }))
}

fn rekey_signer(
    relay: &App,
    account: Uuid,
    stored: &AccountBundle,
    reset: &Reset,
) -> Result<[u8; 32]> {
    let Some(ticket) = &reset.login_ticket else {
        return Ok(stored.recovery_public);
    };

    if take_ticket(relay, ticket)? != account {
        return Err(denied());
    }

    Ok(stored.identity)
}

fn verify_rekey(public: &[u8; 32], reset: &Reset) -> Result<()> {
    let message = encode(&(
        b"kladde/v1/rekey",
        reset.nonce,
        &reset.login_ticket,
        &reset.record,
        &reset.bundle,
        &reset.spaces,
    ))?;

    verify_signature(public, &message, &reset.proof)
}

async fn replace_space_keys(
    tx: &mut sqlx_postgres::PgConnection,
    account: Uuid,
    spaces: &[(Uuid, Vec<u8>)],
    droppable: &[Uuid],
) -> Result<Vec<Uuid>> {
    let owned: Vec<Uuid> = query("SELECT k.space FROM workspace_keys k JOIN workspaces w ON w.id=k.space WHERE w.owner=$1 ORDER BY k.space FOR UPDATE")
        .bind(account)
        .fetch_all(&mut *tx)
        .await?
        .iter()
        .map(|r| r.get(0))
        .collect();
    let provided: Vec<Uuid> = spaces.iter().map(|(id, _)| *id).collect();
    let dropped: Vec<Uuid> = owned
        .iter()
        .filter(|id| !provided.contains(id))
        .copied()
        .collect();
    if !provided.windows(2).all(|w| w[0] < w[1])
        || provided.iter().any(|id| !owned.contains(id))
        || spaces
            .iter()
            .any(|(_, k)| !(48..=MAX_WRAPPED_KEYS).contains(&k.len()))
    {
        return Err(Fault(StatusCode::CONFLICT));
    }

    if dropped.iter().any(|id| !droppable.contains(id)) {
        return Err(Fault(StatusCode::PRECONDITION_FAILED));
    }

    for (space, key) in spaces {
        query("UPDATE workspace_keys SET key_blob=$1 WHERE space=$2")
            .bind(key)
            .bind(space)
            .execute(&mut *tx)
            .await?;
    }

    Ok(dropped)
}

pub(super) async fn hold_spaces(tx: &mut sqlx_postgres::PgConnection, owner: Uuid) -> Result<()> {
    query("SELECT id FROM workspaces WHERE owner=$1 ORDER BY id FOR NO KEY UPDATE")
        .bind(owner)
        .execute(&mut *tx)
        .await?;

    Ok(())
}

pub(super) async fn drop_spaces(
    tx: &mut sqlx_postgres::PgConnection,
    account: Uuid,
    spaces: &[Uuid],
) -> Result<Vec<Uuid>> {
    let mut files = Vec::new();

    for space in spaces {
        files.extend(drop_space(tx, account, *space).await?);
    }

    Ok(files)
}

async fn drop_space(
    tx: &mut sqlx_postgres::PgConnection,
    owner: Uuid,
    space: Uuid,
) -> Result<Vec<Uuid>> {
    let Some((_, freed, blobs)) = stored_in_spaces(tx, owner, &[space]).await?.pop() else {
        return Ok(Vec::new());
    };

    let files = query("SELECT id FROM blobs WHERE space=$1")
        .bind(space)
        .fetch_all(&mut *tx)
        .await?
        .iter()
        .map(|r| r.get(0))
        .collect();

    query("DELETE FROM workspaces WHERE id=$1 AND owner=$2")
        .bind(space)
        .bind(owner)
        .execute(&mut *tx)
        .await?;
    query("UPDATE accounts SET used=GREATEST(0,used-$1),blobs=GREATEST(0,blobs-$2) WHERE id=$3")
        .bind(freed)
        .bind(blobs)
        .bind(owner)
        .execute(&mut *tx)
        .await?;

    Ok(files)
}

async fn change_spaces(
    tx: &mut sqlx_postgres::PgConnection,
    account: Uuid,
    input: &Reset,
    droppable: &[Uuid],
) -> Result<Vec<Uuid>> {
    close_spaces(tx, account, &input.bundle.identity, &input.closings).await?;
    let dropped = replace_space_keys(tx, account, &input.spaces, droppable).await?;

    drop_spaces(tx, account, &dropped).await
}

pub async fn recovery_finish(State(relay): State<App>, request: Request) -> Result<Json<bool>> {
    admit_client(&relay, request.headers())?;

    if !awaits_new_keys(&relay)? {
        return Err(denied());
    }

    let input: Reset = json_body(request).await?;
    let (account, listed) = match take_challenge(&relay, input.nonce)? {
        Challenge::Repair(account, listed) if input.login_ticket.is_none() => (account, listed),
        Challenge::Repair(account, _) | Challenge::Rekey(account) => (account, Vec::new()),
        _ => return Err(denied()),
    };

    check_bundle(&input.bundle)?;
    let mut tx = relay.pool.begin().await?;

    hold_spaces(&mut tx, account).await?;
    query("SELECT id FROM accounts WHERE id=$1 FOR UPDATE")
        .bind(account)
        .fetch_one(&mut *tx)
        .await?;
    let row = query("SELECT bundle FROM key_blobs WHERE account=$1 FOR UPDATE")
        .bind(account)
        .fetch_one(&mut *tx)
        .await?;
    let stored: AccountBundle = decode(&row.get::<Vec<u8>, _>(0))?;

    if input.bundle.account != account || input.bundle.space != stored.space {
        return Err(denied());
    }

    verify_rekey(&rekey_signer(&relay, account, &stored, &input)?, &input)?;
    let record = ServerRegistration::<Suite>::finish(
        RegistrationUpload::deserialize(&input.record).map_err(|_| bad())?,
    );

    let files = change_spaces(&mut tx, account, &input, &listed)
        .await
        .inspect_err(|_| relay.pauses.begin(account))?;

    query("UPDATE accounts SET record=$1,identity=$2,recovery=$3 WHERE id=$4")
        .bind(record.serialize().as_slice())
        .bind(input.bundle.identity.as_slice())
        .bind(input.bundle.recovery_public.as_slice())
        .bind(account)
        .execute(&mut *tx)
        .await?;
    query("UPDATE key_blobs SET bundle=$1 WHERE account=$2")
        .bind(encode(&input.bundle)?)
        .bind(account)
        .execute(&mut *tx)
        .await?;
    query("UPDATE devices SET revoked=true WHERE account=$1")
        .bind(account)
        .execute(&mut *tx)
        .await?;
    query("DELETE FROM sessions WHERE account=$1")
        .bind(account)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    relay.pauses.end(account);
    erase_unreferenced(&relay, account, files).await;

    Ok(Json(true))
}

pub(super) async fn erase_unreferenced(relay: &App, account: Uuid, files: Vec<Uuid>) {
    for file in files {
        let referenced = query(
            "SELECT 1 FROM blobs b JOIN workspaces w ON w.id=b.space WHERE b.id=$1 AND w.owner=$2",
        )
        .bind(file)
        .bind(account)
        .fetch_optional(&relay.pool)
        .await;

        if matches!(referenced, Ok(None)) {
            let _ = relay.blobs.erase_file(account, file).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_relay::{Member, TEST_BLOB_LIMIT, TEST_QUOTA, start};
    use ed25519_dalek::{Signer, SigningKey};
    use rand::rngs::OsRng;

    const BLOB: &[u8] = &[5; 6000];
    const KEYS: &[u8] = &[1; 64];
    const PASSWORD: &[u8] = b"test-only-long-password";

    #[tokio::test]
    #[ignore = "uses a disposable PostgreSQL; set TEST_DATABASE_URL"]
    async fn dropping_a_space_returns_its_blobs_to_the_counter() {
        let relay = start(TEST_QUOTA, TEST_BLOB_LIMIT).await;
        let owner = relay.member().await;
        let (kept, dropped) = (relay.own_space(&owner).await, relay.own_space(&owner).await);
        let ids = [Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4()];

        assert_eq!(relay.upload(&owner, kept, ids[0], BLOB).await, 201);
        assert_eq!(relay.upload(&owner, dropped, ids[1], BLOB).await, 201);
        assert_eq!(relay.upload(&owner, dropped, ids[2], BLOB).await, 201);
        let stranger = relay.member().await;
        let foreign = relay.own_space(&stranger).await;
        let mut tx = relay.app.pool.begin().await.unwrap();
        let mut files = drop_spaces(&mut tx, owner.account, &[dropped, foreign])
            .await
            .unwrap();

        tx.commit().await.unwrap();
        files.sort();
        let mut expected = vec![ids[1], ids[2]];

        expected.sort();
        assert_eq!(files, expected);
        assert_eq!(relay.counters(owner.account).await, (6000, 1));
        erase_unreferenced(&relay.app, owner.account, files).await;
        assert!(relay.stored_file(owner.account, ids[0]).exists());
        assert!(!relay.stored_file(owner.account, ids[1]).exists());
        let survivors = query("SELECT 1 FROM workspaces WHERE id=$1")
            .bind(foreign)
            .fetch_optional(&relay.app.pool)
            .await
            .unwrap();

        assert!(survivors.is_some());
        relay.finish().await;
    }

    async fn keyed_space(relay: &crate::test_relay::Relay, owner: &Member) -> Uuid {
        let space = relay.own_space(owner).await;

        query("INSERT INTO workspace_keys(space,key_blob) VALUES($1,$2)")
            .bind(space)
            .bind(KEYS)
            .execute(&relay.app.pool)
            .await
            .unwrap();

        space
    }

    #[tokio::test]
    #[ignore = "uses a disposable PostgreSQL; set TEST_DATABASE_URL"]
    async fn recovery_only_drops_notebooks_that_it_listed() {
        let relay = start(TEST_QUOTA, TEST_BLOB_LIMIT).await;
        let owner = relay.member().await;
        let kept = keyed_space(&relay, &owner).await;
        let unreadable = keyed_space(&relay, &owner).await;
        let added = keyed_space(&relay, &owner).await;
        let mut tx = relay.app.pool.begin().await.unwrap();
        let mut provided = [(kept, KEYS.to_vec()), (added, KEYS.to_vec())];

        provided.sort();
        let listed = [kept, unreadable];
        let dropped = replace_space_keys(&mut tx, owner.account, &provided, &listed).await;

        assert_eq!(dropped.unwrap(), [unreadable]);
        let without_added = [(kept, KEYS.to_vec())];
        let refused = replace_space_keys(&mut tx, owner.account, &without_added, &listed).await;

        assert_eq!(refused.unwrap_err().0, StatusCode::PRECONDITION_FAILED);
        let without_phrase = replace_space_keys(&mut tx, owner.account, &provided, &[]).await;

        assert_eq!(
            without_phrase.unwrap_err().0,
            StatusCode::PRECONDITION_FAILED
        );
        drop(tx);
        relay.finish().await;
    }

    fn new_record(relay: &App) -> Vec<u8> {
        let started = ClientRegistration::<Suite>::start(&mut OsRng, PASSWORD).unwrap();
        let reply =
            ServerRegistration::<Suite>::start(&relay.setup, started.message, b"member").unwrap();
        let parameters = ClientRegistrationFinishParameters::default();
        let finished = started
            .state
            .finish(&mut OsRng, PASSWORD, reply.message, parameters)
            .unwrap();

        finished.message.serialize().to_vec()
    }

    fn signed_reset(
        relay: &App,
        phrase: &SigningKey,
        bundle: AccountBundle,
        spaces: Vec<(Uuid, Vec<u8>)>,
        closings: Vec<ClosingProof>,
    ) -> Vec<u8> {
        let nonce = open_challenge(relay, Challenge::Rekey(bundle.account)).unwrap();
        let mut reset = Reset {
            login_ticket: None,
            nonce,
            record: new_record(relay),
            bundle,
            spaces,
            proof: Vec::new(),
            closings,
        };

        let message = encode(&(
            b"kladde/v1/rekey",
            reset.nonce,
            &reset.login_ticket,
            &reset.record,
            &reset.bundle,
            &reset.spaces,
        ))
        .unwrap();

        reset.proof = phrase.sign(&message).to_bytes().to_vec();

        serde_json::to_vec(&reset).unwrap()
    }

    #[tokio::test]
    #[ignore = "uses a disposable PostgreSQL; set TEST_DATABASE_URL"]
    async fn a_password_change_waits_for_a_device_that_is_syncing() {
        let relay = start(TEST_QUOTA, TEST_BLOB_LIMIT).await;
        let owner = relay.member().await;
        let phrase = SigningKey::generate(&mut OsRng);
        let bundle = relay
            .open_account(&owner, phrase.verifying_key().to_bytes())
            .await;
        let mut headers = kladde_protocol::compat::client_headers().to_vec();

        headers.push(("content-type", "application/json".into()));
        let spaces = vec![(keyed_space(&relay, &owner).await, KEYS.to_vec())];
        let reset = signed_reset(&relay.app, &phrase, bundle, spaces, Vec::new());
        let request = relay.call("POST", "/v1/recovery/finish", &headers, &reset);

        assert_eq!(relay.synced_during(&owner, request).await.status, 200);
        relay.finish().await;
    }

    async fn mark_of(relay: &crate::test_relay::Relay, space: Uuid) -> i64 {
        query("SELECT mark FROM workspaces WHERE id=$1")
            .bind(space)
            .fetch_one(&relay.app.pool)
            .await
            .unwrap()
            .get(0)
    }

    fn closed(owner: &Member, space: Uuid, mark: i64) -> ClosingProof {
        let heads = encode(&Vec::<ChainHead>::new()).unwrap();
        let digest = kladde_crypto::digest(&heads);
        let message = closing_message(owner.account, space, &digest).unwrap();

        ClosingProof {
            space,
            mark,
            heads,
            proof: owner.identity.sign(&message).to_bytes().to_vec(),
        }
    }

    #[tokio::test]
    #[ignore = "uses a disposable PostgreSQL; set TEST_DATABASE_URL"]
    async fn a_device_cannot_keep_its_own_removal_from_happening() {
        let relay = start(TEST_QUOTA, TEST_BLOB_LIMIT).await;
        let owner = relay.member().await;
        let phrase = SigningKey::generate(&mut OsRng);
        let bundle = relay
            .open_account(&owner, phrase.verifying_key().to_bytes())
            .await;
        let space = keyed_space(&relay, &owner).await;
        let mut headers = kladde_protocol::compat::client_headers().to_vec();

        headers.push(("content-type", "application/json".into()));
        let write = async || {
            let doc = Uuid::new_v4();
            let message = purge_message(owner.account, space, doc).unwrap();
            let mut headers = owner.headers();

            headers.push(owner.signed(&message));
            let path = format!("/v1/spaces/{space}/docs/{doc}");

            relay.call("DELETE", &path, &headers, &[]).await.status
        };

        let remove = async |mark: i64| {
            let spaces = vec![(space, KEYS.to_vec())];
            let closings = vec![closed(&owner, space, mark)];
            let reset = signed_reset(&relay.app, &phrase, bundle.clone(), spaces, closings);

            relay
                .call("POST", "/v1/recovery/finish", &headers, &reset)
                .await
                .status
        };

        let seen = mark_of(&relay, space).await;

        assert_eq!(write().await, 204);
        assert_eq!(remove(seen).await, 412);
        let seen = mark_of(&relay, space).await;

        assert_eq!(write().await, 503);
        assert_eq!(remove(seen).await, 200);
        assert_eq!(write().await, 401);
        assert!(relay.app.pauses.check(owner.account).is_ok());
        relay.finish().await;
    }

    #[tokio::test]
    #[ignore = "uses a disposable PostgreSQL; set TEST_DATABASE_URL"]
    async fn new_keys_are_only_read_while_a_key_change_is_open() {
        let relay = start(TEST_QUOTA, TEST_BLOB_LIMIT).await;
        let owner = relay.member().await;
        let headers = kladde_protocol::compat::client_headers();
        let finish = async || {
            relay
                .call("POST", "/v1/recovery/finish", &headers, b"no keys")
                .await
                .status
        };

        open_challenge(&relay.app, Challenge::Recovery(owner.account)).unwrap();
        assert_eq!(finish().await, 401);
        open_challenge(&relay.app, Challenge::Rekey(owner.account)).unwrap();
        assert_eq!(finish().await, 415);
        relay.finish().await;
    }
}
