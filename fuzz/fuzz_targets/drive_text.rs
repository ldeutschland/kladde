#![no_main]
use kladde_files::{
    image_labels::searchable,
    jpeg::{MAX_THUMBNAIL_BYTES, small_thumbnail},
};

use kladde_store::{
    MAX_LABEL_TEXT_BYTES,
    drive_text::{
        MAX_CARD_TEXT_BYTES, MAX_LABELS, MAX_TEXT_BYTES, MAX_THUMB_BYTES, is_label, open_card,
        open_text, seal_card, seal_text,
    },
};

use libfuzzer_sys::fuzz_target;

const JPEG_MAGIC: [u8; 3] = [0xFF, 0xD8, 0xFF];
const FORMATS: u8 = 3;

fn check_card(bytes: &[u8]) {
    let Ok(card) = open_card(bytes) else {
        return;
    };

    assert_eq!(seal_card(&card).unwrap(), bytes);
    assert!(card.labels.len() <= MAX_LABELS);
    assert!(card.labels.iter().all(|label| is_label(label)));
    assert!(card.text.len() <= MAX_CARD_TEXT_BYTES);
    assert!(card.thumb.len() <= MAX_THUMB_BYTES);
    assert!(card.pad.iter().all(|byte| *byte == 0));

    let words = searchable(&card.labels);

    assert!(words.len() <= MAX_LABEL_TEXT_BYTES);
    assert!(!words.chars().any(char::is_control));
}

fn check_text(bytes: &[u8]) {
    let Ok(text) = open_text(bytes) else {
        return;
    };

    assert_eq!(seal_text(&text).unwrap(), bytes);
    assert!(text.text.len() <= MAX_TEXT_BYTES);
    assert!(!text.text.contains('\0'));
}

fn check_thumb(bytes: &[u8]) {
    if small_thumbnail(bytes) {
        assert!(bytes.len() <= MAX_THUMBNAIL_BYTES);
        assert!(bytes.starts_with(&JPEG_MAGIC));
    }
}

fuzz_target!(|data: &[u8]| {
    let Some((&format, rest)) = data.split_first() else {
        return;
    };

    match format % FORMATS {
        0 => check_card(rest),
        1 => check_text(rest),
        _ => check_thumb(rest),
    }
});
