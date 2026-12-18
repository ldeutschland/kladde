use crate::fixture::v4;
use arbitrary::Arbitrary;
use kladde_store::Note;
use std::collections::HashMap;
use uuid::Uuid;
use yrs::{
    Any, Doc, Map, MapRef, ReadTxn, StateVector, Transact, TransactionMut, Xml, XmlElementPrelim,
    XmlFragment, XmlFragmentRef,
};

const KNOWN_IDS: u8 = 6;
const KINDS: [&str; 10] = [
    "workspace",
    "page",
    "row",
    "database",
    "chat",
    "index",
    "note",
    "drive",
    "folder",
    "file",
];
const BLOCK_TAGS: [&str; 4] = ["paragraph", "image", "file", "audio"];
const FILE_LINK: &str = "kladde-file:";
const NOTE_LINK: &str = "kladde:";
const HASH_TEXT: usize = 64;

#[derive(Arbitrary, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Id {
    Known(u8),
    Raw([u8; 16]),
}

impl Id {
    pub fn uuid(self) -> Uuid {
        match self {
            Id::Known(index) => v4([index % KNOWN_IDS + 1; 16]),
            Id::Raw(bytes) => Uuid::from_bytes(bytes),
        }
    }
}

#[derive(Arbitrary, Debug)]
pub enum Piece {
    Plain(String),
    Note(Id),
    File(Id),
}

#[derive(Arbitrary, Debug)]
pub enum Value {
    Null,
    Flag(bool),
    Int(i64),
    Float(f64),
    Text(String),
    Link(Id),
    Ids(Vec<Id>),
}

#[derive(Arbitrary, Debug)]
pub enum Hash {
    Of(u8),
    Raw(String),
}

#[derive(Arbitrary, Debug)]
pub struct Listed {
    id: Id,
    name: Option<String>,
    parts: Option<Vec<Id>>,
    hashes: Option<Vec<Hash>>,
}

#[derive(Arbitrary, Debug)]
pub struct Placed {
    id: Id,
    parent: Option<Id>,
    archived: Option<Value>,
    updated: Option<i64>,
    icon: Option<Id>,
    cover: Option<Id>,
}

#[derive(Arbitrary, Debug)]
pub struct Block {
    tag: u8,
    url: Option<Id>,
    text: String,
}

#[derive(Arbitrary, Debug)]
pub enum Field {
    Title(String),
    Text(Vec<Piece>),
    Property(String, Value),
    File(Listed),
    Version(Listed),
    Page(Placed),
    Block(Block),
}

#[derive(Arbitrary, Debug)]
pub enum Data {
    Fields(Vec<Field>),
    Raw(Vec<u8>),
}

#[derive(Arbitrary, Debug)]
pub struct Spec {
    pub id: Id,
    pub space: Id,
    pub kind: u8,
    pub title: String,
    pub body: Vec<Piece>,
    pub parent: Option<Id>,
    pub archived: bool,
    pub props: Option<String>,
    pub links: Vec<Id>,
    pub data: Data,
    pub rev: i64,
}

struct Roots {
    meta: MapRef,
    properties: MapRef,
    files: MapRef,
    versions: MapRef,
    pages: MapRef,
    blocks: XmlFragmentRef,
}

pub fn text_of(pieces: &[Piece]) -> String {
    pieces
        .iter()
        .map(|piece| match piece {
            Piece::Plain(text) => text.clone(),
            Piece::Note(id) => format!("{NOTE_LINK}{}", id.uuid()),
            Piece::File(id) => format!("{FILE_LINK}{}", id.uuid()),
        })
        .collect()
}

fn value_of(value: &Value) -> Any {
    match value {
        Value::Null => Any::Null,
        Value::Flag(flag) => Any::from(*flag),
        Value::Int(number) => Any::from(*number),
        Value::Float(number) => Any::from(*number),
        Value::Text(text) => Any::from(text.as_str()),
        Value::Link(id) => Any::from(format!("{FILE_LINK}{}", id.uuid())),
        Value::Ids(ids) => ids_of(ids),
    }
}

fn ids_of(ids: &[Id]) -> Any {
    Any::from(
        ids.iter()
            .map(|id| Any::from(id.uuid().to_string()))
            .collect::<Vec<_>>(),
    )
}

