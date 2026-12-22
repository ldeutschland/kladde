use crate::{
    App, Fault, Result, Shared,
    auth::checks::{device_signed, require_active_device, verify_signature},
    bad, json_body, request_owner, require_member,
};

use axum::{
    Json,
    extract::{Path, Request, State},
    http::{HeaderMap, StatusCode},
};

use kladde_crypto as c;
use kladde_protocol::{
    Certificate,
    account::{
        ChainHead, Closing, ClosingProof, DeviceClosing, MAX_SHARED_BYTES, SpaceClosings,
        SpaceHeads, closing_message,
    },
    decode, decode_attachment, encode,
};

use sqlx_core::{query::query, row::Row};
use sqlx_postgres::{PgConnection, PgRow};
use uuid::Uuid;

const CHAIN_HEADS: &str = "SELECT DISTINCT ON (doc,device) doc,device,counter,digest FROM updates WHERE space=$1 ORDER BY doc,device,counter DESC";
const STORE_CLOSING: &str = "INSERT INTO closings(space,signer,heads,proof) VALUES($1,$2,$3,$4) ON CONFLICT(space,signer) DO UPDATE SET heads=excluded.heads,proof=excluded.proof";
const ROTATION_SIGNER: Uuid = Uuid::nil();

fn head_of(row: &PgRow) -> Result<ChainHead> {
    let counter = u64::try_from(row.get::<i64, _>(2)).map_err(|_| bad())?;
    let digest: [u8; 32] = row.get::<Vec<u8>, _>(3).try_into().map_err(|_| bad())?;

    Ok((row.get(0), row.get(1), counter, digest))
}

async fn chain_heads(conn: &mut PgConnection, space: Uuid) -> Result<Vec<u8>> {
    let rows = query(CHAIN_HEADS).bind(space).fetch_all(&mut *conn).await?;
    let mut heads = rows.iter().map(head_of).collect::<Result<Vec<_>>>()?;

    heads.sort_unstable();

    Ok(encode(&heads)?)
}

async fn space_heads(conn: &mut PgConnection, space: Uuid, mark: i64) -> Result<SpaceHeads> {
    Ok(SpaceHeads {
        space,
        mark,
        heads: chain_heads(conn, space).await?,
    })
}

type Snapshot = sqlx_core::transaction::Transaction<'static, sqlx_postgres::Postgres>;

async fn consistent_snapshot(relay: &Shared) -> Result<Snapshot> {
    let mut tx = relay.pool.begin().await?;

    query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
        .execute(&mut *tx)
        .await?;

    Ok(tx)
}

pub(crate) struct RotationState {
    pub(crate) heads: Vec<SpaceHeads>,
    pub(crate) closings: Vec<SpaceClosings>,
    pub(crate) signers: Vec<Certificate>,
}

async fn account_signers(conn: &mut PgConnection, account: Uuid) -> Result<Vec<Certificate>> {
    let rows = query("SELECT cert FROM devices WHERE account=$1 ORDER BY id")
        .bind(account)
        .fetch_all(&mut *conn)
        .await?;

    rows.iter()
        .map(|row| Ok(decode::<Certificate>(&row.get::<Vec<u8>, _>(0))?))
        .collect()
}

pub(crate) async fn rotation_state(relay: &Shared, account: Uuid) -> Result<RotationState> {
    let mut tx = consistent_snapshot(relay).await?;
    let spaces = query("SELECT id,mark FROM workspaces WHERE owner=$1 ORDER BY id")
        .bind(account)
        .fetch_all(&mut *tx)
        .await?;
    let mut state = RotationState {
        heads: Vec::with_capacity(spaces.len()),
        closings: Vec::with_capacity(spaces.len()),
        signers: account_signers(&mut tx, account).await?,
    };

    for row in &spaces {
        let space: Uuid = row.get(0);

        state
            .heads
            .push(space_heads(&mut tx, space, row.get(1)).await?);
        state.closings.push(SpaceClosings {
            space,
            lists: space_lists(&mut tx, space).await?,
        });
    }

    tx.commit().await?;

    Ok(state)
}

const SPACE_LISTS: &str = "SELECT c.heads,c.proof,d.cert FROM closings c LEFT JOIN devices d ON d.id=c.signer WHERE c.space=$1 ORDER BY c.signer";

