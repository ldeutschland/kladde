#![no_main]
use arbitrary::Arbitrary;
use ed25519_dalek::SigningKey;
use kladde_crypto::{certify, hash, seal};
use kladde_fuzz::fixture::{KEYS, v4};
use kladde_protocol::{Certificate, Checkpoint, Client, Envelope, Header, Kind, encode};
use kladde_sync::{Cursor, account::Access};
use libfuzzer_sys::fuzz_target;
use std::collections::BTreeSet;
use uuid::Uuid;

const WRITERS: [u8; 3] = [0xa1, 0xa2, 0xa3];
const READER: u8 = 0xb1;
const EPOCH_KEYS: [[u8; 32]; 2] = [[0xc1; 32], [0xc2; 32]];
const SPACE: [u8; 16] = [0xd1; 16];
const DOC: [u8; 16] = [0xd2; 16];
const KINDS: [Kind; 4] = [
    Kind::Snapshot,
    Kind::Update,
    Kind::Ephemeral,
    Kind::Checkpoint,
];
const MAX_STEPS: usize = 48;

#[derive(Arbitrary, Debug)]
enum Seq {
    Own,
    Next,
    Ahead(u8),
    Raw(i64),
}

#[derive(Arbitrary, Debug)]
enum Counter {
    Next,
    Same,
    Raw(u64),
}

#[derive(Arbitrary, Debug)]
enum Body {
    Data(Vec<u8>),
    Checkpoint {
        covers: Seq,
        heads: Vec<(u8, u64, [u8; 32])>,
        data: Vec<u8>,
    },
}

#[derive(Arbitrary, Debug)]
struct Forgery {
    writer: u8,
    version: u8,
    kind: u8,
    second_epoch: bool,
    counter: Counter,
    linked: bool,
    previous: [u8; 32],
    current_snapshot: bool,
    snapshot: [u8; 16],
    body: Body,
}

#[derive(Arbitrary, Debug)]
enum Step {
    Push {
        writer: u8,
        data: Vec<u8>,
        checkpoints: bool,
    },
    Rotate,
    Serve {
        offer: u8,
        seq: Seq,
        cert: Option<u8>,
    },
    Forge(Box<Forgery>),
}

struct Offer {
    seq: i64,
    envelope: Envelope,
    cert: Certificate,
    plain: Vec<u8>,
}

struct World {
    writers: Vec<(Access, Cursor)>,
    reader: Access,
    cursor: Cursor,
    offers: Vec<Offer>,
    logged: i64,
    accepted: BTreeSet<[u8; 32]>,
}

fn keyset(epochs: usize) -> Vec<u8> {
    let identity = KEYS.identity.verifying_key().to_bytes();

    EPOCH_KEYS[..epochs]
        .iter()
        .flat_map(|key| [key.as_slice(), &identity].concat())
        .collect()
}

fn access(device: u8, epochs: usize) -> Access {
    let signer = SigningKey::from_bytes(&[device; 32]);
    let public = signer.verifying_key().to_bytes();
    let cert = certify(&KEYS.identity, KEYS.account, v4([device; 16]), public)
        .expect("a fixture device must be certifiable");

    Access {
        origin: String::new(),
        username: String::new(),
        token: String::new(),
        account: KEYS.account,
        space: v4(SPACE),
        master: [0; 32],
        workspace: keyset(epochs),
        identity: KEYS.identity.verifying_key().to_bytes(),
        device_key: [device; 32],
        cert,
    }
}

fn pushed(request: Client) -> Envelope {
    match request {
        Client::PushUpdate(envelope) | Client::PushSnapshot { envelope, .. } => envelope,
        _ => unreachable!("a push is an update or a snapshot"),
    }
}

fn encoded(cursor: &Cursor) -> Vec<u8> {
    encode(cursor).expect("a cursor must encode")
}

fn check_round_trip(cursor: &Cursor) {
    let bytes = encoded(cursor);
    let decoded = Cursor::decode(&bytes).expect("an encoded cursor must decode");

    assert_eq!(encoded(&decoded), bytes);
}

fn check_progress(before: &Cursor, after: &Cursor, seq: i64) {
    assert!(seq > before.seq);
    assert_eq!(after.seq, seq);
    assert!(after.epoch >= before.epoch);

    for (device, (counter, hash)) in &before.heads {
        let (later, later_hash) = after.heads[device];

        assert!(later > *counter || (later == *counter && later_hash == *hash));
    }
}

impl World {
    fn new() -> Self {
        Self {
            writers: WRITERS
                .iter()
                .map(|device| (access(*device, 1), Cursor::default()))
                .collect(),
            reader: access(READER, EPOCH_KEYS.len()),
            cursor: Cursor::default(),
            offers: Vec::new(),
            logged: 0,
            accepted: BTreeSet::new(),
        }
    }

    fn push(&mut self, writer: u8, data: &[u8], checkpoints: bool) {
        let index = usize::from(writer) % self.writers.len();
        let (access, cursor) = &self.writers[index];
        let doc = v4(DOC);
        let Ok(request) = cursor.push_with(access, doc, data, checkpoints) else {
            return;
        };

        let envelope = pushed(request);
        let seq = self.logged + 1;
        let cert = access.cert.clone();

        for (access, cursor) in &mut self.writers {
            let plain = cursor.accept(access, doc, seq, &envelope, &cert);

            assert_eq!(
                plain.expect("honest history must be accepted").as_slice(),
                data
            );
        }

        self.logged = seq;
        self.offers.push(Offer {
            seq,
            envelope,
            cert,
            plain: data.to_vec(),
        });
    }

