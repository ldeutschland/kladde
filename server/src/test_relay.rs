use crate::{
    App, Shared, blobs::storage::Volume, router, sync_socket::HISTORY_BUDGET_KIB,
    throttle::Throttle,
};

use ed25519_dalek::{Signer, SigningKey};
use kladde_crypto::opaque::{ServerSetup, Suite};
use kladde_protocol::account::{AccountBundle, PROOF_HEADER};
use rand::{RngCore, rngs::OsRng};
use sha2::{Digest, Sha256};
use sqlx_core::{query::query, raw_sql::raw_sql, row::Row, sql_str::AssertSqlSafe};
use sqlx_postgres::{PgConnectOptions, PgPool, PgPoolOptions};
use std::{
    future::Future,
    net::SocketAddr,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Duration,
};

use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
};

use uuid::Uuid;

pub(crate) const TEST_QUOTA: i64 = 8 * 1024 * 1024;
pub(crate) const TEST_BLOB_LIMIT: i64 = 1024;
const TEST_CONNECTIONS: u32 = 4;
const BLOCKED_CHECKS: usize = 100;
const BLOCKED_PAUSE: Duration = Duration::from_millis(10);

pub(crate) struct Relay {
    pub app: App,
    address: SocketAddr,
    blob_dir: tempfile::TempDir,
    admin: PgConnectOptions,
    database: String,
}

pub(crate) struct Member {
    pub account: Uuid,
    pub device: Uuid,
    pub identity: SigningKey,
    bearer: String,
    signer: SigningKey,
}

pub(crate) struct Reply {
    pub status: u16,
    head: String,
    pub body: Vec<u8>,
}

impl Reply {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.head.lines().skip(1).find_map(|line| {
            let (key, value) = line.split_once(':')?;

            key.eq_ignore_ascii_case(name).then(|| value.trim())
        })
    }

    pub fn json<T: serde::de::DeserializeOwned>(&self) -> T {
        serde_json::from_slice(&self.body).unwrap()
    }
}

impl Member {
    pub fn headers(&self) -> Vec<(&'static str, String)> {
        let mut headers = vec![self.authorization()];

        headers.extend(kladde_protocol::compat::client_headers());

        headers
    }

    pub fn authorization(&self) -> (&'static str, String) {
        ("authorization", format!("Bearer {}", self.bearer))
    }

    pub fn signed(&self, message: &[u8]) -> (&'static str, String) {
        (
            PROOF_HEADER,
            hex::encode(self.signer.sign(message).to_bytes()),
        )
    }
}

fn admin_options() -> PgConnectOptions {
    std::env::var("TEST_DATABASE_URL")
        .expect("TEST_DATABASE_URL names a disposable PostgreSQL database")
        .parse()
        .unwrap()
}

async fn administer(admin: &PgConnectOptions, statement: &str) {
    let pool = PgPoolOptions::new()
        .max_connections(1)
        .connect_with(admin.clone())
        .await
        .unwrap();

    raw_sql(AssertSqlSafe(statement))
        .execute(&pool)
        .await
        .unwrap();
    pool.close().await;
}

async fn fresh_pool(admin: &PgConnectOptions, database: &str) -> PgPool {
    administer(admin, &format!("CREATE DATABASE {database}")).await;
    let pool = PgPoolOptions::new()
        .max_connections(TEST_CONNECTIONS)
        .connect_with(admin.clone().database(database))
        .await
        .unwrap();

    apply_schema(&pool).await;

    pool
}

pub(crate) async fn apply_schema(pool: &PgPool) {
    raw_sql(include_str!("schema.sql"))
        .execute(pool)
        .await
        .unwrap();
}

fn shared(
    pool: PgPool,
    blobs: PathBuf,
    quota: i64,
    max_blobs: i64,
    clients: Option<Throttle>,
) -> App {
    Arc::new(Shared {
        pool,
        setup: ServerSetup::<Suite>::new(&mut OsRng),
        challenges: Mutex::default(),
        sign_ins: crate::sign_ins::SignIns::new(),
        clients,
        sockets: Mutex::default(),
        uploads: Mutex::default(),
        downloads: Mutex::default(),
        blobs: Volume(blobs),
        decoys: kladde_crypto::derive(&[7; 32], &[], b"kladde/test/decoys").unwrap(),
        watchers: Mutex::default(),
        history: tokio::sync::Semaphore::new(HISTORY_BUDGET_KIB),
        quota,
        max_blobs,
        registration: false,
        counts: crate::reports::Counts::default(),
        pauses: crate::write_pause::WritePauses::default(),
        closing: tokio::sync::watch::Sender::new(false),
    })
}

