use super::indexer::drive_passages;
use kladde_store::PassageSource;

fn source(title: &str, text: &str) -> PassageSource {
    PassageSource {
        doc: uuid::Uuid::nil(),
        file: Some(uuid::Uuid::nil()),
        title: title.into(),
        text: text.into(),
        digest: None,
    }
}

#[test]
fn a_drive_file_keeps_eight_text_passages_and_its_name() {
    let long = "Rechnung der Stadtwerke über Strom und Wasser. ".repeat(400);
    let found = drive_passages(&source("Scan 12.pdf · Rechnung", &long));

    assert_eq!(found.len(), 9);
    assert_eq!(found.last().unwrap().1, "Scan 12.pdf · Rechnung");
}

#[test]
fn a_photo_without_text_is_found_by_its_name_and_labels() {
    let found = drive_passages(&source("IMG_0042.jpg · Strand beach Meer sea", ""));

    assert_eq!(
        found,
        vec![(0, "IMG_0042.jpg · Strand beach Meer sea".into())]
    );
}

#[test]
fn a_name_without_words_adds_no_passage() {
    assert!(drive_passages(&source("a.pdf", "")).is_empty());
}
