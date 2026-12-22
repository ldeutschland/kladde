mod auth;
mod blobs;
mod closings;
mod compat;
mod erasures;
mod reports;
mod sign_ins;
mod space_documents;
mod sync_socket;
mod throttle;
mod usage;
mod write_pause;

#[cfg(test)]
mod test_relay;

#[cfg(feature = "fuzzing")]
pub mod fuzzing;

use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, FromRequest, Request, State},
    http::{HeaderMap, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
    routing::{delete, get, post, put},
};

use blobs::{
    storage::{BlobStorage, Volume},
    transfers::{TRANSFER_IDLE, paced, transfer_deadline},
};

use kladde_crypto::opaque::{ServerSetup, Suite};
use kladde_protocol::account::MAX_SHARED_BYTES;
use rand::rngs::OsRng;
use serde::de::DeserializeOwned;
use sha2::{Digest, Sha256};
use sqlx_core::{
    error::{Error as DatabaseFault, ErrorKind},
    query::query,
    row::Row,
};

use sqlx_postgres::{PgPool, PgPoolOptions};
use std::{
    collections::HashMap,
    future::Future,
    ops::RangeInclusive,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use tokio::signal::unix::{SignalKind, signal};

use uuid::Uuid;
use zeroize::Zeroizing;

type Result<T> = std::result::Result<T, Fault>;

#[derive(Debug)]
struct Fault(StatusCode);

impl IntoResponse for Fault {
    fn into_response(self) -> Response {
        self.0.into_response()
    }
}

impl From<DatabaseFault> for Fault {
    fn from(error: DatabaseFault) -> Self {
        let refused = match &error {
            DatabaseFault::RowNotFound => true,
            DatabaseFault::Database(cause) => !matches!(cause.kind(), ErrorKind::Other),
            _ => false,
        };

        Fault(if refused {
            StatusCode::CONFLICT
        } else {
            StatusCode::SERVICE_UNAVAILABLE
        })
    }
}

impl From<kladde_protocol::Invalid> for Fault {
    fn from(_: kladde_protocol::Invalid) -> Self {
        bad()
    }
}

fn bad() -> Fault {
    Fault(StatusCode::BAD_REQUEST)
}

fn denied() -> Fault {
    Fault(StatusCode::UNAUTHORIZED)
}

struct Shared {
    pool: PgPool,
    setup: ServerSetup<Suite>,
    challenges: Mutex<HashMap<Uuid, (Instant, auth::challenges::Challenge)>>,
    sign_ins: sign_ins::SignIns,
    clients: Option<throttle::Throttle>,
    sockets: Mutex<HashMap<Uuid, sync_socket::AccountSockets>>,
    uploads: Mutex<HashMap<Uuid, u8>>,
    downloads: Mutex<HashMap<Uuid, u8>>,
    blobs: Volume,
    decoys: kladde_crypto::Key,
    watchers:
        Mutex<HashMap<Uuid, tokio::sync::broadcast::Sender<sync_socket::change_feed::Change>>>,
    history: tokio::sync::Semaphore,
    quota: i64,
    max_blobs: i64,
    registration: bool,
    counts: reports::Counts,
    pauses: write_pause::WritePauses,
    closing: tokio::sync::watch::Sender<bool>,
}

type App = Arc<Shared>;

fn token_hash(headers: &HeaderMap) -> Result<[u8; 32]> {
    let bearer = headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .ok_or_else(denied)?;
    if bearer.len() != 64 || !bearer.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(denied());
    }

    Ok(Sha256::digest(bearer.as_bytes()).into())
}

const UNLIMITED_QUOTA: i64 = i64::MAX;
const ROW_CHARGE: i64 = 256;
const BLOB_CHARGE_FLOOR: i64 = 4096;
const MIN_QUOTA: i64 = 1024 * 1024;
const DEFAULT_BLOB_LIMIT: i64 = 524_288;
const MIN_BLOB_LIMIT: i64 = 1024;
const MAX_BLOB_LIMIT: i64 = 16_777_216;

type Parse = fn(&str) -> std::result::Result<i64, &'static str>;

fn configured(name: &str, unset: i64, parse: Parse) -> std::result::Result<i64, &'static str> {
    match std::env::var(name) {
        Ok(value) => parse(&value),
        Err(std::env::VarError::NotPresent) => Ok(unset),
        Err(std::env::VarError::NotUnicode(value)) => parse(&value.to_string_lossy()),
    }
}