pub(crate) async fn start(quota: i64, max_blobs: i64) -> Relay {
    started(quota, max_blobs, None).await
}

pub(crate) async fn start_behind_proxy() -> Relay {
    started(TEST_QUOTA, TEST_BLOB_LIMIT, Some(Throttle::clients())).await
}

async fn started(quota: i64, max_blobs: i64, clients: Option<Throttle>) -> Relay {
    let admin = admin_options();
    let database = format!("kladde_test_{}", Uuid::new_v4().simple());
    let pool = fresh_pool(&admin, &database).await;
    let blob_dir = tempfile::tempdir().unwrap();
    let app = shared(
        pool,
        blob_dir.path().to_path_buf(),
        quota,
        max_blobs,
        clients,
    );
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let served = router(app.clone());

    tokio::spawn(async move { axum::serve(listener, served).await });

    Relay {
        app,
        address,
        blob_dir,
        admin,
        database,
    }
}

impl Relay {
    pub async fn finish(self) {
        self.app.pool.close().await;
        administer(
            &self.admin,
            &format!("DROP DATABASE {} WITH (FORCE)", self.database),
        )
        .await;
    }

    pub fn stored_file(&self, owner: Uuid, id: Uuid) -> PathBuf {
        self.blob_dir
            .path()
            .join(owner.to_string())
            .join(format!("{:02x}", id.as_bytes()[0]))
            .join(id.to_string())
    }

    pub async fn counters(&self, account: Uuid) -> (i64, i64) {
        let row = query("SELECT used,blobs FROM accounts WHERE id=$1")
            .bind(account)
            .fetch_one(&self.app.pool)
            .await
            .unwrap();

        (row.get(0), row.get(1))
    }

    pub async fn member(&self) -> Member {
        let identity = SigningKey::generate(&mut OsRng);
        let signer = SigningKey::generate(&mut OsRng);
        let (account, device) = (Uuid::new_v4(), Uuid::new_v4());
        let public = signer.verifying_key().to_bytes();
        let cert = kladde_crypto::certify(&identity, account, device, public).unwrap();
        let mut token = [0u8; 32];

        OsRng.fill_bytes(&mut token);
        let bearer = hex::encode(token);

        query("INSERT INTO accounts(id,username,record,identity,recovery) VALUES($1,$2,$3,$4,$5)")
            .bind(account)
            .bind(account.simple().to_string())
            .bind([0u8].as_slice())
            .bind(identity.verifying_key().to_bytes().as_slice())
            .bind([0u8].as_slice())
            .execute(&self.app.pool)
            .await
            .unwrap();
        query("INSERT INTO devices(id,account,cert) VALUES($1,$2,$3)")
            .bind(device)
            .bind(account)
            .bind(kladde_protocol::encode(&cert).unwrap())
            .execute(&self.app.pool)
            .await
            .unwrap();
        query("INSERT INTO sessions(token,account,device,expires) VALUES($1,$2,$3,now()+interval '1 hour')")
            .bind(Sha256::digest(bearer.as_bytes()).as_slice())
            .bind(account)
            .bind(device)
            .execute(&self.app.pool)
            .await
            .unwrap();

        Member {
            account,
            device,
            identity,
            bearer,
            signer,
        }
    }

    pub async fn own_space(&self, owner: &Member) -> Uuid {
        let space = Uuid::new_v4();

        query("INSERT INTO workspaces(id,owner) VALUES($1,$2)")
            .bind(space)
            .bind(owner.account)
            .execute(&self.app.pool)
            .await
            .unwrap();
        self.join(space, owner).await;

        space
    }

