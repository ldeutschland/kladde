use kladde_crypto::{
    Key,
    files::{CHUNK, LAYOUT_HEAD, Layout, encrypt},
    key,
};

use kladde_protocol::encode;

const TAG: usize = 16;
const VERSION_AT: usize = 0;
const NONCE_BYTES: usize = 19;
const CHUNK_COUNT_AT: usize = VERSION_AT + 1 + NONCE_BYTES;
const UNKNOWN_VERSION: u8 = 2;
const ONE_BYTE_PREFIX_LAST: usize = 0x7f - TAG;
const TWO_BYTE_PREFIX_FIRST: usize = 0x80 - TAG;
const TWO_BYTE_PREFIX_LAST: usize = 0x3fff - TAG;
const THREE_BYTE_PREFIX_FIRST: usize = 0x4000 - TAG;
const PATTERN_PERIOD: usize = 251;
const SIZES: [usize; 12] = [
    0,
    1,
    ONE_BYTE_PREFIX_LAST,
    TWO_BYTE_PREFIX_FIRST,
    TWO_BYTE_PREFIX_LAST,
    THREE_BYTE_PREFIX_FIRST,
    CHUNK - 1,
    CHUNK,
    CHUNK + 1,
    CHUNK + TWO_BYTE_PREFIX_FIRST,
    3 * CHUNK,
    3 * CHUNK + 5,
];

struct Stored {
    key: Key,
    plain: Vec<u8>,
    bytes: Vec<u8>,
    layout: Layout,
}

impl Stored {
    fn of(size: usize) -> Self {
        let key = key();
        let plain: Vec<u8> = (0..size).map(|at| (at % PATTERN_PERIOD) as u8).collect();
        let bytes = encode(&encrypt(&key, &plain).unwrap()).unwrap();
        let layout = Layout::of(&bytes[..LAYOUT_HEAD]).unwrap();

        Self {
            key,
            plain,
            bytes,
            layout,
        }
    }

    fn span(&self, index: usize) -> Vec<u8> {
        let span = self.layout.span(index).unwrap();
        let start = span.offset as usize;
        let end = (start + span.length).min(self.bytes.len());

        self.bytes[start..end].to_vec()
    }

    fn opened(&self, index: usize, sealed: &[u8]) -> Option<Vec<u8>> {
        let opened = self.layout.opened(&self.key, index, sealed).ok()?;

        Some(opened.to_vec())
    }

    fn expected(&self, index: usize) -> &[u8] {
        let start = index * CHUNK;
        let end = (start + CHUNK).min(self.plain.len());

        &self.plain[start..end]
    }
}

#[test]
fn every_chunk_decrypts_alone_to_its_slice_of_the_file() {
    for size in SIZES {
        let stored = Stored::of(size);

        assert_eq!(
            stored.layout.chunks(),
            size.div_ceil(CHUNK).max(1),
            "{size}"
        );
        assert_eq!(
            stored.layout.plain_length(stored.bytes.len() as u64),
            Some(size),
            "{size}"
        );

        for index in (0..stored.layout.chunks()).rev() {
            let opened = stored.opened(index, &stored.span(index));

            assert_eq!(opened.as_deref(), Some(stored.expected(index)), "{size}");
        }
    }
}

#[test]
fn reads_past_the_last_chunk_or_the_stored_part_find_nothing() {
    let stored = Stored::of(2 * CHUNK + 1);
    let past = stored.layout.chunks();
    let last = stored.span(past - 1);
    let after_first_chunk = stored.layout.span(1).unwrap().offset;
    let tiny = Stored::of(0);

    assert!(stored.layout.span(past).is_none());
    assert!(stored.opened(past, &last).is_none());
    assert_eq!(stored.layout.plain_length(after_first_chunk), None);
    assert_eq!(tiny.layout.plain_length(tiny.bytes.len() as u64 - 1), None);
}

#[test]
fn a_tampered_moved_or_cut_chunk_is_refused_while_its_neighbours_still_open() {
    let stored = Stored::of(2 * CHUNK + 1);
    let middle = stored.span(1);
    let last = stored.span(2);
    let mut flipped = middle.clone();
    let mut extended = last.clone();
    let flipped_at = flipped.len() / 2;

    flipped[flipped_at] ^= 1;
    extended.push(0);

    assert!(stored.opened(1, &flipped).is_none());
    assert!(stored.opened(0, &middle).is_none());
    assert!(stored.opened(2, &middle).is_none());
    assert!(stored.opened(1, &middle[..middle.len() - 1]).is_none());
    assert!(stored.opened(2, &last[..last.len() - 1]).is_none());
    assert!(stored.opened(2, &extended).is_none());
    assert!(stored.layout.opened(&key(), 1, &middle).is_err());
    assert_eq!(
        stored.opened(0, &stored.span(0)).as_deref(),
        Some(stored.expected(0))
    );
    assert_eq!(stored.opened(2, &last).as_deref(), Some(stored.expected(2)));
}

#[test]
fn a_layout_head_of_another_version_or_without_chunks_is_refused() {
    let stored = Stored::of(1);
    let mut other_version = stored.bytes[..LAYOUT_HEAD].to_vec();
    let mut without_chunks = other_version.clone();

    other_version[VERSION_AT] = UNKNOWN_VERSION;
    without_chunks[CHUNK_COUNT_AT] = 0;

    assert!(Layout::of(&other_version).is_err());
    assert!(Layout::of(&without_chunks).is_err());
    assert!(Layout::of(&stored.bytes[..CHUNK_COUNT_AT]).is_err());
    assert!(Layout::of(&[]).is_err());
}
