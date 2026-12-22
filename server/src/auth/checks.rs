use crate::{Result, Shared, admit_forwarded, bad, client_network, denied, throttled};
use axum::http::HeaderMap;
use ed25519_dalek::{Signature, VerifyingKey};
use kladde_crypto::device_key;
use kladde_protocol::{account::*, decode};
use sqlx_core::{query::query, row::Row};
use sqlx_postgres::PgConnection;
use uuid::Uuid;

const PROOF_BYTES: usize = 64;

pub(super) fn admit_client(relay: &Shared, headers: &HeaderMap) -> Result<()> {
    admit_forwarded(relay.clients.as_ref(), headers)
}

pub(super) fn charge_password_attempt(
    relay: &Shared,
    headers: &HeaderMap,
    account: Option<Uuid>,
) -> Result<()> {
    let Some(account) = account else {
        return Ok(());
    };

    let network = client_network(relay, headers);

    if !relay.sign_ins.admit(account, network.as_deref()) {
        return Err(throttled());
    }

    Ok(())
}

pub(crate) fn check_username(name: &str) -> Result<()> {
    if !(3..=64).contains(&name.len())
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
    {
        return Err(bad());
    }

    Ok(())
}

pub(super) fn check_bundle(bundle: &AccountBundle) -> Result<()> {
    if bundle.version != 1
        || bundle.ksf != 1
        || bundle.keys.len() > MAX_WRAPPED_KEYS
        || bundle.keys.is_empty()
        || bundle.account.get_version_num() != 4
        || bundle.space.get_version_num() != 4
    {
        return Err(bad());
    }

    Ok(())
}

pub(crate) fn verify_signature(public: &[u8], message: &[u8], proof: &[u8]) -> Result<()> {
    VerifyingKey::from_bytes(public.try_into().map_err(|_| denied())?)
        .map_err(|_| denied())?
        .verify_strict(
            message,
            &Signature::from_slice(proof).map_err(|_| denied())?,
        )
        .map_err(|_| denied())
}

pub(crate) async fn device_public(
    relay: &Shared,
    account: Uuid,
    device: Uuid,
) -> Result<VerifyingKey> {
    let row = query("SELECT d.cert,a.identity FROM devices d JOIN accounts a ON a.id=d.account WHERE d.id=$1 AND d.account=$2 AND NOT d.revoked")
        .bind(device)
        .bind(account)
        .fetch_optional(&relay.pool)
        .await?
        .ok_or_else(denied)?;
    let identity = VerifyingKey::from_bytes(
        row.get::<Vec<u8>, _>(1)
            .as_slice()
            .try_into()
            .map_err(|_| denied())?,
    )
    .map_err(|_| denied())?;
    let cert: kladde_protocol::Certificate = decode(&row.get::<Vec<u8>, _>(0))?;

    device_key(&identity, account, &cert).map_err(|_| denied())
}

pub(crate) async fn require_active_device(
    tx: &mut PgConnection,
    account: Uuid,
    device: Uuid,
) -> Result<()> {
    query("SELECT 1 FROM devices WHERE id=$1 AND account=$2 AND NOT revoked")
        .bind(device)
        .bind(account)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(denied)?;

    Ok(())
}

pub(crate) async fn device_signed(
    relay: &Shared,
    account: Uuid,
    device: Uuid,
    message: &[u8],
    proof: &[u8],
) -> Result<()> {
    device_public(relay, account, device)
        .await?
        .verify_strict(
            message,
            &Signature::from_slice(proof).map_err(|_| denied())?,
        )
        .map_err(|_| denied())
}

pub(crate) fn proof_of(headers: &HeaderMap) -> Result<Vec<u8>> {
    headers
        .get(PROOF_HEADER)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| hex::decode(v).ok())
        .filter(|proof| proof.len() == PROOF_BYTES)
        .ok_or_else(denied)
}