fn account_quota() -> std::result::Result<i64, &'static str> {
    configured("ACCOUNT_QUOTA_BYTES", UNLIMITED_QUOTA, parsed_quota)
}

fn parsed_check_days(value: &str) -> std::result::Result<i64, &'static str> {
    whole_number_in(value, 0..=blobs::scrub::MAX_CHECK_DAYS)
        .ok_or("BLOB_CHECK_DAYS must be a whole number from 0 to 3650")
}

fn blob_check_days() -> std::result::Result<i64, &'static str> {
    configured(
        "BLOB_CHECK_DAYS",
        blobs::scrub::DEFAULT_CHECK_DAYS,
        parsed_check_days,
    )
}

fn account_blob_limit() -> std::result::Result<i64, &'static str> {
    configured("ACCOUNT_MAX_BLOBS", DEFAULT_BLOB_LIMIT, parsed_blob_limit)
}

fn whole_number_in(value: &str, allowed: RangeInclusive<i64>) -> Option<i64> {
    value
        .trim()
        .parse::<i64>()
        .ok()
        .filter(|number| allowed.contains(number))
}

fn switch(name: &str, problem: &'static str) -> std::result::Result<bool, &'static str> {
    match std::env::var(name).as_deref() {
        Err(std::env::VarError::NotPresent) | Ok("0") => Ok(false),
        Ok("1") => Ok(true),
        _ => Err(problem),
    }
}

fn trusts_forwarded_for() -> std::result::Result<bool, &'static str> {
    switch("TRUST_FORWARDED_FOR", "TRUST_FORWARDED_FOR must be 0 or 1")
}

fn opens_registration() -> std::result::Result<bool, &'static str> {
    switch("OPEN_REGISTRATION", "OPEN_REGISTRATION must be 0 or 1")
}

async fn pace_body(request: Request, next: Next) -> Response {
    let deadline = transfer_deadline(MAX_ROTATION_BODY as u64);

    next.run(request.map(|body| paced(body, deadline, TRANSFER_IDLE)))
        .await
}

async fn json_body<T: DeserializeOwned>(request: Request) -> Result<T> {
    let Json(body) = Json::from_request(request, &())
        .await
        .map_err(|refused| Fault(refused.status()))?;

    Ok(body)
}

fn throttled() -> Fault {
    Fault(StatusCode::TOO_MANY_REQUESTS)
}

fn admit_forwarded(clients: Option<&throttle::Throttle>, headers: &HeaderMap) -> Result<()> {
    let Some(clients) = clients else {
        return Ok(());
    };

    let client = throttle::forwarded_client(headers).ok_or_else(bad)?;

    if !clients.allow(&client) {
        return Err(throttled());
    }

    Ok(())
}

fn client_network(relay: &Shared, headers: &HeaderMap) -> Option<String> {
    relay.clients.as_ref()?;

    throttle::forwarded_client(headers)
}

async fn request_owner(relay: &Shared, headers: &HeaderMap) -> Result<(Uuid, Uuid)> {
    let (account, device) = session_owner(relay, &token_hash(headers)?).await?;

    if let Some(network) = client_network(relay, headers) {
        relay.sign_ins.recognize(account, &network);
    }

    Ok((account, device))
}

fn parsed_quota(value: &str) -> std::result::Result<i64, &'static str> {
    whole_number_in(value, MIN_QUOTA..=i64::MAX)
        .ok_or("ACCOUNT_QUOTA_BYTES must be a whole number of at least 1048576")
}

fn parsed_blob_limit(value: &str) -> std::result::Result<i64, &'static str> {
    whole_number_in(value, MIN_BLOB_LIMIT..=MAX_BLOB_LIMIT)
        .ok_or("ACCOUNT_MAX_BLOBS must be a whole number from 1024 to 16777216")
}

async fn session_owner(relay: &Shared, hash: &[u8]) -> Result<(Uuid, Uuid)> {
    let row=query("SELECT s.account,s.device FROM sessions s JOIN devices d ON d.id=s.device WHERE s.token=$1 AND s.expires>now() AND NOT d.revoked").bind(hash).fetch_optional(&relay.pool).await?.ok_or_else(denied)?;

    Ok((row.get(0), row.get(1)))
}

async fn erase_orphaned_blobs(pool: &PgPool, volume: &Volume) -> std::io::Result<()> {
    for account in volume.accounts().await? {
        let known = query("SELECT 1 FROM accounts WHERE id=$1")
            .bind(account)
            .fetch_optional(pool)
            .await
            .map_err(std::io::Error::other)?;
        if known.is_none() {
            volume.erase_account(account).await?;
        }
    }

    Ok(())
}