fn hash_of(hash: &Hash) -> Any {
    match hash {
        Hash::Of(byte) => Any::from(format!("{byte:02x}").repeat(HASH_TEXT / 2)),
        Hash::Raw(text) => Any::from(text.as_str()),
    }
}

fn file_link(id: Option<&Id>) -> Option<Any> {
    id.map(|id| Any::from(format!("{FILE_LINK}{}", id.uuid())))
}

impl Listed {
    fn entry(&self) -> Any {
        let hashes = self
            .hashes
            .as_ref()
            .map(|hashes| Any::from(hashes.iter().map(hash_of).collect::<Vec<_>>()));
        let entries = [
            ("name", self.name.as_deref().map(Any::from)),
            ("parts", self.parts.as_deref().map(ids_of)),
            ("sha256", hashes),
        ];

        map_of(entries)
    }
}

impl Placed {
    fn entry(&self) -> Any {
        let entries = [
            (
                "parent",
                self.parent.map(|id| Any::from(id.uuid().to_string())),
            ),
            ("archived", self.archived.as_ref().map(value_of)),
            ("updated", self.updated.map(Any::from)),
            ("icon", file_link(self.icon.as_ref())),
            ("cover", file_link(self.cover.as_ref())),
        ];

        map_of(entries)
    }
}

impl Block {
    fn add(&self, blocks: &XmlFragmentRef, txn: &mut TransactionMut) {
        let tag = BLOCK_TAGS[usize::from(self.tag) % BLOCK_TAGS.len()];
        let element = blocks.push_back(txn, XmlElementPrelim::empty(tag));

        if let Some(Any::String(url)) = file_link(self.url.as_ref()) {
            element.insert_attribute(txn, "url", url.as_ref());
        }

        element.insert_attribute(txn, "text", self.text.as_str());
    }
}

fn map_of<const N: usize>(entries: [(&str, Option<Any>); N]) -> Any {
    let fields: HashMap<String, Any> = entries
        .into_iter()
        .filter_map(|(key, value)| Some((key.to_string(), value?)))
        .collect();

    Any::from(fields)
}

fn add(roots: &Roots, txn: &mut TransactionMut, field: &Field) {
    match field {
        Field::Title(title) => {
            roots.meta.insert(txn, "title", title.as_str());
        }
        Field::Text(pieces) => {
            roots.meta.insert(txn, "text", text_of(pieces));
        }
        Field::Property(key, value) => {
            roots.properties.insert(txn, key.as_str(), value_of(value));
        }
        Field::File(file) => {
            roots
                .files
                .insert(txn, file.id.uuid().to_string(), file.entry());
        }
        Field::Version(version) => {
            roots
                .versions
                .insert(txn, version.id.uuid().to_string(), version.entry());
        }
        Field::Page(page) => {
            roots
                .pages
                .insert(txn, page.id.uuid().to_string(), page.entry());
        }
        Field::Block(block) => block.add(&roots.blocks, txn),
    }
}

pub fn update(fields: &[Field]) -> Vec<u8> {
    let doc = Doc::new();
    let roots = Roots {
        meta: doc.get_or_insert_map("meta"),
        properties: doc.get_or_insert_map("properties"),
        files: doc.get_or_insert_map("files"),
        versions: doc.get_or_insert_map("versions"),
        pages: doc.get_or_insert_map("pages"),
        blocks: doc.get_or_insert_xml_fragment("blocks"),
    };

    {
        let mut txn = doc.transact_mut();

        for field in fields {
            add(&roots, &mut txn, field);
        }
    }

    doc.transact()
        .encode_state_as_update_v1(&StateVector::default())
}

impl Spec {
    pub fn note(&self) -> Note {
        let data = match &self.data {
            Data::Fields(fields) => update(fields),
            Data::Raw(bytes) => bytes.clone(),
        };

        Note {
            id: self.id.uuid(),
            space: self.space.uuid(),
            kind: KINDS[usize::from(self.kind) % KINDS.len()].to_string(),
            title: self.title.clone(),
            body: text_of(&self.body),
            parent: self.parent.map(Id::uuid),
            archived: self.archived,
            props: self.props.clone().unwrap_or_else(|| "{}".to_string()),
            links: self.links.iter().map(|id| id.uuid()).collect(),
            data,
            rev: self.rev,
        }
    }
}
