#![no_main]
use arbitrary::Arbitrary;
use kladde_files::office::{OfficeText, office_text};
use libfuzzer_sys::fuzz_target;
use std::io::{Cursor, Write};
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

const TAGS: [&str; 14] = [
    "w:t", "w:p", "t", "v", "p", "h", "si", "c", "tab", "br", "s", "text:p", "a:t", "row",
];
const ENTITIES: [&str; 7] = ["amp", "lt", "gt", "quot", "apos", "nbsp", "x"];
const LIMIT_STEP: usize = 64;

#[derive(Arbitrary, Debug)]
enum Name {
    Document,
    SharedStrings,
    Content,
    Slide(u8),
    Sheet(u8),
    Other(String),
}

#[derive(Arbitrary, Debug)]
enum Node {
    Open(u8),
    Close(u8),
    Empty(u8),
    Text(String),
    Data(String),
    Entity(u8),
    Character(u32),
    Doctype,
}

#[derive(Arbitrary, Debug)]
enum Xml {
    Raw(String),
    Nodes(Vec<Node>),
}

#[derive(Arbitrary, Debug)]
struct Part {
    name: Name,
    deflate: bool,
    xml: Xml,
}

#[derive(Arbitrary, Debug)]
enum Input {
    Archive { limit: u8, parts: Vec<Part> },
    Raw { limit: u8, bytes: Vec<u8> },
}

fn tag(index: u8) -> &'static str {
    TAGS[usize::from(index) % TAGS.len()]
}

fn name_of(name: &Name) -> String {
    match name {
        Name::Document => "word/document.xml".into(),
        Name::SharedStrings => "xl/sharedStrings.xml".into(),
        Name::Content => "content.xml".into(),
        Name::Slide(number) => format!("ppt/slides/slide{number}.xml"),
        Name::Sheet(number) => format!("xl/worksheets/sheet{number}.xml"),
        Name::Other(name) => name.clone(),
    }
}

fn node_text(node: &Node) -> String {
    match node {
        Node::Open(index) => format!("<{}>", tag(*index)),
        Node::Close(index) => format!("</{}>", tag(*index)),
        Node::Empty(index) => format!("<{}/>", tag(*index)),
        Node::Text(text) => text.replace(['<', '&'], " "),
        Node::Data(text) => format!("<![CDATA[{}]]>", text.replace("]]>", "")),
        Node::Entity(index) => format!("&{};", ENTITIES[usize::from(*index) % ENTITIES.len()]),
        Node::Character(code) => format!("&#{code};"),
        Node::Doctype => "<!DOCTYPE x>".into(),
    }
}

fn xml_of(xml: &Xml) -> String {
    match xml {
        Xml::Raw(text) => text.clone(),
        Xml::Nodes(nodes) => nodes.iter().map(node_text).collect(),
    }
}

fn archive(parts: &[Part]) -> Option<Vec<u8>> {
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));

    for part in parts {
        let method = if part.deflate {
            CompressionMethod::Deflated
        } else {
            CompressionMethod::Stored
        };

        let options = SimpleFileOptions::default().compression_method(method);

        writer.start_file(name_of(&part.name), options).ok()?;
        writer.write_all(xml_of(&part.xml).as_bytes()).ok()?;
    }

    writer.finish().ok().map(Cursor::into_inner)
}

fn check(bytes: &[u8], limit: u8) {
    let limit = 1 + usize::from(limit) * LIMIT_STEP;

    match office_text(bytes, limit) {
        Some(OfficeText::Ready(text)) => assert!(text.len() <= limit),
        Some(OfficeText::Partial(text)) => assert!(text.len() <= limit),
        Some(OfficeText::Unsupported) | None => {}
    }
}

fuzz_target!(|input: Input| match input {
    Input::Archive { limit, parts } => {
        if let Some(bytes) = archive(&parts) {
            check(&bytes, limit);
        }
    }
    Input::Raw { limit, bytes } => check(&bytes, limit),
});