async fn require_member(relay: &Shared, account: Uuid, space: Uuid) -> Result<()> {
    if query("SELECT 1 FROM memberships WHERE account=$1 AND space=$2")
        .bind(account)
        .bind(space)
        .fetch_optional(&relay.pool)
        .await?
        .is_none()
    {
        return Err(denied());
    }

    Ok(())
}

async fn space_owner(relay: &Shared, space: Uuid) -> Result<Uuid> {
    let row = query("SELECT owner FROM workspaces WHERE id=$1")
        .bind(space)
        .fetch_optional(&relay.pool)
        .await?
        .ok_or_else(denied)?;

    Ok(row.get(0))
}

pub type Startup<T> = std::result::Result<T, Box<dyn std::error::Error>>;

const DEFAULT_LISTEN_ADDR: &str = "127.0.0.1:7341";
const MAX_CONNECTIONS: u32 = 12;
const MAX_REQUEST_BODY: usize = 131072;
const MAX_ROTATION_BODY: usize = 64 * 1024 * 1024;
const JSON_BYTES_PER_BYTE: usize = 4;
const MAX_CLOSING_BODY: usize = JSON_BYTES_PER_BYTE * MAX_SHARED_BYTES + MAX_REQUEST_BODY;
const DRAIN_TIME: Duration = Duration::from_secs(30);
const USAGE: &str =
    "Usage: kladde-server [init-setup <file> | mirror-blobs <from> <to> | check-blobs [repair]]";
const BLOBS_DIFFER: &str = "Stored blobs differ from the database; run check-blobs repair";

fn write_setup_file(path: &str) -> Startup<()> {
    use std::{io::Write, os::unix::fs::OpenOptionsExt};

    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)?;
    file.write_all(&ServerSetup::<Suite>::new(&mut OsRng).serialize())?;
    file.sync_all()?;

    Ok(())
}

async fn open_database() -> Startup<PgPool> {
    let pool = PgPoolOptions::new()
        .max_connections(MAX_CONNECTIONS)
        .connect(&std::env::var("DATABASE_URL")?)
        .await
        .map_err(|_| "PostgreSQL unavailable")?;
    sqlx_core::raw_sql::raw_sql(include_str!("schema.sql"))
        .execute(&pool)
        .await?;

    Ok(pool)
}

async fn open_blob_volume(pool: &PgPool) -> Startup<Volume> {
    let blobs = PathBuf::from(std::env::var("BLOB_DIR")?);

    std::fs::create_dir_all(&blobs)?;
    let blobs = Volume(blobs);

    erase_orphaned_blobs(pool, &blobs).await?;
    blobs.erase_unfinished().await?;
    blobs.shelve_loose_blobs().await?;

    Ok(blobs)
}

async fn shared_state() -> Startup<App> {
    let quota = account_quota()?;
    let max_blobs = account_blob_limit()?;
    let forwarded = trusts_forwarded_for()?;
    let registration = opens_registration()?;
    let pool = open_database().await?;
    let bytes = Zeroizing::new(std::fs::read(std::env::var("OPAQUE_SETUP_FILE")?)?);
    let setup = ServerSetup::<Suite>::deserialize(&bytes).map_err(|_| "Invalid OPAQUE setup")?;
    let decoys = kladde_crypto::derive(&bytes, &[], auth::recovery::DECOY_SEED)?;
    let blobs = open_blob_volume(&pool).await?;

    Ok(Arc::new(Shared {
        pool,
        setup,
        blobs,
        challenges: Mutex::default(),
        sign_ins: sign_ins::SignIns::new(),
        clients: forwarded.then(throttle::Throttle::clients),
        sockets: Mutex::default(),
        uploads: Mutex::default(),
        downloads: Mutex::default(),
        decoys,
        watchers: Mutex::default(),
        history: tokio::sync::Semaphore::new(sync_socket::HISTORY_BUDGET_KIB),
        quota,
        max_blobs,
        registration,
        counts: reports::Counts::default(),
        pauses: write_pause::WritePauses::default(),
        closing: tokio::sync::watch::Sender::new(false),
    }))
}