async fn space_lists(conn: &mut PgConnection, space: Uuid) -> Result<Vec<Closing>> {
    let rows = query(SPACE_LISTS).bind(space).fetch_all(&mut *conn).await?;

    rows.iter().map(closing_of).collect()
}

fn closing_of(row: &PgRow) -> Result<Closing> {
    let signer = row
        .get::<Option<Vec<u8>>, _>(2)
        .map(|cert| decode::<Certificate>(&cert))
        .transpose()?;

    Ok(Closing {
        signer,
        heads: row.get(0),
        proof: row.get(1),
    })
}

pub async fn closings(
    State(relay): State<App>,
    headers: HeaderMap,
    Path(space): Path<Uuid>,
) -> Result<Json<Vec<Closing>>> {
    let (account, _) = request_owner(&relay, &headers).await?;

    require_member(&relay, account, space).await?;
    let mut conn = relay.pool.acquire().await?;

    Ok(Json(space_lists(&mut conn, space).await?))
}

fn ordered_heads(heads: &[u8]) -> Result<Vec<ChainHead>> {
    let listed = decode_attachment::<Vec<ChainHead>>(heads)?;

    if !listed.windows(2).all(|pair| pair[0] < pair[1]) {
        return Err(bad());
    }

    Ok(listed)
}

fn check_shared_heads(heads: &[u8]) -> Result<()> {
    if heads.len() > MAX_SHARED_BYTES {
        return Err(bad());
    }

    ordered_heads(heads)?;

    Ok(())
}

fn fits_budget(stored: i64, added: usize) -> bool {
    usize::try_from(stored).is_ok_and(|stored| stored.saturating_add(added) <= MAX_SHARED_BYTES)
}

const SHARED_ELSEWHERE: &str =
    "SELECT COALESCE(SUM(length(heads)),0) FROM closings WHERE signer=$1 AND space<>$2";

async fn shared_elsewhere(tx: &mut PgConnection, device: Uuid, space: Uuid) -> Result<i64> {
    Ok(query(SHARED_ELSEWHERE)
        .bind(device)
        .bind(space)
        .fetch_one(&mut *tx)
        .await?
        .get(0))
}

async fn store_shared(
    relay: &Shared,
    account: Uuid,
    device: Uuid,
    space: Uuid,
    closing: &DeviceClosing,
) -> Result<()> {
    let mut tx = relay.pool.begin().await?;

    query("SELECT id FROM accounts WHERE id=$1 FOR UPDATE")
        .bind(account)
        .fetch_one(&mut *tx)
        .await?;
    require_active_device(&mut tx, account, device).await?;
    let stored = shared_elsewhere(&mut tx, device, space).await?;

    if !fits_budget(stored, closing.heads.len()) {
        return Err(bad());
    }

    query(STORE_CLOSING)
        .bind(space)
        .bind(device)
        .bind(&closing.heads)
        .bind(&closing.proof)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;

    Ok(())
}

pub async fn share_closing(
    State(relay): State<App>,
    Path(space): Path<Uuid>,
    request: Request,
) -> Result<StatusCode> {
    let (account, device) = request_owner(&relay, request.headers()).await?;

    require_member(&relay, account, space).await?;
    let input: DeviceClosing = json_body(request).await?;

    check_shared_heads(&input.heads)?;
    let message = closing_message(account, space, &c::digest(&input.heads))?;

    device_signed(&relay, account, device, &message, &input.proof).await?;
    store_shared(&relay, account, device, space, &input).await?;

    Ok(StatusCode::NO_CONTENT)
}

async fn close_space(
    tx: &mut PgConnection,
    account: Uuid,
    identity: &[u8; 32],
    closing: &ClosingProof,
) -> Result<()> {
    let mark: i64 = query("SELECT mark FROM workspaces WHERE id=$1 AND owner=$2 FOR UPDATE")
        .bind(closing.space)
        .bind(account)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(bad)?
        .get(0);

    if mark != closing.mark {
        return Err(Fault(StatusCode::PRECONDITION_FAILED));
    }

    ordered_heads(&closing.heads)?;
    let message = closing_message(account, closing.space, &c::digest(&closing.heads))?;

    verify_signature(identity, &message, &closing.proof)?;
    query("DELETE FROM closings WHERE space=$1")
        .bind(closing.space)
        .execute(&mut *tx)
        .await?;
    query(STORE_CLOSING)
        .bind(closing.space)
        .bind(ROTATION_SIGNER)
        .bind(&closing.heads)
        .bind(&closing.proof)
        .execute(&mut *tx)
        .await?;

    Ok(())
}

