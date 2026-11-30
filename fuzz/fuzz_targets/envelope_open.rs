#![no_main]
use arbitrary::Arbitrary;
use chacha20poly1305::{
    KeyInit, XChaCha20Poly1305,
    aead::{Aead, Payload},
};

use ed25519_dalek::Signer;
use kladde_crypto::{derive, open, seal};
use kladde_fuzz::fixture::{KEYS, v4};
use kladde_protocol::{Envelope, Header, Kind, decode, encode};
use libfuzzer_sys::fuzz_target;
use uuid::Uuid;

const MAX_MESSAGE: usize = 65_536;
const LENGTH_PREFIX: usize = 4;
const TAG: usize = 16;
const DOC_PURPOSE: &[u8] = b"kladde/v1/doc";
const KINDS: [Kind; 4] = [
    Kind::Snapshot,
    Kind::Update,
    Kind::Ephemeral,
    Kind::Checkpoint,
];

#[derive(Arbitrary, Debug)]
struct Sent {
    version: u8,
    kind: u8,
    space: [u8; 16],
    doc: [u8; 16],
    snapshot: [u8; 16],
    epoch: u32,
    counter: u64,
    previous: [u8; 32],
    nonce: [u8; 24],
    raw_ids: bool,
    message: Message,
    flip: (usize, u8),
}

#[derive(Arbitrary, Debug)]
enum Message {
    Raw(Vec<u8>),
    Padded { plain: Vec<u8>, filler: u8 },
}

fn id(bytes: [u8; 16], raw: bool) -> Uuid {
    if raw {
        Uuid::from_bytes(bytes)
    } else {
        v4(bytes)
    }
}

fn header_of(sent: &Sent) -> Header {
    Header {
        version: sent.version,
        kind: KINDS[usize::from(sent.kind) % KINDS.len()],
        space: id(sent.space, sent.raw_ids),
        doc: id(sent.doc, sent.raw_ids),
        epoch: sent.epoch,
        snapshot: id(sent.snapshot, sent.raw_ids),
        device: KEYS.certificate.device,
        counter: sent.counter,
        previous: sent.previous,
        nonce: sent.nonce,
    }
}

fn signed_by_device(header: Header, message: &[u8]) -> Envelope {
    let key = derive(KEYS.workspace.as_ref(), header.doc.as_bytes(), DOC_PURPOSE)
        .expect("the document key must derive");
    let mut signed = encode(&header).expect("the header must encode");
    let payload = Payload {
        msg: message,
        aad: &signed,
    };

    let body = XChaCha20Poly1305::new(key.as_ref().into())
        .encrypt((&header.nonce).into(), payload)
        .expect("the message must encrypt");

    signed.extend_from_slice(&body);
    let signature = KEYS.device.sign(&signed).to_bytes().to_vec();

    Envelope {
        header,
        body,
        signature,
    }
}

fn opened(envelope: &Envelope, header: &Header) -> Option<Vec<u8>> {
    let identity = KEYS.identity.verifying_key();
    let expected = KEYS.expected(header);
    let plain = open(
        envelope,
        &KEYS.workspace,
        &identity,
        &KEYS.certificate,
        &expected,
    );

    plain.ok().map(|plain| plain.to_vec())
}

fn padded_size(length: usize) -> Option<usize> {
    let sealed = seal(
        &KEYS.workspace,
        &KEYS.device,
        KEYS.header(),
        &vec![0; length],
    );

    sealed.ok().map(|envelope| envelope.body.len() - TAG)
}

fn accepted_header(header: &Header) -> bool {
    let ids = [header.space, header.doc, header.device, header.snapshot];

    header.version != 0
        && header.epoch != 0
        && header.counter != 0
        && ids.iter().all(|id| id.get_version_num() == 4)
}

fn well_formed(message: &[u8]) -> Option<Vec<u8>> {
    let prefix: [u8; LENGTH_PREFIX] = message.get(..LENGTH_PREFIX)?.try_into().ok()?;
    let length = u32::from_be_bytes(prefix) as usize;
    let plain = message.get(LENGTH_PREFIX..LENGTH_PREFIX.checked_add(length)?)?;

    (padded_size(length)? == message.len()).then(|| plain.to_vec())
}

fn message_bytes(message: Message) -> Option<Vec<u8>> {
    let (plain, filler) = match message {
        Message::Raw(bytes) => return Some(bytes),
        Message::Padded { plain, filler } => (plain, filler),
    };

    let size = padded_size(plain.len())?;
    let mut bytes = u32::try_from(plain.len()).ok()?.to_be_bytes().to_vec();

    bytes.extend_from_slice(&plain);
    bytes.resize(size, filler);

    Some(bytes)
}

fn tampered(envelope: &Envelope, (index, mask): (usize, u8)) -> Option<Envelope> {
    let mut wire = encode(envelope).ok()?;
    let position = index % wire.len();

    wire[position] ^= mask.max(1);

    decode(&wire).ok()
}

fn check_round_trip(message: &[u8]) {
    let header = KEYS.header();
    let envelope = seal(&KEYS.workspace, &KEYS.device, header.clone(), message)
        .expect("any message within the size limit must seal");

    assert_eq!(opened(&envelope, &header).as_deref(), Some(message));
}

fuzz_target!(|sent: Sent| {
    let header = header_of(&sent);
    let Some(message) = message_bytes(sent.message).filter(|bytes| bytes.len() <= MAX_MESSAGE)
    else {
        return;
    };

    let envelope = signed_by_device(header.clone(), &message);
    let wanted = well_formed(&message).filter(|_| accepted_header(&header));

    assert_eq!(opened(&envelope, &header), wanted);

    if let Some(changed) = tampered(&envelope, sent.flip) {
        assert_eq!(opened(&changed, &header), None);
    }

    check_round_trip(&message);
});