fn account_routes() -> Router<App> {
    Router::new()
        .route(
            "/v1/register/start",
            post(auth::registration::register_start),
        )
        .route(
            "/v1/register/finish",
            post(auth::registration::register_finish),
        )
        .route("/v1/login/start", post(auth::login::login_start))
        .route("/v1/login/finish", post(auth::login::login_finish))
        .route("/v1/enroll", post(auth::login::enroll))
        .route("/v1/session/start", post(auth::sessions::renew_start))
        .route("/v1/session/renew", post(auth::sessions::renew_finish))
        .route("/v1/session", delete(auth::sessions::logout))
        .route("/v1/recovery/start", post(auth::recovery::recovery_start))
        .route("/v1/recovery/keys", post(auth::recovery::recovery_keys))
        .route(
            "/v1/recovery/finish",
            post(auth::recovery::recovery_finish).layer(DefaultBodyLimit::max(MAX_ROTATION_BODY)),
        )
        .route(
            "/v1/workspaces",
            get(auth::account::list_spaces).post(auth::account::add_space),
        )
        .route(
            "/v1/workspaces/{space}",
            delete(auth::account::remove_space),
        )
        .route("/v1/devices", get(auth::account::devices))
        .route("/v1/devices/formats", get(compat::device_formats))
        .route("/v1/usage", get(usage::usage))
        .route("/v1/account", delete(auth::account::erase))
}

fn sync_routes() -> Router<App> {
    Router::new()
        .route("/v1/sync", get(sync_socket::socket))
        .route("/v1/spaces/{space}/docs", get(space_documents::documents))
        .route(
            "/v1/spaces/{space}/state",
            get(space_documents::space_state),
        )
        .route(
            "/v1/spaces/{space}/docs/{id}",
            delete(space_documents::purge),
        )
        .route("/v1/spaces/{space}/discard", post(space_documents::discard))
        .route("/v1/spaces/{space}/erasures", post(erasures::erase_many))
        .route("/v1/spaces/{space}/blobs", get(blobs::list_blobs))
        .route("/v1/spaces/{space}/closings", get(closings::closings))
        .route(
            "/v1/spaces/{space}/closing",
            put(closings::share_closing).layer(DefaultBodyLimit::max(MAX_CLOSING_BODY)),
        )
}

fn blob_routes() -> Router<App> {
    Router::new().route(
        "/v1/spaces/{space}/blobs/{id}",
        get(blobs::get_blob)
            .head(blobs::head_blob)
            .put(blobs::put_blob)
            .delete(blobs::erase_blob),
    )
}

fn router(app: App) -> Router {
    let open = Router::new()
        .route("/health", get(|| async { StatusCode::NO_CONTENT }))
        .route("/v1/hello", get(compat::hello));
    let api = account_routes()
        .merge(sync_routes())
        .layer(axum::middleware::from_fn(pace_body))
        .merge(blob_routes())
        .layer(DefaultBodyLimit::max(MAX_REQUEST_BODY))
        .layer(axum::middleware::from_fn(compat::admit))
        .layer(axum::middleware::from_fn_with_state(
            app.clone(),
            reports::observe,
        ))
        .with_state(app);

    open.merge(api)
}

fn mirror_blobs(from: &str, to: &str) -> Startup<()> {
    let done = blobs::mirror::mirror(Path::new(from), Path::new(to))?;

    println!("{}", blobs::mirror::mirrored_line(&done));

    Ok(())
}

async fn check_blobs(repair: bool) -> Startup<()> {
    let pool = open_database().await?;
    let volume = Volume(PathBuf::from(std::env::var("BLOB_DIR")?));
    let audit = blobs::audit::check(&pool, &volume, repair).await?;

    println!("{}", blobs::audit::audit_line(&audit, repair));

    if !repair && !audit.clean() {
        return Err(BLOBS_DIFFER.into());
    }

    Ok(())
}

pub async fn run() -> Startup<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();

    match args.as_slice() {
        [] => serve().await,
        ["init-setup", path] => write_setup_file(path),
        ["mirror-blobs", from, to] => mirror_blobs(from, to),
        ["check-blobs"] => check_blobs(false).await,
        ["check-blobs", "repair"] => check_blobs(true).await,
        _ => Err(USAGE.into()),
    }
}

async fn serve() -> Startup<()> {
    let check_days = blob_check_days()?;
    let app = shared_state().await?;
    let addr = std::env::var("LISTEN_ADDR").unwrap_or_else(|_| DEFAULT_LISTEN_ADDR.into());
    let listener = tokio::net::TcpListener::bind(&addr).await?;
    let stop = stop_signal()?;

    eprintln!("{}", reports::started_line(&app, &addr));
    tokio::spawn(reports::report_minutes(app.clone()));

    if check_days > 0 {
        tokio::spawn(blobs::scrub::scrub_until_closing(app.clone(), check_days));
    }

    serve_until(listener, app, stop).await
}

