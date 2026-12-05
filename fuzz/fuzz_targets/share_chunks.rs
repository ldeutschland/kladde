#![no_main]
use arbitrary::Arbitrary;
use kladde_crypto::share_chunks::{MAX_SHARE_HEADER, SHARE_CHUNK, ShareReader, seal_share};
use kladde_fuzz::{
    fixture::{KEYS, v4},
    stream::Edit,
};

use libfuzzer_sys::fuzz_target;
use std::{
    alloc::{GlobalAlloc, Layout, System},
    io::Read,
    sync::atomic::{AtomicUsize, Ordering},
};

use uuid::Uuid;

const MAGIC_AND_VERSION: usize = 5;
const RECORD_HEAD: usize = 4 + 1 + 12;
const TAG: usize = 16;
const NONCE: usize = 12;
const SLACK: usize = 256;
const MAX_ROUND_TRIP: usize = 64 * 1024;
const MAX_FUZZ_CHUNK: usize = 4096;

static LARGEST: AtomicUsize = AtomicUsize::new(0);

struct Tracking;

#[global_allocator]
static ALLOCATOR: Tracking = Tracking;

fn note(size: usize) {
    LARGEST.fetch_max(size, Ordering::Relaxed);
}

unsafe impl GlobalAlloc for Tracking {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        note(layout.size());

        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        note(layout.size());

        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        note(size);

        unsafe { System.realloc(ptr, layout, size) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[derive(Arbitrary, Debug)]
enum Input<'a> {
    Raw {
        id: [u8; 16],
        bytes: &'a [u8],
    },
    Tail {
        id: [u8; 16],
        header: Vec<u8>,
        length: u32,
        flag: u8,
        rest: &'a [u8],
    },
    RoundTrip {
        id: [u8; 16],
        header: Vec<u8>,
        pattern: Vec<u8>,
        length: u16,
        chunk: u16,
        edits: Vec<Edit>,
    },
}

fn read(bytes: &[u8], id: Uuid, size: Option<u64>) -> Option<(Vec<u8>, Vec<u8>)> {
    let (header, mut reader) = ShareReader::open(bytes, &KEYS.workspace, id).ok()?;

    if let Some(size) = size {
        reader.expect_size(size);
    }

    let mut data = Vec::new();

    reader.read_to_end(&mut data).ok()?;

    Some((header.to_vec(), data))
}

fn records(sealed: &[u8]) -> Vec<Vec<u8>> {
    let mut at = MAGIC_AND_VERSION;
    let mut found = Vec::new();

    while at < sealed.len() {
        let length = u32::from_be_bytes(sealed[at..at + 4].try_into().expect("a length")) as usize;
        let end = at + RECORD_HEAD + length;

        found.push(sealed[at..end].to_vec());
        at = end;
    }

    found
}

fn joined(sealed: &[u8], records: &[Vec<u8>]) -> Vec<u8> {
    [&sealed[..MAGIC_AND_VERSION], &records.concat()].concat()
}

fn usable_header(header: Vec<u8>) -> Vec<u8> {
    let mut header = if header.is_empty() {
        b"{}".to_vec()
    } else {
        header
    };

    header.truncate(MAX_SHARE_HEADER);

    header
}

fn check_raw(id: Uuid, bytes: &[u8]) {
    LARGEST.store(0, Ordering::Relaxed);

    assert_eq!(read(bytes, id, None), None);
    assert!(LARGEST.load(Ordering::Relaxed) <= MAX_SHARE_HEADER + TAG + SLACK);
}

fn check_tail(id: Uuid, header: Vec<u8>, length: u32, flag: u8, rest: &[u8]) {
    let sealed =
        seal_share(&KEYS.workspace, id, &usable_header(header), &[0], 1).expect("a header seals");
    let first = &records(&sealed)[0];
    let crafted = [
        &sealed[..MAGIC_AND_VERSION],
        first.as_slice(),
        &length.to_be_bytes(),
        &[flag],
        &[0; NONCE],
        rest,
    ]
    .concat();

    LARGEST.store(0, Ordering::Relaxed);

    assert_eq!(read(&crafted, id, None), None);
    assert!(LARGEST.load(Ordering::Relaxed) <= SHARE_CHUNK + TAG + SLACK);
}

fn other(id: Uuid) -> Uuid {
    let mut bytes = *id.as_bytes();

    bytes[15] ^= 1;

    Uuid::from_bytes(bytes)
}

fn check_round_trip(
    id: Uuid,
    header: Vec<u8>,
    pattern: &[u8],
    length: u16,
    chunk: u16,
    edits: &[Edit],
) {
    let length = length as usize % MAX_ROUND_TRIP + 1;
    let data: Vec<u8> = pattern.iter().copied().cycle().take(length).collect();

    if data.len() != length {
        return;
    }

    let header = usable_header(header);
    let chunk = chunk as usize % MAX_FUZZ_CHUNK + 1;
    let sealed = seal_share(&KEYS.workspace, id, &header, &data, chunk).expect("a share seals");
    let size = length as u64;

    assert_eq!(read(&sealed, id, Some(size)), Some((header, data)));
    assert_eq!(read(&sealed, id, Some(size + 1)), None);
    assert_eq!(read(&sealed, other(id), None), None);
    assert_eq!(read(&sealed[..sealed.len() - 1], id, None), None);

    let genuine = records(&sealed);
    let mut edited = genuine.clone();

    Edit::apply_all(edits, &mut edited);

    let changed = joined(&sealed, &edited);

    if changed != sealed {
        assert_eq!(read(&changed, id, None), None);
    }
}

fuzz_target!(|input: Input| match input {
    Input::Raw { id, bytes } => check_raw(v4(id), bytes),
    Input::Tail {
        id,
        header,
        length,
        flag,
        rest,
    } => check_tail(v4(id), header, length, flag, rest),
    Input::RoundTrip {
        id,
        header,
        pattern,
        length,
        chunk,
        edits,
    } => check_round_trip(v4(id), header, &pattern, length, chunk, &edits),
});
