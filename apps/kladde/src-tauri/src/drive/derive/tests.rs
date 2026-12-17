use super::padded_card;
use kladde_store::drive_text::{CARD_VERSION, DriveCard, open_card};

const JPEG: [u8; 4] = [0xFF, 0xD8, 0xFF, 0xE0];
const EARLIER_PAD_BYTES: usize = 37;
const TEXT: &str = "Rechnung 4711";
const LABEL: &str = "receipt";

fn thumbed_card(pad: usize) -> DriveCard {
    DriveCard {
        version: CARD_VERSION,
        status: "ready".into(),
        labels: vec![LABEL.into()],
        thumb: JPEG.to_vec(),
        text: TEXT.into(),
        pad: vec![0; pad],
    }
}

#[test]
fn a_card_given_a_thumbnail_keeps_its_text_and_is_padded_afresh() {
    let from_earlier = padded_card(thumbed_card(EARLIER_PAD_BYTES)).unwrap();
    let from_bare = padded_card(thumbed_card(0)).unwrap();
    let opened = open_card(&from_earlier).unwrap();

    assert_eq!(opened.text, TEXT);
    assert_eq!(opened.labels, vec![LABEL.to_string()]);
    assert_eq!(opened.status, "ready");
    assert_eq!(opened.thumb, JPEG);
    assert_eq!(*from_earlier, *from_bare);
}