    fn rotate(&mut self) {
        for (access, _) in &mut self.writers {
            access.workspace = keyset(EPOCH_KEYS.len());
        }
    }

    fn seq_of(&self, choice: &Seq, own: i64) -> i64 {
        match *choice {
            Seq::Own => own,
            Seq::Next => self.cursor.seq.saturating_add(1),
            Seq::Ahead(gap) => self.cursor.seq.saturating_add(2 + i64::from(gap)),
            Seq::Raw(seq) => seq,
        }
    }

    fn serve(&mut self, offer: u8, seq: &Seq, cert: Option<u8>) {
        let Some(offer) = self
            .offers
            .get(usize::from(offer) % self.offers.len().max(1))
        else {
            return;
        };

        let seq = self.seq_of(seq, offer.seq);
        let cert = match cert {
            Some(index) => self.writers[usize::from(index) % self.writers.len()]
                .0
                .cert
                .clone(),
            None => offer.cert.clone(),
        };

        let (envelope, plain) = (offer.envelope.clone(), offer.plain.clone());

        self.deliver(seq, &envelope, &cert, &plain);
    }

    fn deliver(&mut self, seq: i64, envelope: &Envelope, cert: &Certificate, plain: &[u8]) {
        let before = self.cursor.clone();
        let result = self
            .cursor
            .accept(&self.reader, v4(DOC), seq, envelope, cert);

        match result {
            Ok(opened) => {
                check_progress(&before, &self.cursor, seq);
                assert_eq!(opened.as_slice(), plain);
                assert_eq!(cert.device, envelope.header.device);
                assert!(
                    self.accepted
                        .insert(hash(envelope).expect("an envelope must hash"))
                );
            }
            Err(_) => assert_eq!(encoded(&before), encoded(&self.cursor)),
        }

        check_round_trip(&self.cursor);
    }

    fn forged_header(&self, forgery: &Forgery, device: Uuid) -> Header {
        let (last, link) = self.cursor.heads.get(&device).copied().unwrap_or_default();
        let counter = match forgery.counter {
            Counter::Next => last.saturating_add(1),
            Counter::Same => last,
            Counter::Raw(counter) => counter,
        };

        let snapshot = match (forgery.current_snapshot, self.cursor.snapshot) {
            (true, Some(current)) => current,
            _ => v4(forgery.snapshot),
        };

        Header {
            version: forgery.version,
            kind: KINDS[usize::from(forgery.kind) % KINDS.len()],
            space: v4(SPACE),
            doc: v4(DOC),
            epoch: 1 + u32::from(forgery.second_epoch),
            snapshot,
            device,
            counter,
            previous: if forgery.linked {
                link
            } else {
                forgery.previous
            },
            nonce: [0; 24],
        }
    }

    fn forged_head(&self, (device, counter, hash): (u8, u64, [u8; 32])) -> (Uuid, u64, [u8; 32]) {
        let known = self
            .writers
            .get(usize::from(device))
            .map(|(access, _)| access.cert.device);

        (known.unwrap_or_else(|| v4([device; 16])), counter, hash)
    }

    fn forged_body(&self, body: &Body, kind: Kind) -> (Vec<u8>, Vec<u8>) {
        let (covers, heads, data) = match body {
            Body::Data(data) => return (data.clone(), data.clone()),
            Body::Checkpoint {
                covers,
                heads,
                data,
            } => (covers, heads, data),
        };

        let point = Checkpoint {
            covers: self.seq_of(covers, self.cursor.seq),
            heads: heads.iter().map(|head| self.forged_head(*head)).collect(),
            data: data.clone(),
        };

        let sealed = encode(&point).expect("a checkpoint must encode");
        let opened = if kind == Kind::Checkpoint {
            data.clone()
        } else {
            sealed.clone()
        };

        (sealed, opened)
    }

    fn forge(&mut self, forgery: &Forgery) {
        let (access, _) = &self.writers[usize::from(forgery.writer) % self.writers.len()];
        let signer = SigningKey::from_bytes(&access.device_key);
        let header = self.forged_header(forgery, access.cert.device);
        let key = zeroize::Zeroizing::new(EPOCH_KEYS[usize::from(forgery.second_epoch)]);
        let (sealed, plain) = self.forged_body(&forgery.body, header.kind);
        let Ok(envelope) = seal(&key, &signer, header, &sealed) else {
            return;
        };

        let offer = Offer {
            seq: self.cursor.seq.saturating_add(1),
            envelope,
            cert: access.cert.clone(),
            plain,
        };

        self.deliver(offer.seq, &offer.envelope, &offer.cert, &offer.plain);
        self.offers.push(offer);
    }
}

fuzz_target!(|steps: Vec<Step>| {
    let mut world = World::new();

    for step in steps.iter().take(MAX_STEPS) {
        match step {
            Step::Push {
                writer,
                data,
                checkpoints,
            } => world.push(*writer, data, *checkpoints),
            Step::Rotate => world.rotate(),
            Step::Serve { offer, seq, cert } => world.serve(*offer, seq, *cert),
            Step::Forge(forgery) => world.forge(forgery),
        }
    }
});
