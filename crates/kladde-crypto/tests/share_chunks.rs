use kladde_crypto::{
    key,
    share_chunks::{SHARE_CHUNK, ShareError, ShareReader, seal_share},
};

use std::io::Read;
use uuid::Uuid;

const HEADER: &[u8] = br#"{"name":"Strand.mov","type":"video/quicktime","size":10,"modified":1}"#;
const DATA: &[u8] = b"0123456789";
const SMALL_CHUNK: usize = 4;
const MAGIC_AND_VERSION: usize = 5;
const RECORD_HEAD: usize = 4 + 1 + 12;
const TAG: usize = 16;

fn read_all(
    bytes: &[u8],
    key: &kladde_crypto::Key,
    id: Uuid,
    size: Option<u64>,
) -> Result<(Vec<u8>, Vec<u8>), String> {
    let (header, mut reader) =
        ShareReader::open(bytes, key, id).map_err(|error| error.to_string())?;

    if let Some(size) = size {
        reader.expect_size(size);
    }

    let mut data = Vec::new();

    reader
        .read_to_end(&mut data)
        .map_err(|error| error.to_string())?;

    Ok((header.to_vec(), data))
}

fn records(sealed: &[u8]) -> Vec<(usize, usize)> {
    let mut at = MAGIC_AND_VERSION;
    let mut found = Vec::new();

    while at < sealed.len() {
        let length = u32::from_be_bytes(sealed[at..at + 4].try_into().unwrap()) as usize;
        let end = at + RECORD_HEAD + length;

        found.push((at, end));
        at = end;
    }

    found
}

#[test]
fn a_sealed_share_reads_back_with_its_header() {
    let key = key();
    let id = Uuid::new_v4();
    let sealed = seal_share(&key, id, HEADER, DATA, SMALL_CHUNK).unwrap();

    assert_eq!(records(&sealed).len(), 1 + DATA.len().div_ceil(SMALL_CHUNK));
    assert_eq!(
        read_all(&sealed, &key, id, Some(10)).unwrap(),
        (HEADER.to_vec(), DATA.to_vec())
    );
    assert_eq!(read_all(&sealed, &key, id, None).unwrap().1, DATA);
}

#[test]
fn a_share_must_match_the_size_its_header_states() {
    let key = key();
    let id = Uuid::new_v4();
    let sealed = seal_share(&key, id, HEADER, DATA, SMALL_CHUNK).unwrap();

    assert!(read_all(&sealed, &key, id, Some(9)).is_err());
    assert!(read_all(&sealed, &key, id, Some(11)).is_err());
}

#[test]
fn another_key_or_item_cannot_open_a_share() {
    let key = key();
    let id = Uuid::new_v4();
    let sealed = seal_share(&key, id, HEADER, DATA, SMALL_CHUNK).unwrap();

    assert!(matches!(
        ShareReader::open(sealed.as_slice(), &kladde_crypto::key(), id),
        Err(ShareError::Damaged)
    ));
    assert!(matches!(
        ShareReader::open(sealed.as_slice(), &key, Uuid::new_v4()),
        Err(ShareError::Damaged)
    ));
}

#[test]
fn foreign_files_are_refused_before_decrypting() {
    let key = key();
    let id = Uuid::new_v4();
    let mut sealed = seal_share(&key, id, HEADER, DATA, SMALL_CHUNK).unwrap();

    assert!(matches!(
        ShareReader::open(&b"KLS"[..], &key, id),
        Err(ShareError::Format)
    ));
    sealed[4] = 2;
    assert!(matches!(
        ShareReader::open(sealed.as_slice(), &key, id),
        Err(ShareError::Format)
    ));
    sealed[4] = 1;
    sealed[0] = b'X';
    assert!(matches!(
        ShareReader::open(sealed.as_slice(), &key, id),
        Err(ShareError::Format)
    ));
}

