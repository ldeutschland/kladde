use super::Scope;
use super::account_zone::{account_record, devices, recent_formats, removals, spaces};
use super::blobs::{blob_page, get_blob, stored_bytes};
use super::closings::closings;
use super::db::{CloudDb, Modify, Record};
use super::fake::{FakeCloudDb, MemoryMemo};
use super::history::{Planned, page, plan};
use super::names::{
    self, ACCOUNT, ACCOUNT_RECORD, ACCOUNT_ZONE, AUTHOR, BASE, BLOB, BUNDLE, CERT, CLOSING, COST,
    COUNT, COUNTER, DEVICE, DIGEST, ENVELOPE, ENVELOPE_FILE, FILE, FORMAT, HEAD, HEADS, HEADS_FILE,
    KEYS, Name, PROOF, REMOVAL, RETIRED, REVOKED, SALT, SEEN, SEQ, SIZE, SNAPSHOT, SPACE,
    TOMBSTONE, UPDATE, named_id,
};

use super::shared::Shared;

use super::remote::CloudRemote;
use super::state::space_state;
use std::path::Path;
use uuid::Uuid;

pub const KINDS: [&str; 10] = [
    HEAD, UPDATE, COUNTER, TOMBSTONE, CLOSING, BLOB, DEVICE, SPACE, REMOVAL, ACCOUNT,
];

pub const FIELDS: [&str; 22] = [
    SEQ,
    BASE,
    SNAPSHOT,
    AUTHOR,
    COUNT,
    DIGEST,
    ENVELOPE,
    ENVELOPE_FILE,
    PROOF,
    HEADS,
    HEADS_FILE,
    SIZE,
    FILE,
    CERT,
    FORMAT,
    SEEN,
    REVOKED,
    KEYS,
    BUNDLE,
    SALT,
    COST,
    RETIRED,
];

pub const SCOPE: Scope = Scope {
    account: Uuid::from_u128(0xacc0),
    space: Uuid::from_u128(0x5ace),
    device: Uuid::from_u128(0xde71),
};

pub const IDENTITY: [u8; 32] = [7; 32];

const READ_DOCS: usize = 8;

const READ_LIMIT: usize = 1 << 20;

const READ_PAGES: usize = 64;

#[derive(Clone, Copy, Debug)]
pub enum Zone {
    Account,
    Space,
    Parts,
}

#[derive(Debug)]
pub enum Named {
    Head(Uuid),
    Update(Uuid, i64),
    Counter(Uuid, Uuid, u64),
    Tombstone(Uuid),
    Closing(Uuid),
    Rotation,
    Blob(Uuid),
    Device(Uuid),
    Space(Uuid),
    Removal(Uuid),
    Account,
    Raw(String),
}

pub fn name_of(named: Named) -> String {
    match named {
        Named::Head(doc) => names::head(doc),
        Named::Update(doc, seq) => names::update(doc, seq),
        Named::Counter(doc, device, counter) => names::counter(doc, device, counter),
        Named::Tombstone(doc) => names::tombstone(doc),
        Named::Closing(signer) => names::closing(signer),
        Named::Rotation => names::rotation_closing(&IDENTITY),
        Named::Blob(id) => names::blob(id),
        Named::Device(id) => names::device(id),
        Named::Space(id) => names::space(id),
        Named::Removal(id) => names::removal(id),
        Named::Account => ACCOUNT_RECORD.into(),
        Named::Raw(name) => name,
    }
}

fn zone_name(zone: Zone) -> String {
    match zone {
        Zone::Account => ACCOUNT_ZONE.into(),
        Zone::Space => SCOPE.zone(),
        Zone::Parts => SCOPE.parts(),
    }
}

pub fn read_stored(folder: &Path, stored: Vec<(Zone, Record)>) {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .expect("a runtime for the fuzz input");

    runtime.block_on(read_all(folder, stored));
}

async fn stored_in(folder: &Path, stored: Vec<(Zone, Record)>) -> FakeCloudDb {
    let db = FakeCloudDb::new(&folder.join("cloud"));

    for zone in [Zone::Account, Zone::Space, Zone::Parts] {
        let _ = db.create_zone(&zone_name(zone)).await;
    }

    for (zone, record) in stored {
        let modify = Modify {
            zone: zone_name(zone),
            save: vec![record],
            overwrite: true,
            ..Modify::default()
        };

        let _ = db.modify(modify).await;
    }

    db
}

fn read_docs(stored: &[(Zone, Record)]) -> Vec<(Uuid, i64)> {
    stored
        .iter()
        .filter_map(|(zone, record)| match (zone, Name::parse(&record.name)) {
            (Zone::Space, Name::Head(doc)) => Some((doc, 0)),
            _ => None,
        })
        .take(READ_DOCS)
        .collect()
}

fn read_blobs(stored: &[(Zone, Record)]) -> Vec<Uuid> {
    stored
        .iter()
        .filter_map(|(zone, record)| match zone {
            Zone::Parts => named_id(&record.name, "b."),
            _ => None,
        })
        .take(READ_DOCS)
        .collect()
}

async fn read_history(shared: &Shared<FakeCloudDb>, docs: &[(Uuid, i64)]) {
    let Ok(planned) = plan(shared, &SCOPE, docs).await else {
        return;
    };

    for planned in planned {
        let Planned::Read(mut reading) = planned else {
            return;
        };

        for _ in 0..READ_PAGES {
            match page(shared, &SCOPE, &mut reading).await {
                Ok(page) if !page.done => {}
                _ => break,
            }
        }
    }
}

async fn read_all(folder: &Path, stored: Vec<(Zone, Record)>) {
    let docs = read_docs(&stored);
    let blobs = read_blobs(&stored);
    let db = stored_in(folder, stored).await;
    let remote = CloudRemote::new(db, MemoryMemo::default(), folder.join("out"));
    let shared = remote.shared();

    if let Ok(state) = space_state(shared, &SCOPE, 0).await {
        assert!(state.docs.iter().all(|(_, seq)| *seq >= 0));
        let _ = space_state(shared, &SCOPE, state.mark.unwrap_or(0)).await;
    }

    read_history(shared, &docs).await;
    let _ = closings(shared, &SCOPE, &IDENTITY).await;
    let _ = devices(shared).await;
    let _ = spaces(shared).await;
    let _ = removals(shared).await;
    let _ = recent_formats(shared).await;
    let _ = account_record(shared).await;
    let _ = blob_page(shared, &SCOPE, None).await;
    let _ = stored_bytes(shared, &SCOPE).await;

    for blob in blobs {
        let _ = get_blob(shared, &SCOPE, blob, READ_LIMIT, None).await;
    }
}
