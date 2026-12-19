use super::{
    Content,
    contents::{text_of, whole},
    item_of, reader,
    routing::Place,
};

use kladde_crypto::{key, share_chunks::seal_share};
use std::{fs, path::PathBuf};
use uuid::Uuid;

const CHUNK: usize = 3;
const PAGE: &str = r#"{"kind":"page","space":"6f1d1c3e-2b7a-4c1e-9b1a-0f6f3c2d1a00","id":"1b2c3d4e-5f60-4a1b-8c2d-3e4f5a6b7c8d"}"#;
const QUICK_NOTES: &str = r#"{"kind":"quickNotes"}"#;
const DRIVE_INBOX: &str = r#"{"kind":"driveInbox"}"#;

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("kladde-routed-test-{}", Uuid::new_v4()));

        fs::create_dir_all(&dir).unwrap();

        Self(dir)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn routed(content: &str, place: &str, size: usize) -> Vec<u8> {
    format!(
        r#"{{"name":"Text.txt","type":"text/plain","size":{size},"modified":0,"share":{{"content":"{content}","batch":"5a2f0c1e-8d3b-4f6a-9c7e-1b2d3e4f5a6b","index":0,"title":"Einkauf","place":{place}}}}}"#
    )
    .into_bytes()
}

fn plain(size: usize) -> Vec<u8> {
    format!(r#"{{"name":"Strand.mov","type":"video/quicktime","size":{size},"modified":0}}"#)
        .into_bytes()
}

#[test]
fn routed_shares_carry_a_place_that_fits_their_content() {
    let id = Uuid::new_v4();
    let share = item_of(id, &routed("text", PAGE, 12))
        .unwrap()
        .share
        .unwrap();

    assert_eq!(share.content, Content::Text);
    assert_eq!(share.title, "Einkauf");
    assert!(matches!(share.place, Place::Page { .. }));
    assert!(item_of(id, &routed("clip", QUICK_NOTES, 12)).is_some());
    assert!(item_of(id, &routed("file", DRIVE_INBOX, 12)).is_some());
    assert!(item_of(id, &plain(10)).unwrap().share.is_none());
}

#[test]
fn routed_shares_refuse_places_and_sizes_that_do_not_fit() {
    let id = Uuid::new_v4();

    assert!(item_of(id, &routed("text", DRIVE_INBOX, 12)).is_none());
    assert!(item_of(id, &routed("file", r#"{"kind":"webClips"}"#, 12)).is_none());
    assert!(item_of(id, &routed("text", r#"{"kind":"elsewhere"}"#, 12)).is_none());
    assert!(
        item_of(
            id,
            &routed("text", r#"{"kind":"quickNotes","path":"/"}"#, 12)
        )
        .is_none()
    );
    assert!(item_of(id, &routed("text", r#"{"kind":"page"}"#, 12)).is_none());
    assert!(item_of(id, &routed("text", QUICK_NOTES, 600 * 1024)).is_none());
    assert!(item_of(id, &routed("clip", QUICK_NOTES, 600 * 1024)).is_some());
}

#[test]
fn routed_text_reads_whole_and_never_as_a_file() {
    let scratch = Scratch::new();
    let key = key();
    let id = Uuid::new_v4();
    let text = "Milch\nBrot".as_bytes();
    let head = routed("text", QUICK_NOTES, text.len());
    let sealed = seal_share(&key, id, &head, text, CHUNK).unwrap();

    fs::write(scratch.0.join(id.to_string()), sealed).unwrap();

    let read = whole(&scratch.0, &key, id, Content::Text).unwrap();

    assert_eq!(text_of(&read).unwrap(), "Milch\nBrot");
    assert!(whole(&scratch.0, &key, id, Content::Clip).is_err());
    assert!(whole(&scratch.0, &key, id, Content::File).is_err());

    let (item, _) = reader(&scratch.0, &key, id).unwrap();

    assert!(!item.holds(Content::File));
    assert!(text_of(&[0xff, 0xfe]).is_err());
}

#[test]
fn plain_shares_read_only_as_files() {
    let scratch = Scratch::new();
    let key = key();
    let id = Uuid::new_v4();
    let sealed = seal_share(&key, id, &plain(4), b"data", CHUNK).unwrap();

    fs::write(scratch.0.join(id.to_string()), sealed).unwrap();

    let (item, _) = reader(&scratch.0, &key, id).unwrap();

    assert!(item.holds(Content::File));
    assert!(whole(&scratch.0, &key, id, Content::Text).is_err());
}
