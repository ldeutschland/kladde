use quick_xml::{
    Reader,
    events::{BytesEnd, BytesStart, Event},
};

use std::io::{Cursor, Read};

const XML_LIMIT: u64 = 16 * 1024 * 1024;
const MAX_OFFICE_PARTS: usize = 4096;
const MAX_XML_DEPTH: usize = 128;

#[derive(Debug, PartialEq, Eq)]
pub enum OfficeText {
    Ready(String),
    Partial(String),
    Unsupported,
}

fn office_text_part(name: &str) -> bool {
    matches!(
        name,
        "word/document.xml" | "xl/sharedStrings.xml" | "content.xml"
    ) || (name.starts_with("ppt/slides/slide") || name.starts_with("xl/worksheets/sheet"))
        && name.ends_with(".xml")
        && name.matches('/').count() == 2
}

pub fn office_text(bytes: &[u8], limit: usize) -> Option<OfficeText> {
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).ok()?;

    if archive.len() > MAX_OFFICE_PARTS {
        return None;
    }

    let mut parts: Vec<_> = archive
        .file_names_raw()
        .filter_map(|name| std::str::from_utf8(name).ok())
        .filter(|name| office_text_part(name))
        .map(str::to_owned)
        .collect();
    if parts.is_empty() {
        return Some(OfficeText::Unsupported);
    }

    parts.sort_by(|a, b| a.len().cmp(&b.len()).then(a.cmp(b)));
    let mut output = String::new();
    let mut remaining = XML_LIMIT;

    for name in parts {
        let file = archive.by_name(&name).ok()?;

        if file.size() > remaining {
            return Some(OfficeText::Partial(output));
        }

        let mut xml = String::new();

        file.take(remaining + 1).read_to_string(&mut xml).ok()?;
        remaining = remaining.checked_sub(xml.len() as u64)?;

        if !append_xml_text(&xml, &mut output, limit)? {
            return Some(OfficeText::Partial(output));
        }
    }

    Some(OfficeText::Ready(output))
}

#[derive(Default)]
struct TextScan {
    depth: usize,
    text_depth: Option<usize>,
    in_shared_string_cell: bool,
}

fn refers_to_shared_string(cell: &BytesStart) -> bool {
    cell.try_get_attribute("t")
        .ok()
        .flatten()
        .is_some_and(|kind| kind.value.as_ref() == "s")
}

impl TextScan {
    fn start(&mut self, element: &BytesStart) -> Option<()> {
        let name = element.local_name();

        if name.as_ref() == "c" {
            self.in_shared_string_cell = refers_to_shared_string(element);
        }

        let holds_text = match name.as_ref() {
            "t" | "p" | "h" => true,
            "v" => !self.in_shared_string_cell,
            _ => false,
        };

        self.open(holds_text)
    }

    fn end(&mut self, element: &BytesEnd, output: &mut String) -> Option<()> {
        let name = element.local_name();
        let cell = name.as_ref() == "c";
        let ends_line =
            matches!(name.as_ref(), "p" | "h" | "si") || (cell && !self.in_shared_string_cell);

        if cell {
            self.in_shared_string_cell = false;
        }

        self.close(ends_line, output)
    }

    fn open(&mut self, holds_text: bool) -> Option<()> {
        self.depth += 1;

        if self.depth > MAX_XML_DEPTH {
            return None;
        }

        if self.text_depth.is_none() && holds_text {
            self.text_depth = Some(self.depth);
        }

        Some(())
    }

    fn close(&mut self, ends_line: bool, output: &mut String) -> Option<()> {
        if ends_line {
            output.push('\n');
        }

        if self.text_depth == Some(self.depth) {
            self.text_depth = None;
        }

        self.depth = self.depth.checked_sub(1)?;

        Some(())
    }

    fn in_text(&self) -> bool {
        self.text_depth.is_some()
    }
}

fn append_xml_text(xml: &str, output: &mut String, limit: usize) -> Option<bool> {
    let mut reader = Reader::from_str(xml);
    let mut scan = TextScan::default();

    loop {
        match reader.read_event().ok()? {
            Event::Start(e) => scan.start(&e)?,
            Event::End(e) => scan.end(&e, output)?,
            Event::Empty(e) if matches!(e.local_name().as_ref(), "tab" | "br" | "s") => {
                output.push(' ')
            }
            Event::Text(t) if scan.in_text() => output.push_str(&t.xml10_content()),
            Event::CData(t) if scan.in_text() => output.push_str(&t.xml10_content()),
            Event::GeneralRef(r) if scan.in_text() => push_reference(&r, output)?,
            Event::DocType(_) => return None,
            Event::Eof => return Some(true),
            _ => {}
        }

        if output.len() > limit {
            output.truncate(output.floor_char_boundary(limit));

            return Some(false);
        }
    }
}

fn push_reference(reference: &quick_xml::events::BytesRef, output: &mut String) -> Option<()> {
    if let Some(c) = reference.resolve_char_ref().ok()? {
        output.push(c);
    } else {
        output.push_str(quick_xml::escape::resolve_xml_entity(
            &reference.xml10_content(),
        )?);
    }

    Some(())
}
