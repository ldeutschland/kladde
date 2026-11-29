#![no_main]
use arbitrary::Arbitrary;
use kladde_crypto::{Purpose, unwrap, wrap};
use kladde_protocol::{decode, encode};
use kladde_sync::{
    Cursor,
    account::{MAX_EPOCHS, extend_keyset, keyset, open_space},
};

use libfuzzer_sys::fuzz_target;
use uuid::Uuid;

const KEY: usize = 32;
const EPOCH: usize = 2 * KEY;
const MASTER: [u8; 32] = [0x5a; 32];

#[derive(Arbitrary, Debug)]
enum Input {
    Keyset {
        raw: Vec<u8>,
        identity: [u8; 32],
    },
    Extended {
        epochs: u8,
        identity: [u8; 32],
    },
    Space {
        space: [u8; 16],
        identity: [u8; 32],
        raw: Vec<u8>,
    },
    WrappedSpace {
        space: [u8; 16],
        identity: [u8; 32],
        plain: Vec<u8>,
    },
    Cursor(Vec<u8>),
}

fn check_keyset(raw: &[u8], identity: &[u8; 32]) {
    let Ok(set) = keyset(raw, identity) else {
        return;
    };

    let epochs = set.len() / EPOCH;

    assert_eq!(set.len() % EPOCH, 0);
    assert!((1..=MAX_EPOCHS).contains(&epochs));
    assert_eq!(&set[set.len() - KEY..], identity);
    assert!(set.starts_with(raw));
}

fn check_extended(epochs: u8, identity: &[u8; 32]) {
    let mut set = Vec::new();

    for _ in 0..epochs {
        let next = extend_keyset(&set, identity).expect("a short key set must grow");

        assert_eq!(next.len(), set.len() + EPOCH);
        assert!(keyset(&next, identity).is_ok());
        set = next.to_vec();
    }
}

fn check_space(space: Uuid, identity: &[u8; 32], raw: &[u8]) {
    if let Ok(set) = open_space(&MASTER, identity, space, raw) {
        let wrapped = decode(raw).expect("an opened space was wrapped");
        let plain = unwrap(&MASTER, space, Purpose::Workspace, &wrapped).expect("it unwraps");

        assert_eq!(
            set.as_slice(),
            keyset(&plain, identity)
                .expect("its keys are a set")
                .as_slice()
        );
    }
}

fn check_wrapped_space(space: Uuid, identity: &[u8; 32], plain: &[u8]) {
    let wrapped = wrap(&MASTER, space, Purpose::Workspace, plain).expect("any key set wraps");
    let raw = encode(&wrapped).expect("a wrapped key set encodes");
    let opened = open_space(&MASTER, identity, space, &raw);

    assert_eq!(opened.is_ok(), keyset(plain, identity).is_ok());
}

fn check_cursor(bytes: &[u8]) {
    let Ok(cursor) = Cursor::decode(bytes) else {
        return;
    };

    let encoded = encode(&cursor).expect("a cursor must encode");
    let again = Cursor::decode(&encoded).expect("an encoded cursor must decode");

    assert_eq!(encode(&again).ok(), Some(encoded));
}

fuzz_target!(|input: Input| match input {
    Input::Keyset { raw, identity } => check_keyset(&raw, &identity),
    Input::Extended { epochs, identity } => check_extended(epochs, &identity),
    Input::Space {
        space,
        identity,
        raw,
    } => check_space(Uuid::from_bytes(space), &identity, &raw),
    Input::WrappedSpace {
        space,
        identity,
        plain,
    } => check_wrapped_space(Uuid::from_bytes(space), &identity, &plain),
    Input::Cursor(bytes) => check_cursor(&bytes),
});
