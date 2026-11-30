#![no_main]
use kladde_protocol::{
    account::{
        AccountBundle, ChainHead, Closing, ClosingProof, DeviceClosing, Enroll, Erase, GetKeys,
        Login, NewSpace, RecoveryChallenge, RecoveryInfo, RecoveryKeys, RecoveryStart, Register,
        Renew, RenewChallenge, RenewStart, Reply, Reset, Session, SpaceClosings, SpaceHeads,
        SpaceState, Start, Tombstone,
    },
    compat::Hello,
    decode_attachment, encode,
};

use libfuzzer_sys::fuzz_target;
use serde::{Serialize, de::DeserializeOwned};
use uuid::Uuid;

type Check = fn(&[u8]);

const CHECKS: [Check; 29] = [
    json::<AccountBundle>,
    json::<Start>,
    json::<Reply>,
    json::<Register>,
    json::<Login>,
    json::<GetKeys>,
    json::<Enroll>,
    json::<Session>,
    json::<RecoveryStart>,
    json::<RecoveryChallenge>,
    json::<RecoveryKeys>,
    json::<NewSpace>,
    json::<Erase>,
    json::<SpaceHeads>,
    json::<ClosingProof>,
    json::<Closing>,
    json::<SpaceClosings>,
    json::<DeviceClosing>,
    json::<RecoveryInfo>,
    json::<Reset>,
    json::<RenewStart>,
    json::<RenewChallenge>,
    json::<Renew>,
    json::<Tombstone>,
    json::<SpaceState>,
    json::<Hello>,
    json::<Vec<Closing>>,
    json::<Vec<(Uuid, u8)>>,
    chain_heads,
];

fn json<T: Serialize + DeserializeOwned>(bytes: &[u8]) {
    let Ok(value) = serde_json::from_slice::<T>(bytes) else {
        return;
    };

    let encoded = serde_json::to_vec(&value).expect("a decoded message must encode");
    let again: T = serde_json::from_slice(&encoded).expect("an encoded message must decode");

    assert_eq!(serde_json::to_vec(&again).ok(), Some(encoded));
}

fn chain_heads(bytes: &[u8]) {
    if let Ok(heads) = decode_attachment::<Vec<ChainHead>>(bytes) {
        assert_eq!(encode(&heads).ok().as_deref(), Some(bytes));
    }
}

fuzz_target!(|data: &[u8]| {
    if let Some((&selector, message)) = data.split_first() {
        CHECKS[usize::from(selector) % CHECKS.len()](message);
    }
});