#[test]
fn cut_extended_or_reordered_shares_fail() {
    let key = key();
    let id = Uuid::new_v4();
    let sealed = seal_share(&key, id, HEADER, DATA, SMALL_CHUNK).unwrap();
    let parts = records(&sealed);
    let (last_start, _) = parts[parts.len() - 1];
    let (second_start, second_end) = parts[1];
    let (third_start, third_end) = parts[2];
    let mut swapped = sealed[..second_start].to_vec();

    swapped.extend(&sealed[third_start..third_end]);
    swapped.extend(&sealed[second_start..second_end]);
    swapped.extend(&sealed[third_end..]);

    let mut longer = sealed.clone();

    longer.push(0);

    assert!(read_all(&sealed[..last_start], &key, id, None).is_err());
    assert!(read_all(&sealed[..sealed.len() - 1], &key, id, None).is_err());
    assert!(read_all(&longer, &key, id, None).is_err());
    assert!(read_all(&swapped, &key, id, None).is_err());
    assert!(read_all(&sealed[..parts[0].1], &key, id, None).is_err());
}

#[test]
fn every_single_byte_change_is_caught() {
    let key = key();
    let id = Uuid::new_v4();
    let sealed = seal_share(&key, id, HEADER, DATA, SMALL_CHUNK).unwrap();

    for at in 0..sealed.len() {
        let mut changed = sealed.clone();

        changed[at] ^= 0x01;
        assert!(
            read_all(&changed, &key, id, None).is_err(),
            "byte {at} went unnoticed"
        );
    }
}

#[test]
fn oversized_records_are_refused_without_reading_them() {
    let key = key();
    let id = Uuid::new_v4();
    let mut sealed = seal_share(&key, id, HEADER, DATA, SMALL_CHUNK).unwrap();
    let (start, _) = records(&sealed)[1];
    let huge = u32::try_from(SHARE_CHUNK + TAG + 1).unwrap().to_be_bytes();

    sealed[start..start + 4].copy_from_slice(&huge);
    assert!(read_all(&sealed, &key, id, None).is_err());

    sealed[MAGIC_AND_VERSION..MAGIC_AND_VERSION + 4].copy_from_slice(&u32::MAX.to_be_bytes());
    assert!(matches!(
        ShareReader::open(sealed.as_slice(), &key, id),
        Err(ShareError::Damaged)
    ));
}

#[test]
fn the_sealer_refuses_what_the_reader_would_refuse() {
    let key = key();
    let id = Uuid::new_v4();

    assert!(seal_share(&key, id, HEADER, b"", SMALL_CHUNK).is_err());
    assert!(seal_share(&key, id, b"", DATA, SMALL_CHUNK).is_err());
    assert!(seal_share(&key, id, &[b'x'; 4097], DATA, SMALL_CHUNK).is_err());
    assert!(seal_share(&key, id, HEADER, DATA, 0).is_err());
    assert!(seal_share(&key, id, HEADER, DATA, SHARE_CHUNK + 1).is_err());
}

const SWIFT_SHARE: &[u8] = include_bytes!("fixtures/swift_share.klsd");
const SWIFT_ID: &str = "8f14e45f-ceea-467a-9575-8b2f2a2d3c4b";
const SWIFT_KEY: [u8; 32] = [7; 32];
const SWIFT_TEXT: &str = "Kladde teilt in die Drive. Sand, Meer und 128,40 Euro.";

#[test]
fn a_share_sealed_by_the_extension_reads_back() {
    let key = zeroize::Zeroizing::new(SWIFT_KEY);
    let id = Uuid::parse_str(SWIFT_ID).unwrap();
    let (header, data) = read_all(SWIFT_SHARE, &key, id, Some(SWIFT_TEXT.len() as u64)).unwrap();

    assert!(
        String::from_utf8(header)
            .unwrap()
            .contains(r#""name":"Swift.txt""#)
    );
    assert_eq!(data, SWIFT_TEXT.as_bytes());
}
