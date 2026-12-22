use super::deletions::push_deletions;
use super::{Local, local_error};
use crate::{Error, account::Access};

use ed25519_dalek::{Signature, SigningKey, Verifier};
use kladde_crypto as c;
use kladde_protocol::account::{Erasures, erase_blob_message};
use kladde_store::{DRIVE, FILE, KEPT, Note, PRUNE_GRACE_SECONDS, PruneRun, Store};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use uuid::Uuid;
use yrs::{Any, Doc, Map, ReadTxn, StateVector, Transact};

const NOW: i64 = 1_700_000_000;
const OLD_MS: f64 = 1_600_000_000_000.0;
const HASH: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
const NO_CONTENT: &[u8] =
    b"HTTP/1.1 204 No Content\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";

struct Device(Mutex<Store>);

impl Local for Device {
    fn with<T>(
        &self,
        work: impl FnOnce(&mut Store) -> Result<T, kladde_store::Error>,
    ) -> Result<T, Error> {
        let mut store = self.0.lock().map_err(|_| Error::Storage)?;

        work(&mut store).map_err(local_error)
    }
}

type Seen = Arc<Mutex<Vec<(String, Vec<u8>)>>>;

fn header_of(head: &str, name: &str) -> String {
    head.lines()
        .find_map(|line| {
            let (key, value) = line.split_once(':')?;

            key.eq_ignore_ascii_case(name)
                .then(|| value.trim().to_string())
        })
        .unwrap_or_default()
}

async fn answer(mut stream: tokio::net::TcpStream, seen: Seen) {
    let mut head = Vec::new();
    let mut byte = [0; 1];

    while !head.ends_with(b"\r\n\r\n") && stream.read(&mut byte).await.unwrap_or(0) == 1 {
        head.push(byte[0]);
    }

    let head = String::from_utf8_lossy(&head).to_string();
    let request = head.lines().next().unwrap_or_default().to_string();
    let mut body = vec![0; header_of(&head, "content-length").parse().unwrap_or(0)];

    stream.read_exact(&mut body).await.unwrap();
    seen.lock().unwrap().push((request, body));
    let _ = stream.write_all(NO_CONTENT).await;
}

async fn mock_relay() -> (String, Seen) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}/", listener.local_addr().unwrap());
    let seen: Seen = Arc::default();
    let recorded = seen.clone();

    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            tokio::spawn(answer(stream, recorded.clone()));
        }
    });

    (origin, seen)
}

fn access(origin: String, space: Uuid) -> Access {
    let identity = SigningKey::from_bytes(&[3; 32]);
    let keys = crate::account::extend_keyset(&[], &identity.verifying_key().to_bytes()).unwrap();
    let device = SigningKey::from_bytes(&[5; 32]);
    let account = Uuid::new_v4();
    let cert = c::certify(
        &identity,
        account,
        Uuid::new_v4(),
        device.verifying_key().to_bytes(),
    )
    .unwrap();
    let mut access = Access {
        origin,
        username: String::new(),
        token: "token".into(),
        account,
        space,
        master: [1; 32],
        workspace: vec![],
        identity: identity.verifying_key().to_bytes(),
        device_key: device.to_bytes(),
        cert,
    };

    access.use_keyset(&keys).unwrap();

    access
}

fn state(doc: &Doc) -> Vec<u8> {
    doc.transact()
        .encode_state_as_update_v1(&StateVector::default())
}

fn revision(base: Option<Uuid>, at: f64, part: Uuid) -> Any {
    Any::from(HashMap::from([
        ("name".to_string(), Any::from("Bericht.pdf")),
        ("type".to_string(), Any::from("application/pdf")),
        ("size".to_string(), Any::from(1.0)),
        (
            "parts".to_string(),
            Any::from(vec![Any::from(part.to_string())]),
        ),
        ("sha256".to_string(), Any::from(vec![Any::from(HASH)])),
        (
            "base".to_string(),
            base.map_or(Any::Null, |id| Any::from(id.to_string())),
        ),
        ("at".to_string(), Any::from(at)),
        ("modified".to_string(), Any::from(at)),
    ]))
}

