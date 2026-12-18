use super::{FILE_PART_BYTES, Storing, content_hash, store_all_parts};
use std::sync::atomic::{AtomicUsize, Ordering};
use uuid::Uuid;

const TAIL: usize = 1234;
const FAILING_PART: u8 = 2;

fn source(parts: usize, tail: usize) -> Vec<u8> {
    let mut bytes = Vec::new();

    for index in 0..parts {
        bytes.extend(std::iter::repeat_n(index as u8, FILE_PART_BYTES));
    }

    bytes.extend(std::iter::repeat_n(0xee, tail));

    bytes
}

fn id_of(part: &[u8]) -> Uuid {
    let mut id = [0u8; 16];

    id[0] = part[0];
    id[1] = (part.len() % 251) as u8;
    id[15] = 1;

    Uuid::from_bytes(id)
}

fn slowly_stored(part: &[u8]) -> Result<Uuid, String> {
    std::thread::sleep(std::time::Duration::from_millis(
        u64::from(part[0]) * 7 % 13,
    ));

    Ok(id_of(part))
}

struct Broken(usize);

impl std::io::Read for Broken {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        if self.0 == 0 {
            return Err(std::io::Error::other("gone"));
        }

        let read = buffer.len().min(self.0);

        buffer[..read].fill(1);
        self.0 -= read;

        Ok(read)
    }
}

#[test]
fn parts_stored_side_by_side_keep_their_order_hashes_and_reuse() {
    let bytes = source(7, TAIL);
    let reused = Uuid::from_u128(42);
    let reuse = |index: usize, _: &str| (index == 3).then_some(reused);
    let mut storing = Storing::default();

    store_all_parts(&slowly_stored, &mut bytes.as_slice(), &mut storing, &reuse).unwrap();

    let saved = &storing.saved;

    assert_eq!(saved.parts.len(), 8);
    assert_eq!(saved.size, bytes.len() as u64);

    for (index, chunk) in bytes.chunks(FILE_PART_BYTES).enumerate() {
        let expected = if index == 3 { reused } else { id_of(chunk) };

        assert_eq!(saved.sha256[index], hex::encode(content_hash(chunk)));
        assert_eq!(saved.parts[index], expected);
    }

    assert_eq!(storing.fresh.len(), 7);
    assert!(!storing.fresh.contains(&reused));
}

#[test]
fn an_empty_file_has_no_parts() {
    let store = |part: &[u8]| Ok(id_of(part));
    let mut storing = Storing::default();

    store_all_parts(&store, &mut [].as_slice(), &mut storing, &|_, _| None).unwrap();

    assert!(storing.saved.parts.is_empty());
    assert_eq!(storing.saved.size, 0);
}

#[test]
fn a_failed_part_stops_reading_and_names_every_part_stored_so_far() {
    let bytes = source(12, 0);
    let calls = AtomicUsize::new(0);
    let store = |part: &[u8]| {
        calls.fetch_add(1, Ordering::SeqCst);

        if part[0] == FAILING_PART {
            return Err("disk full".to_string());
        }

        Ok(id_of(part))
    };

    let mut storing = Storing::default();
    let outcome = store_all_parts(&store, &mut bytes.as_slice(), &mut storing, &|_, _| None);
    let tried = calls.load(Ordering::SeqCst);

    assert_eq!(outcome, Err("disk full".to_string()));
    assert!(tried < 12);
    assert_eq!(storing.fresh.len(), tried - 1);
}

#[test]
fn a_read_error_ends_storing() {
    let store = |part: &[u8]| Ok(id_of(part));
    let mut storing = Storing::default();
    let mut broken = Broken(FILE_PART_BYTES * 2 + 5);
    let outcome = store_all_parts(&store, &mut broken, &mut storing, &|_, _| None);

    assert_eq!(outcome, Err("File could not be read".to_string()));
}
