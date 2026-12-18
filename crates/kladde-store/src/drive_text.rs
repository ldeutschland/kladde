use crate::Error;
use kladde_protocol::{decode_attachment, encode};
use serde::{Deserialize, Serialize};
use zeroize::{Zeroize, ZeroizeOnDrop};

pub const CARD_VERSION: u8 = 1;
pub const TEXT_VERSION: u8 = 1;
pub const MAX_CARD_TEXT_BYTES: usize = 32 * 1024;
pub const MAX_TEXT_BYTES: usize = 1_048_576;
pub const MAX_THUMB_BYTES: usize = 64 * 1024;
pub const MAX_LABELS: usize = 32;
pub const MAX_LABEL_CHARS: usize = 48;
pub const MAX_CARD_BYTES: usize = 192 * 1024;
pub const MAX_TEXT_BLOB_BYTES: usize = MAX_TEXT_BYTES + 192 * 1024;
const TEXT_STATUSES: [&str; 2] = ["ready", "partial"];
const EMPTY_STATUSES: [&str; 2] = ["unsupported", "unreadable"];
const JPEG_MAGIC: [u8; 3] = [0xFF, 0xD8, 0xFF];

#[derive(Debug, PartialEq, Serialize, Deserialize, Zeroize, ZeroizeOnDrop)]
pub struct DriveCard {
    pub version: u8,
    pub status: String,
    pub labels: Vec<String>,
    pub thumb: Vec<u8>,
    pub text: String,
    pub pad: Vec<u8>,
}

#[derive(Debug, PartialEq, Serialize, Deserialize, Zeroize, ZeroizeOnDrop)]
pub struct DriveText {
    pub version: u8,
    pub text: String,
    pub pad: Vec<u8>,
}

pub fn is_label(label: &str) -> bool {
    let mut letters = label.bytes();

    label.len() <= MAX_LABEL_CHARS
        && letters.next().is_some_and(|b| b.is_ascii_lowercase())
        && letters.all(|b| b.is_ascii_lowercase() || b == b'_')
}

fn labels_fit(labels: &[String]) -> bool {
    let mut seen = std::collections::BTreeSet::new();

    labels.len() <= MAX_LABELS
        && labels
            .iter()
            .all(|label| is_label(label) && seen.insert(label.as_str()))
}

fn text_fits(status: &str, text: &str) -> bool {
    if EMPTY_STATUSES.contains(&status) {
        return text.is_empty();
    }

    TEXT_STATUSES.contains(&status) && !text.contains('\0')
}

fn thumb_fits(thumb: &[u8]) -> bool {
    thumb.is_empty() || (thumb.len() <= MAX_THUMB_BYTES && thumb.starts_with(&JPEG_MAGIC))
}

fn padding_fits(pad: &[u8]) -> bool {
    pad.iter().all(|b| *b == 0)
}

fn card_fits(card: &DriveCard) -> bool {
    card.version == CARD_VERSION
        && card.text.len() <= MAX_CARD_TEXT_BYTES
        && text_fits(&card.status, &card.text)
        && labels_fit(&card.labels)
        && thumb_fits(&card.thumb)
        && padding_fits(&card.pad)
}

fn text_blob_fits(text: &DriveText) -> bool {
    text.version == TEXT_VERSION
        && text.text.len() <= MAX_TEXT_BYTES
        && !text.text.contains('\0')
        && padding_fits(&text.pad)
}

pub fn seal_card(card: &DriveCard) -> Result<Vec<u8>, Error> {
    let sealed = encode(card).map_err(|_| Error::Invalid)?;

    if !card_fits(card) || sealed.len() > MAX_CARD_BYTES {
        return Err(Error::Invalid);
    }

    Ok(sealed)
}

pub fn seal_text(text: &DriveText) -> Result<Vec<u8>, Error> {
    let sealed = encode(text).map_err(|_| Error::Invalid)?;

    if !text_blob_fits(text) || sealed.len() > MAX_TEXT_BLOB_BYTES {
        return Err(Error::Invalid);
    }

    Ok(sealed)
}

pub fn open_card(bytes: &[u8]) -> Result<DriveCard, Error> {
    if bytes.len() > MAX_CARD_BYTES {
        return Err(Error::Invalid);
    }

    let card: DriveCard = decode_attachment(bytes).map_err(|_| Error::Invalid)?;

    if !card_fits(&card) {
        return Err(Error::Invalid);
    }

    Ok(card)
}

pub fn open_text(bytes: &[u8]) -> Result<DriveText, Error> {
    if bytes.len() > MAX_TEXT_BLOB_BYTES {
        return Err(Error::Invalid);
    }

    let text: DriveText = decode_attachment(bytes).map_err(|_| Error::Invalid)?;

    if !text_blob_fits(&text) {
        return Err(Error::Invalid);
    }

    Ok(text)
}
