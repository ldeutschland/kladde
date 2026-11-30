use ed25519_dalek::SigningKey;
use kladde_crypto::{Expected, Key, certify};
use kladde_protocol::{Certificate, Header, Kind};
use std::sync::LazyLock;
use uuid::{Builder, Uuid};
use zeroize::Zeroizing;

const IDENTITY_SEED: [u8; 32] = [0x11; 32];
const DEVICE_SEED: [u8; 32] = [0x22; 32];
const WORKSPACE_KEY: [u8; 32] = [0x33; 32];
const ACCOUNT_BYTES: [u8; 16] = [0x44; 16];
const DEVICE_BYTES: [u8; 16] = [0x55; 16];
const SPACE_BYTES: [u8; 16] = [0x66; 16];
const DOC_BYTES: [u8; 16] = [0x77; 16];

pub struct Keys {
    pub identity: SigningKey,
    pub device: SigningKey,
    pub workspace: Key,
    pub account: Uuid,
    pub certificate: Certificate,
}

pub static KEYS: LazyLock<Keys> = LazyLock::new(keys);

pub fn v4(bytes: [u8; 16]) -> Uuid {
    Builder::from_random_bytes(bytes).into_uuid()
}

fn keys() -> Keys {
    let identity = SigningKey::from_bytes(&IDENTITY_SEED);
    let device = SigningKey::from_bytes(&DEVICE_SEED);
    let account = v4(ACCOUNT_BYTES);
    let public = device.verifying_key().to_bytes();
    let certificate = certify(&identity, account, v4(DEVICE_BYTES), public)
        .expect("the fixture certificate must be signable");

    Keys {
        identity,
        device,
        workspace: Zeroizing::new(WORKSPACE_KEY),
        account,
        certificate,
    }
}

impl Keys {
    pub fn header(&self) -> Header {
        Header {
            version: 1,
            kind: Kind::Update,
            space: v4(SPACE_BYTES),
            doc: v4(DOC_BYTES),
            epoch: 1,
            snapshot: v4(DOC_BYTES),
            device: self.certificate.device,
            counter: 1,
            previous: [0; 32],
            nonce: [0; 24],
        }
    }

    pub fn expected(&self, header: &Header) -> Expected {
        Expected {
            space: header.space,
            doc: header.doc,
            epoch: header.epoch,
            account: self.account,
            counter: header.counter,
            previous: header.previous,
        }
    }
}