fn note(space: Uuid, id: Uuid, kind: &str, data: Vec<u8>) -> Note {
    Note {
        id,
        space,
        kind: kind.into(),
        title: kind.into(),
        body: String::new(),
        parent: None,
        archived: false,
        props: "{}".into(),
        links: vec![],
        data,
        rev: 0,
    }
}

fn root_keeping_nothing() -> Vec<u8> {
    let doc = Doc::new();
    let settings = doc.get_or_insert_map("settings");
    let off = Any::from(HashMap::from([
        ("days".to_string(), Any::from(0_i64)),
        ("max".to_string(), Any::from(5_i64)),
    ]));

    settings.insert(&mut doc.transact_mut(), "retention", off);

    state(&doc)
}

fn file_with_history(parts: [Uuid; 3]) -> Vec<u8> {
    let doc = Doc::new();
    let files = doc.get_or_insert_map("files");
    let ids: [Uuid; 3] = std::array::from_fn(|_| Uuid::new_v4());
    let mut txn = doc.transact_mut();

    for (index, id) in ids.iter().enumerate() {
        let base = index.checked_sub(1).map(|before| ids[before]);

        files.insert(
            &mut txn,
            id.to_string(),
            revision(base, OLD_MS + index as f64, parts[index]),
        );
    }

    drop(txn);

    state(&doc)
}

fn deletes(seen: &Seen, space: Uuid) -> Vec<(Uuid, String)> {
    let route = format!("POST /v1/spaces/{space}/erasures ");

    seen.lock()
        .unwrap()
        .iter()
        .filter(|(request, _)| request.starts_with(&route))
        .flat_map(|(_, body)| serde_json::from_slice::<Erasures>(body).unwrap().blobs)
        .map(|erasure| (erasure.id, erasure.proof))
        .collect()
}

fn signed(access: &Access, blob: Uuid, proof: &str) -> bool {
    let bytes: Vec<u8> = (0..proof.len())
        .step_by(2)
        .filter_map(|at| u8::from_str_radix(proof.get(at..at + 2)?, 16).ok())
        .collect();
    let Ok(signature) = Signature::from_slice(&bytes) else {
        return false;
    };

    let message = erase_blob_message(access.account, access.space, blob).unwrap();
    let key = SigningKey::from_bytes(&access.device_key).verifying_key();

    key.verify(&message, &signature).is_ok()
}

#[tokio::test]
async fn pruned_parts_are_deleted_at_the_relay_only_after_the_grace_period() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = Store::open(&dir.path().join("notebook.db"), &[9; 32]).unwrap();
    let (space, file) = (Uuid::new_v4(), Uuid::new_v4());
    let parts: [Uuid; 3] = std::array::from_fn(|_| Uuid::new_v4());

    store
        .save(&[note(space, space, DRIVE, root_keeping_nothing())], false)
        .unwrap();
    store
        .save(&[note(space, file, FILE, file_with_history(parts))], false)
        .unwrap();

    let docs = [file];
    let run = PruneRun {
        now: NOW,
        grace: PRUNE_GRACE_SECONDS,
        limits: KEPT,
        docs: &docs,
    };

    store.prune_drive(space, &run).unwrap();

    let local = Device(Mutex::new(store));
    let (origin, seen) = mock_relay().await;
    let access = access(origin, space);
    let client = crate::http().unwrap();
    let erase_at = |now: i64| local.with(|store| store.erase_due(space, now)).unwrap();

    erase_at(NOW + PRUNE_GRACE_SECONDS - 1);
    push_deletions(&local, &client, &access).await.unwrap();
    assert!(deletes(&seen, space).is_empty());

    erase_at(NOW + PRUNE_GRACE_SECONDS);
    push_deletions(&local, &client, &access).await.unwrap();

    let mut deleted = deletes(&seen, space);

    deleted.sort();
    assert_eq!(deleted.len(), 2);
    assert!(
        deleted
            .iter()
            .all(|(blob, proof)| signed(&access, *blob, proof))
    );
    assert!(deleted.iter().all(|(blob, _)| parts[..2].contains(blob)));
    assert!(
        local
            .with(|store| store.erased_files(space))
            .unwrap()
            .is_empty()
    );

    push_deletions(&local, &client, &access).await.unwrap();
    assert_eq!(deletes(&seen, space).len(), 2);
}