fn stop_signal() -> std::io::Result<impl Future<Output = ()>> {
    let mut terminated = signal(SignalKind::terminate())?;
    let mut interrupted = signal(SignalKind::interrupt())?;

    Ok(async move {
        tokio::select! {
            _ = terminated.recv() => {}
            _ = interrupted.recv() => {}
        }
    })
}

async fn drain_time_over(mut closing: tokio::sync::watch::Receiver<bool>) {
    if closing.changed().await.is_err() {
        return std::future::pending().await;
    }

    tokio::time::sleep(DRAIN_TIME).await
}

async fn serve_until(
    listener: tokio::net::TcpListener,
    app: App,
    stop: impl Future<Output = ()> + Send + 'static,
) -> Startup<()> {
    let relay = app.clone();
    let overdue = drain_time_over(app.closing.subscribe());
    let serving = axum::serve(listener, router(app)).with_graceful_shutdown(async move {
        stop.await;
        eprintln!(
            "stopping, running requests get {} s to finish",
            DRAIN_TIME.as_secs()
        );
        relay.closing.send_replace(true);
    });

    tokio::select! {
        served = async { serving.await } => served?,
        _ = overdue => eprintln!("stopped with requests still running"),
    }

    eprintln!("stopped");

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{MAX_BLOB_LIMIT, MIN_BLOB_LIMIT, MIN_QUOTA, parsed_blob_limit, parsed_quota};
    use crate::test_relay::{TEST_BLOB_LIMIT, TEST_QUOTA, apply_schema, start};
    use sqlx_core::{query::query, raw_sql::raw_sql};
    use uuid::Uuid;

    #[test]
    fn configured_quota_needs_a_whole_number_above_the_minimum() {
        assert_eq!(parsed_quota("8388608"), Ok(8_388_608));
        assert_eq!(parsed_quota(" 1048576\n"), Ok(MIN_QUOTA));
        assert!(parsed_quota("1048575").is_err());
        assert!(parsed_quota("unlimited").is_err());
        assert!(parsed_quota("").is_err());
    }

    #[test]
    fn a_configured_blob_limit_stays_within_its_bounds() {
        assert_eq!(parsed_blob_limit("524288"), Ok(524_288));
        assert_eq!(parsed_blob_limit(" 1024\n"), Ok(MIN_BLOB_LIMIT));
        assert_eq!(parsed_blob_limit("16777216"), Ok(MAX_BLOB_LIMIT));
        assert!(parsed_blob_limit("1023").is_err());
        assert!(parsed_blob_limit("16777217").is_err());
        assert!(parsed_blob_limit("-1").is_err());
        assert!(parsed_blob_limit("lots").is_err());
        assert!(parsed_blob_limit("").is_err());
    }

    #[tokio::test]
    #[ignore = "uses a disposable PostgreSQL; set TEST_DATABASE_URL"]
    async fn the_blob_counter_is_backfilled_once_from_the_stored_blobs() {
        let relay = start(TEST_QUOTA, TEST_BLOB_LIMIT).await;
        let owner = relay.member().await;
        let (first, second) = (relay.own_space(&owner).await, relay.own_space(&owner).await);
        let other = relay.member().await;
        let foreign = relay.own_space(&other).await;

        for space in [first, second, second, foreign] {
            query("INSERT INTO blobs(id,space,size) VALUES($1,$2,4096)")
                .bind(Uuid::new_v4())
                .bind(space)
                .execute(&relay.app.pool)
                .await
                .unwrap();
        }

        raw_sql("ALTER TABLE accounts DROP COLUMN blobs")
            .execute(&relay.app.pool)
            .await
            .unwrap();
        apply_schema(&relay.app.pool).await;
        assert_eq!(relay.counters(owner.account).await.1, 3);
        assert_eq!(relay.counters(other.account).await.1, 1);
        query("UPDATE accounts SET blobs=0 WHERE id=$1")
            .bind(owner.account)
            .execute(&relay.app.pool)
            .await
            .unwrap();
        apply_schema(&relay.app.pool).await;
        assert_eq!(relay.counters(owner.account).await.1, 0);
        relay.finish().await;
    }
}
