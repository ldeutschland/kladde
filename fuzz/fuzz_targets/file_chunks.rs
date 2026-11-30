#![no_main]
use arbitrary::Arbitrary;
use chacha20poly1305::{
    XChaCha20Poly1305,
    aead::stream::{NewStream, StreamBE32, StreamPrimitive},
};

use kladde_crypto::files::{self, CHUNK, File};
use kladde_fuzz::{fixture::KEYS, stream::Edit};
use kladde_protocol::decode_attachment;
use libfuzzer_sys::fuzz_target;
use serde::{Deserialize, Serialize};

const VERSION: u8 = 1;
const MAX_CRAFTED_CHUNKS: usize = 4;
const MAX_ROUND_TRIP: usize = 3 * CHUNK + 1;

#[derive(Serialize, Deserialize, Clone, PartialEq)]
struct Layout {
    version: u8,
    nonce: [u8; 19],
    chunks: Vec<Vec<u8>>,
}

#[derive(Arbitrary, Debug)]
struct Crafted {
    length: u32,
    fill: u8,
    position: u32,
    last: bool,
}

#[derive(Arbitrary, Debug)]
enum Input {
    Raw(Vec<u8>),
    Crafted {
        version: u8,
        nonce: [u8; 19],
        chunks: Vec<Crafted>,
    },
    RoundTrip {
        pattern: Vec<u8>,
        length: u32,
        edits: Vec<Edit>,
    },
}

fn decrypted(layout: &Layout) -> Option<Vec<u8>> {
    let wire = postcard::to_allocvec(layout).ok()?;
    let file = decode_attachment::<File>(&wire).ok()?;

    files::decrypt(&KEYS.workspace, &file)
        .ok()
        .map(|plain| plain.to_vec())
}

fn plain_of(chunk: &Crafted) -> Vec<u8> {
    vec![chunk.fill; chunk.length as usize % (CHUNK + 2)]
}

fn canonical(version: u8, chunks: &[Crafted]) -> bool {
    let count = chunks.len();
    let in_order = chunks.iter().enumerate().all(|(index, chunk)| {
        let final_chunk = index + 1 == count;
        let size = plain_of(chunk).len();
        let sized = if final_chunk {
            size <= CHUNK
        } else {
            size == CHUNK
        };

        chunk.position as usize == index && chunk.last == final_chunk && sized
    });

    version == VERSION && count > 0 && in_order
}

fn check_crafted(version: u8, nonce: [u8; 19], chunks: &[Crafted]) {
    let stream =
        StreamBE32::<XChaCha20Poly1305>::new(KEYS.workspace.as_ref().into(), &nonce.into());
    let sealed = chunks.iter().map(|chunk| {
        let plain = plain_of(chunk);
        let sealed = stream.encrypt(chunk.position, chunk.last, plain.as_slice());

        sealed.expect("a crafted chunk must encrypt")
    });
    let layout = Layout {
        version,
        nonce,
        chunks: sealed.collect(),
    };

    let wanted = canonical(version, chunks).then(|| chunks.iter().flat_map(plain_of).collect());

    assert_eq!(decrypted(&layout), wanted);
}

fn check_round_trip(pattern: &[u8], length: u32, edits: &[Edit]) {
    let length = length as usize % MAX_ROUND_TRIP;
    let data: Vec<u8> = pattern.iter().copied().cycle().take(length).collect();

    if data.len() != length {
        return;
    }

    let file = files::encrypt(&KEYS.workspace, &data).expect("small files must encrypt");
    let wire = postcard::to_allocvec(&file).expect("the file must encode");
    let genuine: Layout = postcard::from_bytes(&wire).expect("the layout must mirror the file");

    assert_eq!(decrypted(&genuine).as_deref(), Some(data.as_slice()));
    let mut edited = genuine.clone();

    Edit::apply_all(edits, &mut edited.chunks);

    if edited != genuine {
        assert_eq!(decrypted(&edited), None);
    }
}

fuzz_target!(|input: Input| match input {
    Input::Raw(bytes) => {
        if let Ok(file) = decode_attachment::<File>(&bytes) {
            assert!(files::decrypt(&KEYS.workspace, &file).is_err());
        }
    }
    Input::Crafted {
        version,
        nonce,
        chunks,
    } => {
        if chunks.len() <= MAX_CRAFTED_CHUNKS {
            check_crafted(version, nonce, &chunks);
        }
    }
    Input::RoundTrip {
        pattern,
        length,
        edits,
    } => check_round_trip(&pattern, length, &edits),
});
