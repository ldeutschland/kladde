#![no_main]
use arbitrary::Arbitrary;
use kladde_sync::cloud::{
    Record, Value,
    fuzzing::{FIELDS, KINDS, Named, SCOPE, Zone, name_of, read_stored},
};

use libfuzzer_sys::fuzz_target;
use std::{
    fs,
    path::{Path, PathBuf},
};

use uuid::Uuid;

const MAX_RECORDS: usize = 48;
const MAX_FIELDS: usize = 12;

const IDS: [Uuid; 5] = [
    SCOPE.device,
    SCOPE.space,
    SCOPE.account,
    Uuid::from_u128(0xd0c1),
    Uuid::from_u128(0xd0c2),
];

#[derive(Arbitrary, Debug)]
enum Place {
    Account,
    Space,
    Parts,
}

#[derive(Arbitrary, Debug)]
enum Naming {
    Head(u8),
    Update(u8, i64),
    Counter(u8, u8, u64),
    Tombstone(u8),
    Closing(u8),
    Rotation,
    Blob(u8),
    Device(u8),
    Space(u8),
    Removal(u8),
    Account,
    Raw(String),
}

#[derive(Arbitrary, Debug)]
enum Label {
    Known(u8),
    Raw(String),
}

#[derive(Arbitrary, Debug)]
enum Content {
    Int(i64),
    Small(u8),
    Id(u8),
    Text(String),
    Bytes(Vec<u8>),
    Asset(Vec<u8>),
}

#[derive(Arbitrary, Debug)]
struct Stored {
    place: Place,
    name: Naming,
    kind: Label,
    fields: Vec<(Label, Content)>,
}

fn id(index: u8) -> Uuid {
    IDS[usize::from(index) % IDS.len()]
}

fn named(naming: Naming) -> Named {
    match naming {
        Naming::Head(doc) => Named::Head(id(doc)),
        Naming::Update(doc, seq) => Named::Update(id(doc), seq),
        Naming::Counter(doc, device, counter) => Named::Counter(id(doc), id(device), counter),
        Naming::Tombstone(doc) => Named::Tombstone(id(doc)),
        Naming::Closing(signer) => Named::Closing(id(signer)),
        Naming::Rotation => Named::Rotation,
        Naming::Blob(blob) => Named::Blob(id(blob)),
        Naming::Device(device) => Named::Device(id(device)),
        Naming::Space(space) => Named::Space(id(space)),
        Naming::Removal(space) => Named::Removal(id(space)),
        Naming::Account => Named::Account,
        Naming::Raw(name) => Named::Raw(name),
    }
}

fn label(label: Label, known: &[&str]) -> String {
    match label {
        Label::Known(index) => known[usize::from(index) % known.len()].into(),
        Label::Raw(text) => text,
    }
}

fn value(content: Content, folder: &Path, files: &mut usize) -> Option<Value> {
    Some(match content {
        Content::Int(number) => Value::Int(number),
        Content::Small(number) => Value::Int(i64::from(number)),
        Content::Id(index) => Value::Text(id(index).to_string()),
        Content::Text(text) => Value::Text(text),
        Content::Bytes(bytes) => Value::Bytes(bytes),
        Content::Asset(bytes) => {
            *files += 1;
            let path = folder.join(files.to_string());

            fs::write(&path, bytes).ok()?;

            Value::Asset(path)
        }
    })
}

fn record(stored: Stored, folder: &Path, files: &mut usize) -> (Zone, Record) {
    let zone = match stored.place {
        Place::Account => Zone::Account,
        Place::Space => Zone::Space,
        Place::Parts => Zone::Parts,
    };

    let mut record = Record::new(name_of(named(stored.name)), &label(stored.kind, &KINDS));

    for (key, content) in stored.fields.into_iter().take(MAX_FIELDS) {
        if let Some(value) = value(content, folder, files) {
            record = record.with(&label(key, &FIELDS), value);
        }
    }

    (zone, record)
}

fn scratch() -> PathBuf {
    std::env::temp_dir().join(format!("kladde-cloud-records-{}", std::process::id()))
}

fuzz_target!(|input: Vec<Stored>| {
    let folder = scratch();
    let incoming = folder.join("in");
    let mut files = 0;

    let _ = fs::remove_dir_all(&folder);

    fs::create_dir_all(&incoming).expect("a scratch folder for the fuzz input");
    let stored = input
        .into_iter()
        .take(MAX_RECORDS)
        .map(|stored| record(stored, &incoming, &mut files))
        .collect();

    read_stored(&folder, stored);
    let _ = fs::remove_dir_all(&folder);
});
