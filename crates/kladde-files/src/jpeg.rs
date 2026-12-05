use std::ops::RangeInclusive;

pub const MAX_THUMBNAIL_BYTES: usize = 64 * 1024;
pub const MAX_THUMBNAIL_EDGE: u16 = 512;

const MAGIC: [u8; 3] = [0xFF, 0xD8, 0xFF];
const MARKER: u8 = 0xFF;
const START_OF_IMAGE: u8 = 0xD8;
const END_OF_IMAGE: u8 = 0xD9;
const START_OF_SCAN: u8 = 0xDA;
const TEMPORARY: u8 = 0x01;
const RESTARTS: RangeInclusive<u8> = 0xD0..=0xD7;
const FRAMES: RangeInclusive<u8> = 0xC0..=0xCF;
const NOT_FRAMES: [u8; 3] = [0xC4, 0xC8, 0xCC];
const FRAME_HEADER: usize = 5;
const LENGTH_BYTES: usize = 2;

fn is_frame(marker: u8) -> bool {
    FRAMES.contains(&marker) && !NOT_FRAMES.contains(&marker)
}

fn stands_alone(marker: u8) -> bool {
    marker == TEMPORARY || RESTARTS.contains(&marker)
}

fn edges_of(segment: &[u8]) -> Option<(u16, u16)> {
    let header = segment.get(..FRAME_HEADER)?;
    let height = u16::from_be_bytes([header[1], header[2]]);
    let width = u16::from_be_bytes([header[3], header[4]]);

    Some((width, height))
}

fn frame_size(bytes: &[u8]) -> Option<(u16, u16)> {
    let mut at = MAGIC.len() - 1;

    loop {
        if *bytes.get(at)? != MARKER {
            return None;
        }

        while bytes.get(at) == Some(&MARKER) {
            at += 1;
        }

        let marker = *bytes.get(at)?;

        at += 1;

        if stands_alone(marker) {
            continue;
        }

        if matches!(marker, 0 | START_OF_IMAGE | END_OF_IMAGE | START_OF_SCAN) {
            return None;
        }

        let length = usize::from(u16::from_be_bytes([*bytes.get(at)?, *bytes.get(at + 1)?]));
        let segment = bytes.get(at + LENGTH_BYTES..at.checked_add(length)?)?;

        if is_frame(marker) {
            return edges_of(segment);
        }

        at += length.max(LENGTH_BYTES);
    }
}

fn fits(edge: u16) -> bool {
    (1..=MAX_THUMBNAIL_EDGE).contains(&edge)
}

pub fn small_thumbnail(bytes: &[u8]) -> bool {
    bytes.len() <= MAX_THUMBNAIL_BYTES
        && bytes.starts_with(&MAGIC)
        && frame_size(bytes).is_some_and(|(width, height)| fits(width) && fits(height))
}
