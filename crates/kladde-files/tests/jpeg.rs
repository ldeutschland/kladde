use kladde_files::jpeg::{MAX_THUMBNAIL_BYTES, MAX_THUMBNAIL_EDGE, small_thumbnail};

const START: [u8; 2] = [0xFF, 0xD8];
const END: [u8; 2] = [0xFF, 0xD9];
const SCAN: [u8; 4] = [0xFF, 0xDA, 0x00, 0x02];
const APP0: [u8; 6] = [0xFF, 0xE0, 0x00, 0x04, b'J', b'F'];
const HUFFMAN: [u8; 6] = [0xFF, 0xC4, 0x00, 0x04, 0x00, 0x00];

fn frame(marker: u8, width: u16, height: u16) -> Vec<u8> {
    let mut segment = vec![0xFF, marker, 0x00, 0x0B, 0x08];

    segment.extend(height.to_be_bytes());
    segment.extend(width.to_be_bytes());
    segment.extend([0x01, 0x01, 0x11, 0x00]);

    segment
}

fn image(segments: &[&[u8]]) -> Vec<u8> {
    let mut bytes = START.to_vec();

    for segment in segments {
        bytes.extend_from_slice(segment);
    }

    bytes.extend(SCAN);
    bytes.extend([0x12, 0x34]);
    bytes.extend(END);

    bytes
}

#[test]
fn a_small_baseline_or_progressive_frame_passes() {
    assert!(small_thumbnail(&image(&[&APP0, &frame(0xC0, 384, 256)])));
    assert!(small_thumbnail(&image(&[&HUFFMAN, &frame(0xC2, 192, 512)])));
    assert!(small_thumbnail(&image(&[&frame(0xC0, 1, 1)])));
}

#[test]
fn edges_beyond_the_limit_or_empty_are_refused() {
    let wide = MAX_THUMBNAIL_EDGE + 1;

    assert!(!small_thumbnail(&image(&[&frame(0xC0, wide, 10)])));
    assert!(!small_thumbnail(&image(&[&frame(0xC0, 10, wide)])));
    assert!(!small_thumbnail(&image(&[&frame(0xC0, 10, 0)])));
}

#[test]
fn a_huffman_table_is_not_taken_for_a_frame() {
    let mut fake = HUFFMAN.to_vec();

    fake.extend([0x00; 6]);
    fake[3] = 0x0A;

    assert!(!small_thumbnail(&image(&[&fake])));
}

#[test]
fn fill_bytes_between_segments_are_allowed() {
    let mut padded = vec![0xFF, 0xFF];

    padded.extend(frame(0xC0, 64, 48));

    assert!(small_thumbnail(&image(&[&APP0, &padded])));
}

#[test]
fn other_formats_and_broken_streams_are_refused() {
    let whole = image(&[&frame(0xC0, 64, 48)]);
    let mut png = whole.clone();

    png[..4].copy_from_slice(&[0x89, b'P', b'N', b'G']);

    let scan_first = image(&[&SCAN, &frame(0xC0, 64, 48)]);
    let short_length = image(&[&[0xFF, 0xE1, 0x00, 0x01], &frame(0xC0, 64, 48)]);

    assert!(!small_thumbnail(&png));
    assert!(!small_thumbnail(&scan_first));
    assert!(!small_thumbnail(&short_length));
    assert!(!small_thumbnail(&whole[..9]));
    assert!(!small_thumbnail(&[]));
    assert!(!small_thumbnail(&START));
}

#[test]
fn a_large_file_is_refused_even_with_a_small_frame() {
    let mut big = image(&[&frame(0xC0, 64, 48)]);

    big.resize(MAX_THUMBNAIL_BYTES + 1, 0);

    assert!(!small_thumbnail(&big));
}
