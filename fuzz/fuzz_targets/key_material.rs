#![no_main]
use arbitrary::Arbitrary;
use ed25519_dalek::Signer;
use kladde_crypto::{
    Purpose, Wrapped, device_key, recover, recovery, unwrap, verify_certified, wrap,
};

use kladde_fuzz::fixture::KEYS;
use kladde_protocol::{Certificate, decode, encode};
use libfuzzer_sys::fuzz_target;
use uuid::Uuid;
use zeroize::Zeroizing;

const PURPOSES: [Purpose; 9] = [
    Purpose::Password,
    Purpose::Recovery,
    Purpose::Identity,
    Purpose::Agreement,
    Purpose::Workspace,
    Purpose::File,
    Purpose::Settings,
    Purpose::Backup,
    Purpose::Inbox,
];

#[derive(Arbitrary, Debug)]
enum Input {
    Words(String),
    Phrase([u8; 32]),
    Wrapped {
        input: Vec<u8>,
        id: [u8; 16],
        purpose: u8,
        other_purpose: u8,
        secret: Vec<u8>,
        flip: (usize, u8),
    },
    ForeignWrapped(Vec<u8>),
    Certificate(Vec<u8>),
    Signed {
        message: Vec<u8>,
        flip: (usize, u8),
    },
}

fn purpose(index: u8) -> Purpose {
    PURPOSES[usize::from(index) % PURPOSES.len()]
}

fn flipped(bytes: &[u8], (index, mask): (usize, u8)) -> Option<Vec<u8>> {
    let mut bytes = bytes.to_vec();
    let position = index.checked_rem(bytes.len())?;

    bytes[position] ^= mask.max(1);

    Some(bytes)
}

fn check_words(words: &str) {
    let Ok(key) = recover(words) else {
        return;
    };

    check_phrase(*key);
}

fn check_phrase(bytes: [u8; 32]) {
    let key = Zeroizing::new(bytes);
    let phrase = recovery(&key).expect("every key has a phrase");

    assert_eq!(
        *recover(&phrase).expect("a generated phrase must recover"),
        bytes
    );
}

fn check_wrapped(
    input: &[u8],
    id: Uuid,
    purposes: (Purpose, Purpose),
    secret: &[u8],
    flip: (usize, u8),
) {
    let (purpose, other) = purposes;
    let wrapped = wrap(input, id, purpose, secret).expect("any secret must wrap");
    let unwrapped = unwrap(input, id, purpose, &wrapped).expect("a wrapped secret must unwrap");

    assert_eq!(unwrapped.as_slice(), secret);

    if other != purpose {
        assert!(unwrap(input, id, other, &wrapped).is_err());
    }

    let wire = postcard::to_allocvec(&wrapped).expect("a wrapped secret must encode");
    let changed =
        flipped(&wire, flip).and_then(|bytes| postcard::from_bytes::<Wrapped>(&bytes).ok());

    if let Some(changed) = changed {
        assert!(unwrap(input, id, purpose, &changed).is_err());
    }
}

fn check_certificate(bytes: &[u8]) {
    let Ok(certificate) = decode::<Certificate>(bytes) else {
        return;
    };

    let identity = KEYS.identity.verifying_key();

    if device_key(&identity, KEYS.account, &certificate).is_ok() {
        assert_eq!(encode(&certificate).ok(), encode(&KEYS.certificate).ok());
    }
}

fn check_signed(message: &[u8], flip: (usize, u8)) {
    let identity = KEYS.identity.verifying_key();
    let signature = KEYS.device.sign(message).to_bytes();
    let verify = |message: &[u8], signature: &[u8]| {
        verify_certified(
            &identity,
            KEYS.account,
            &KEYS.certificate,
            message,
            signature,
        )
    };

    assert!(verify(message, &signature).is_ok());

    if let Some(changed) = flipped(&signature, flip) {
        assert!(verify(message, &changed).is_err());
    }

    if let Some(changed) = flipped(message, flip) {
        assert!(verify(&changed, &signature).is_err());
    }
}

fuzz_target!(|input: Input| match input {
    Input::Words(words) => check_words(&words),
    Input::Phrase(bytes) => check_phrase(bytes),
    Input::Wrapped {
        input,
        id,
        purpose: first,
        other_purpose,
        secret,
        flip,
    } => {
        let purposes = (purpose(first), purpose(other_purpose));

        check_wrapped(&input, Uuid::from_bytes(id), purposes, &secret, flip)
    }
    Input::ForeignWrapped(bytes) => {
        if let Ok(wrapped) = postcard::from_bytes::<Wrapped>(&bytes) {
            assert!(
                unwrap(
                    KEYS.workspace.as_ref(),
                    Uuid::nil(),
                    Purpose::File,
                    &wrapped
                )
                .is_err()
            );
        }
    }
    Input::Certificate(bytes) => check_certificate(&bytes),
    Input::Signed { message, flip } => check_signed(&message, flip),
});