    pub async fn join(&self, space: Uuid, member: &Member) {
        query("INSERT INTO memberships(space,account) VALUES($1,$2)")
            .bind(space)
            .bind(member.account)
            .execute(&self.app.pool)
            .await
            .unwrap();
    }

    pub async fn open_account(&self, owner: &Member, recovery_public: [u8; 32]) -> AccountBundle {
        let bundle = AccountBundle {
            version: 1,
            ksf: 1,
            account: owner.account,
            space: self.own_space(owner).await,
            identity: owner.identity.verifying_key().to_bytes(),
            recovery_public,
            keys: vec![1; 64],
        };

        query("INSERT INTO key_blobs(account,bundle) VALUES($1,$2)")
            .bind(owner.account)
            .bind(kladde_protocol::encode(&bundle).unwrap())
            .execute(&self.app.pool)
            .await
            .unwrap();

        bundle
    }

    async fn until_a_request_waits(&self) {
        for _ in 0..BLOCKED_CHECKS {
            let waiting = query("SELECT 1 FROM pg_stat_activity WHERE datname=current_database() AND wait_event_type='Lock'")
                .fetch_optional(&self.app.pool)
                .await
                .unwrap();

            if waiting.is_some() {
                return;
            }

            tokio::time::sleep(BLOCKED_PAUSE).await;
        }
    }

    pub async fn changed_during<T>(&self, change: &str, request: impl Future<Output = T>) -> T {
        let mut tx = self.app.pool.begin().await.unwrap();

        raw_sql(AssertSqlSafe(change))
            .execute(&mut *tx)
            .await
            .unwrap();
        let commit = async {
            self.until_a_request_waits().await;
            tx.commit().await.unwrap();
        };

        tokio::join!(request, commit).0
    }

    pub async fn synced_during<T>(&self, member: &Member, request: impl Future<Output = T>) -> T {
        let mut tx = self.app.pool.begin().await.unwrap();

        query("UPDATE workspaces SET mark=mark+1 WHERE owner=$1")
            .bind(member.account)
            .execute(&mut *tx)
            .await
            .unwrap();
        let sync = async {
            self.until_a_request_waits().await;
            query("UPDATE accounts SET used=used WHERE id=$1")
                .bind(member.account)
                .execute(&mut *tx)
                .await
                .unwrap();
            tx.commit().await.unwrap();
        };

        tokio::join!(request, sync).0
    }

    pub async fn signed_out_during<T>(
        &self,
        member: &Member,
        request: impl Future<Output = T>,
    ) -> T {
        let account = member.account;
        let change = format!(
            "UPDATE accounts SET used=used WHERE id='{account}';UPDATE workspaces SET mark=mark WHERE owner='{account}';UPDATE devices SET revoked=true WHERE account='{account}'"
        );

        self.changed_during(&change, request).await
    }

    pub async fn call(
        &self,
        method: &str,
        path: &str,
        headers: &[(&str, String)],
        body: &[u8],
    ) -> Reply {
        let mut request = format!(
            "{method} {path} HTTP/1.1\r\nhost: relay\r\nconnection: close\r\ncontent-length: {}\r\n",
            body.len()
        );

        for (name, value) in headers {
            request.push_str(&format!("{name}: {value}\r\n"));
        }

        request.push_str("\r\n");
        let mut stream = TcpStream::connect(self.address).await.unwrap();

        stream
            .write_all(&[request.as_bytes(), body].concat())
            .await
            .unwrap();
        let mut answer = Vec::new();

        stream.read_to_end(&mut answer).await.unwrap();

        parsed_reply(&answer)
    }

    pub async fn upload(&self, member: &Member, space: Uuid, id: Uuid, bytes: &[u8]) -> u16 {
        let path = format!("/v1/spaces/{space}/blobs/{id}");

        self.call("PUT", &path, &member.headers(), bytes)
            .await
            .status
    }
}

fn parsed_reply(answer: &[u8]) -> Reply {
    let split = answer
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .unwrap();
    let head = String::from_utf8(answer[..split].to_vec()).unwrap();
    let status = head
        .split_whitespace()
        .nth(1)
        .and_then(|code| code.parse().ok())
        .unwrap();

    Reply {
        status,
        head,
        body: answer[split + 4..].to_vec(),
    }
}