pub(crate) async fn close_spaces(
    tx: &mut PgConnection,
    account: Uuid,
    identity: &[u8; 32],
    closings: &[ClosingProof],
) -> Result<()> {
    if !closings
        .windows(2)
        .all(|pair| pair[0].space < pair[1].space)
    {
        return Err(bad());
    }

    for closing in closings {
        close_space(tx, account, identity, closing).await?;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_relay::{TEST_BLOB_LIMIT, TEST_QUOTA, start};

    #[tokio::test]
    #[ignore = "uses a disposable PostgreSQL; set TEST_DATABASE_URL"]
    async fn a_closing_list_is_only_read_from_a_signed_in_member() {
        let relay = start(TEST_QUOTA, TEST_BLOB_LIMIT).await;
        let (owner, stranger) = (relay.member().await, relay.member().await);
        let path = format!("/v1/spaces/{}/closing", relay.own_space(&owner).await);
        let unreadable = b"no closing list";
        let signed_out = kladde_protocol::compat::client_headers().to_vec();
        let reply = |headers: Vec<_>| {
            let (relay, path) = (&relay, &path);

            async move { relay.call("PUT", path, &headers, unreadable).await.status }
        };

        assert_eq!(reply(signed_out).await, 401);
        assert_eq!(reply(stranger.headers()).await, 401);
        assert_eq!(reply(owner.headers()).await, 415);
        relay.finish().await;
    }

    fn head(counter: u64) -> ChainHead {
        (Uuid::nil(), Uuid::nil(), counter, [0; 32])
    }

    fn listed(heads: &[ChainHead]) -> Vec<u8> {
        encode(&heads).unwrap()
    }

    fn twice_the_budget() -> Vec<u8> {
        let per_head = listed(&[head(1)]).len();

        listed(
            &(1..)
                .take(2 * MAX_SHARED_BYTES / per_head)
                .map(head)
                .collect::<Vec<_>>(),
        )
    }

    fn refused<T>(checked: Result<T>) -> bool {
        checked.is_err_and(|fault| fault.0 == StatusCode::BAD_REQUEST)
    }

    #[test]
    fn a_closing_list_names_each_head_once_and_in_order() {
        assert!(ordered_heads(&listed(&[])).is_ok());
        assert!(ordered_heads(&listed(&[head(1), head(2)])).is_ok());
        assert!(refused(ordered_heads(&listed(&[head(2), head(1)]))));
        assert!(refused(ordered_heads(&listed(&[head(1), head(1)]))));
        assert!(refused(check_shared_heads(&listed(&[head(1), head(1)]))));
    }

    #[test]
    fn a_shared_list_never_holds_more_than_the_budget() {
        assert!(check_shared_heads(&listed(&[head(1), head(2)])).is_ok());
        assert!(refused(check_shared_heads(&vec![0; MAX_SHARED_BYTES + 1])));
        assert!(refused(check_shared_heads(&twice_the_budget())));
    }

    #[test]
    fn a_device_shares_one_budget_across_its_notebooks() {
        assert!(fits_budget(0, MAX_SHARED_BYTES));
        assert!(fits_budget(1, MAX_SHARED_BYTES - 1));
        assert!(!fits_budget(1, MAX_SHARED_BYTES));
        assert!(!fits_budget(-1, 0));
    }

    #[test]
    fn a_rotation_list_may_merge_more_heads_than_one_device_may_share() {
        assert!(ordered_heads(&twice_the_budget()).is_ok());
    }

    #[test]
    fn a_closing_list_holds_chain_heads_and_nothing_else() {
        let mut trailing = listed(&[head(1)]);

        trailing.push(0);

        assert!(refused(ordered_heads(&[])));
        assert!(refused(ordered_heads(b"not a list of heads")));
        assert!(refused(ordered_heads(&trailing)));
    }
}
