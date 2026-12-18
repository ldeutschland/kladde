use super::{item_of, largest_file, listed, reader, sweep_partials};

use kladde_crypto::{
    key,
    share_chunks::{MAX_SHARE_BYTES, seal_share},
};

use std::{
    fs,
    io::Read,
    os::unix::fs::symlink,
    path::PathBuf,
    time::{Duration, SystemTime},
};

use uuid::Uuid;

const CHUNK: usize = 3;
const HOUR: Duration = Duration::from_secs(60 * 60);

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("kladde-shared-test-{}", Uuid::new_v4()));

        fs::create_dir_all(&dir).unwrap();

        Self(dir)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn header(name: &str, size: usize) -> Vec<u8> {
    format!(
        r#"{{"name":"{name}","type":"video/quicktime","size":{size},"modified":1700000000000}}"#
    )
    .into_bytes()
}

fn share(scratch: &Scratch, key: &kladde_crypto::Key, name: &str, data: &[u8]) -> Uuid {
    let id = Uuid::new_v4();
    let sealed = seal_share(key, id, &header(name, data.len()), data, CHUNK).unwrap();

    fs::write(scratch.0.join(id.to_string()), sealed).unwrap();

    id
}

#[test]
fn a_header_must_be_plain_and_sized() {
    let id = Uuid::new_v4();
    let item = item_of(id, &header("Strand.mov", 10)).unwrap();

    assert_eq!(
        (item.name.as_str(), item.media.as_str(), item.size),
        ("Strand.mov", "video/quicktime", 10)
    );
    assert!(item_of(id, &header("Strand.mov", 0)).is_none());
    assert!(item_of(id, &header(".DS_Store", 4)).is_none());
    assert!(item_of(id, &header("   ", 4)).is_none());
    assert!(
        item_of(
            id,
            br#"{"name":"a","type":"","size":1,"modified":0,"path":"/etc"}"#
        )
        .is_none()
    );
    assert!(item_of(id, b"not json").is_none());

    let huge = format!(
        r#"{{"name":"a","type":"","size":{},"modified":0}}"#,
        MAX_SHARE_BYTES + 1
    );

    assert!(item_of(id, huge.as_bytes()).is_none());

    let odd = item_of(
        id,
        br#"{"name":"a\u0000b","type":"Text/HTML; x","size":1,"modified":-5}"#,
    )
    .unwrap();

    assert_eq!(
        (odd.name.as_str(), odd.media.as_str(), odd.modified),
        ("ab", "", 0)
    );
    assert!(largest_file() > MAX_SHARE_BYTES);
}

#[test]
fn only_sealed_files_under_their_own_name_are_listed() {
    let scratch = Scratch::new();
    let key = key();
    let first = share(&scratch, &key, "Strand.mov", b"0123456789");
    let second = share(&scratch, &key, "Notiz.pdf", b"pdf");
    let renamed = share(&scratch, &key, "Falsch.bin", b"x");
    let other = Uuid::new_v4();

    fs::rename(
        scratch.0.join(renamed.to_string()),
        scratch.0.join(other.to_string()),
    )
    .unwrap();
    let shouting = share(&scratch, &key, "Laut.bin", b"y");

    fs::rename(
        scratch.0.join(shouting.to_string()),
        scratch.0.join(shouting.to_string().to_uppercase()),
    )
    .unwrap();
    symlink(
        scratch.0.join(second.to_string()),
        scratch.0.join(Uuid::new_v4().to_string()),
    )
    .unwrap();
    fs::write(
        scratch.0.join(format!("{}.partial", Uuid::new_v4())),
        b"KLSD",
    )
    .unwrap();
    fs::write(
        scratch.0.join(Uuid::new_v4().to_string()),
        b"KLSD\x01garbage",
    )
    .unwrap();

    let mut found: Vec<(Uuid, String)> = listed(&scratch.0, &key)
        .into_iter()
        .map(|item| (item.id, item.name))
        .collect();
    let mut wanted = vec![
        (first, "Strand.mov".to_string()),
        (second, "Notiz.pdf".to_string()),
    ];

    found.sort();
    wanted.sort();

    assert_eq!(found, wanted);
    assert!(listed(&scratch.0, &kladde_crypto::key()).is_empty());
    assert!(listed(&scratch.0.join("missing"), &key).is_empty());
}

#[test]
fn reading_stops_when_the_data_does_not_match_the_header() {
    let scratch = Scratch::new();
    let key = key();
    let id = Uuid::new_v4();
    let sealed = seal_share(&key, id, &header("Kurz.bin", 4), b"0123456789", CHUNK).unwrap();

    fs::write(scratch.0.join(id.to_string()), sealed).unwrap();

    let (item, mut stream) = reader(&scratch.0, &key, id).unwrap();
    let mut data = Vec::new();

    assert_eq!(item.size, 4);
    assert!(stream.read_to_end(&mut data).is_err());

    let good = share(&scratch, &key, "Ganz.bin", b"0123456789");
    let (_, mut stream) = reader(&scratch.0, &key, good).unwrap();
    let mut data = Vec::new();

    stream.read_to_end(&mut data).unwrap();
    assert_eq!(data, b"0123456789");
}

#[test]
fn only_old_unfinished_shares_are_swept() {
    let scratch = Scratch::new();
    let key = key();
    let done = share(&scratch, &key, "Fertig.bin", b"x");
    let partial = scratch.0.join(format!("{}.partial", Uuid::new_v4()));
    let stranger = scratch.0.join("notes.partial");

    fs::write(&partial, b"KLSD").unwrap();
    fs::write(&stranger, b"x").unwrap();

    sweep_partials(&scratch.0, SystemTime::now());
    assert!(partial.exists());

    sweep_partials(&scratch.0, SystemTime::now() + HOUR);
    assert!(!partial.exists());
    assert!(stranger.exists());
    assert!(scratch.0.join(done.to_string()).exists());
}