pub(crate) async fn request_signed(
    relay: &Shared,
    headers: &HeaderMap,
    account: Uuid,
    device: Uuid,
    message: &[u8],
) -> Result<Vec<u8>> {
    let proof = proof_of(headers)?;

    device_signed(relay, account, device, message, &proof).await?;

    Ok(proof)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_relay::{Member, TEST_BLOB_LIMIT, TEST_QUOTA, start};
    use kladde_protocol::account::{
        DeviceClosing, Erasures, SignedErasure, closing_message, erase_blob_message, purge_message,
    };

    const BLOB: &[u8] = &[7; 64];

    type Written = (&'static str, String, Option<Vec<u8>>, Vec<u8>);

    fn erasure(owner: &Member, id: Uuid, message: &[u8]) -> SignedErasure {
        SignedErasure {
            id,
            proof: owner.signed(message).1,
        }
    }

    fn closing(owner: &Member, space: Uuid) -> Vec<u8> {
        let heads = kladde_protocol::encode(&Vec::<kladde_protocol::account::ChainHead>::new());
        let heads = heads.unwrap();
        let digest = kladde_crypto::digest(&heads);
        let message = closing_message(owner.account, space, &digest).unwrap();
        let proof = hex::decode(owner.signed(&message).1).unwrap();

        serde_json::to_vec(&DeviceClosing { heads, proof }).unwrap()
    }

    fn writes(owner: &Member, space: Uuid, blob: Uuid) -> Vec<Written> {
        let base = format!("/v1/spaces/{space}");
        let doc = Uuid::new_v4();
        let purged = purge_message(owner.account, space, doc).unwrap();
        let erased = erase_blob_message(owner.account, space, blob).unwrap();
        let docs = Erasures {
            docs: vec![erasure(owner, doc, &purged)],
            blobs: Vec::new(),
        };

        let blobs = Erasures {
            docs: Vec::new(),
            blobs: vec![erasure(owner, blob, &erased)],
        };

        let batch = |erasures: &Erasures| serde_json::to_vec(erasures).unwrap();

        vec![
            (
                "PUT",
                format!("{base}/blobs/{}", Uuid::new_v4()),
                None,
                BLOB.into(),
            ),
            (
                "DELETE",
                format!("{base}/blobs/{blob}"),
                Some(erased),
                vec![],
            ),
            ("DELETE", format!("{base}/docs/{doc}"), Some(purged), vec![]),
            ("POST", format!("{base}/erasures"), None, batch(&docs)),
            ("POST", format!("{base}/erasures"), None, batch(&blobs)),
            (
                "PUT",
                format!("{base}/closing"),
                None,
                closing(owner, space),
            ),
        ]
    }

    async fn sign_in_again(relay: &crate::test_relay::Relay, member: &Member) {
        query("UPDATE devices SET revoked=false WHERE id=$1")
            .bind(member.device)
            .execute(&relay.app.pool)
            .await
            .unwrap();
    }

    #[tokio::test]
    #[ignore = "uses a disposable PostgreSQL; set TEST_DATABASE_URL"]
    async fn a_device_signed_out_while_its_request_waits_changes_nothing() {
        let relay = start(TEST_QUOTA, TEST_BLOB_LIMIT).await;
        let owner = relay.member().await;
        let space = relay.own_space(&owner).await;
        let blob = Uuid::new_v4();

        assert_eq!(relay.upload(&owner, space, blob, BLOB).await, 201);

        for (method, path, message, body) in writes(&owner, space, blob) {
            let mut headers = owner.headers();

            headers.push(("content-type", "application/json".into()));
            headers.extend(message.map(|signed| owner.signed(&signed)));
            let before = relay.counters(owner.account).await;
            let late = relay.call(method, &path, &headers, &body);
            let refused = relay.signed_out_during(&owner, late).await;

            assert_eq!(refused.status, 401, "{method} {path}");
            assert_eq!(relay.counters(owner.account).await, before);
            sign_in_again(&relay, &owner).await;
            let accepted = relay.call(method, &path, &headers, &body).await;

            assert!((200..300).contains(&accepted.status), "{method} {path}");
        }

        relay.finish().await;
    }

    fn bundle(keys: usize) -> AccountBundle {
        AccountBundle {
            version: 1,
            ksf: 1,
            account: Uuid::new_v4(),
            space: Uuid::new_v4(),
            identity: [0; 32],
            recovery_public: [0; 32],
            keys: vec![0; keys],
        }
    }

    #[test]
    fn a_bundle_may_carry_every_epoch_but_nothing_beyond() {
        assert!(check_bundle(&bundle(MAX_WRAPPED_KEYS)).is_ok());
        assert!(check_bundle(&bundle(MAX_WRAPPED_KEYS + 1)).is_err());
        assert!(check_bundle(&bundle(0)).is_err());
    }
}
