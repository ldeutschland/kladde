use kladde_files::office::{OfficeText, office_text};
use std::io::{Cursor, Write};
use zip::{ZipWriter, write::SimpleFileOptions};

const ROOMY: usize = 4096;
const MAX_XML_DEPTH: usize = 128;
const GREETING: &str = "Grüße aus Köln";

fn office_file(parts: &[(&str, &str)]) -> Vec<u8> {
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));

    for (name, xml) in parts {
        writer
            .start_file(*name, SimpleFileOptions::default())
            .unwrap();
        writer.write_all(xml.as_bytes()).unwrap();
    }

    writer.finish().unwrap().into_inner()
}

fn text_of(parts: &[(&str, &str)], limit: usize) -> Option<OfficeText> {
    office_text(&office_file(parts), limit)
}

fn ready(text: &str) -> Option<OfficeText> {
    Some(OfficeText::Ready(text.into()))
}

fn slide(text: &str) -> String {
    format!(
        "<p:sld><p:cSld><p:spTree><p:sp><p:txBody><a:p><a:r><a:t>{text}</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:sld>"
    )
}

fn word_document(body: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><w:document><w:body>{body}</w:body></w:document>"
    )
}

fn word_paragraph(text: &str) -> String {
    word_document(&format!("<w:p><w:r><w:t>{text}</w:t></w:r></w:p>"))
}

#[test]
fn slides_are_read_in_slide_order_whatever_the_archive_order() {
    let (one, two, ten) = (slide("Eins"), slide("Zwei"), slide("Zehn"));
    let parts = [
        ("ppt/slides/slide10.xml", ten.as_str()),
        ("ppt/slides/slide2.xml", two.as_str()),
        ("ppt/slides/slide1.xml", one.as_str()),
    ];

    assert_eq!(text_of(&parts, ROOMY), ready("Eins\nZwei\nZehn\n"));
}

#[test]
fn word_spreadsheet_and_open_document_text_is_read_paragraph_by_paragraph() {
    let document = word_document(
        "<w:p><w:r><w:t>Erster</w:t></w:r><w:r><w:tab/><w:t>Absatz</w:t></w:r></w:p><w:p><w:r><w:t>Zweiter</w:t><w:br/><w:t>Absatz</w:t></w:r></w:p>",
    );

    assert_eq!(
        text_of(&[("word/document.xml", &document)], ROOMY),
        ready("Erster Absatz\nZweiter Absatz\n")
    );
    let sheet = "<worksheet><sheetData><row r=\"1\"><c r=\"A1\"><v>950</v></c><c r=\"B1\" t=\"inlineStr\"><is><t>bezahlt</t></is></c></row></sheetData></worksheet>";
    let strings =
        "<sst><si><t>Miete</t></si><si><r><t>Strom</t></r><r><t>kosten</t></r></si></sst>";

    assert_eq!(
        text_of(
            &[
                ("xl/worksheets/sheet1.xml", sheet),
                ("xl/sharedStrings.xml", strings)
            ],
            ROOMY
        ),
        ready("Miete\nStromkosten\n950\nbezahlt\n")
    );
    let content = "<office:document-content><office:body><office:text><text:h>Titel</text:h><text:p>Erste<text:s/>Zeile</text:p></office:text></office:body></office:document-content>";

    assert_eq!(
        text_of(&[("content.xml", content)], ROOMY),
        ready("Titel\nErste Zeile\n")
    );
}

#[test]
fn only_text_in_document_parts_is_read() {
    let (shown, hidden) = (slide("Folie"), slide("Versteckt"));
    let parts = [
        ("docProps/core.xml", hidden.as_str()),
        ("ppt/slideLayouts/slideLayout1.xml", hidden.as_str()),
        ("ppt/notesSlides/notesSlide1.xml", hidden.as_str()),
        ("ppt/slides/nested/slide2.xml", hidden.as_str()),
        ("ppt/slides/slide3.xml.rels", hidden.as_str()),
        ("word/document.xml.bak", hidden.as_str()),
        ("xl/worksheets/sheets/sheet1.xml", hidden.as_str()),
        ("ppt/slides/slide1.xml", shown.as_str()),
    ];

    assert_eq!(text_of(&parts, ROOMY), ready("Folie\n"));
    let document =
        word_document("<w:sectPr>Seitenformat</w:sectPr><w:p><w:r><w:t>Inhalt</w:t></w:r></w:p>");

    assert_eq!(
        text_of(&[("word/document.xml", &document)], ROOMY),
        ready("Inhalt\n")
    );
}

#[test]
fn entity_and_character_references_are_decoded() {
    let document = word_document(
        "<w:p><w:r><w:t>Fish &amp; Chips &lt;3 &gt; &quot;x&quot; &apos;y&apos; &#228;&#xE4;&#x1F600;</w:t></w:r></w:p><w:p><w:r><w:t><![CDATA[a &amp; <b>]]></w:t></w:r></w:p>",
    );

    assert_eq!(
        text_of(&[("word/document.xml", &document)], ROOMY),
        ready("Fish & Chips <3 > \"x\" 'y' ää😀\na &amp; <b>\n")
    );
}

#[test]
fn unknown_entities_doctypes_and_broken_xml_make_the_file_unreadable() {
    let unknown = word_paragraph("a&nbsp;b");
    let doctype = format!(
        "<!DOCTYPE w:document [<!ENTITY x \"Boom\">]>{}",
        word_paragraph("Text")
    );
    let broken = word_document("<w:p><w:r><w:t>offen</w:r></w:p>");

    for xml in [unknown, doctype, broken] {
        assert_eq!(
            text_of(&[("word/document.xml", &xml)], ROOMY),
            None,
            "{xml}"
        );
    }
}

#[test]
fn nesting_deeper_than_the_limit_makes_the_file_unreadable() {
    let nested = |depth: usize| format!("{}{}", "<x>".repeat(depth), "</x>".repeat(depth));

    assert_eq!(
        text_of(&[("content.xml", &nested(MAX_XML_DEPTH))], ROOMY),
        ready("")
    );
    assert_eq!(
        text_of(&[("content.xml", &nested(MAX_XML_DEPTH + 1))], ROOMY),
        None
    );
}

#[test]
fn the_limit_cuts_text_at_a_character_boundary_and_marks_it_partial() {
    let document = word_paragraph(GREETING);
    let parts = [("word/document.xml", document.as_str())];
    let partial = |text: &str| Some(OfficeText::Partial(text.into()));

    assert_eq!(text_of(&parts, 3), partial("Gr"));
    assert_eq!(text_of(&parts, 4), partial("Grü"));
    assert_eq!(text_of(&parts, ROOMY), ready(&format!("{GREETING}\n")));
    let (one, two) = (slide("Eins"), slide("Zwei"));
    let slides = [
        ("ppt/slides/slide1.xml", one.as_str()),
        ("ppt/slides/slide2.xml", two.as_str()),
    ];

    assert_eq!(text_of(&slides, "Eins\n".len()), partial("Eins\n"));
}

#[test]
fn text_that_fills_the_limit_exactly_is_read_completely() {
    let read = format!("{GREETING}\n");
    let document = word_paragraph(GREETING);
    let parts = [("word/document.xml", document.as_str())];

    assert_eq!(text_of(&parts, read.len()), ready(&read));
    assert_eq!(
        text_of(&parts, GREETING.len()),
        Some(OfficeText::Partial(GREETING.into()))
    );
    let (one, two) = (slide("Eins"), slide("Zwei"));
    let slides = [
        ("ppt/slides/slide1.xml", one.as_str()),
        ("ppt/slides/slide2.xml", two.as_str()),
    ];

    assert_eq!(
        text_of(&slides, "Eins\nZwei\n".len()),
        ready("Eins\nZwei\n")
    );
}

#[test]
fn a_file_that_is_no_zip_is_unreadable_and_a_zip_without_text_parts_is_unsupported() {
    for bytes in [&b""[..], b"PK\x03\x04kaputt", b"%PDF-1.7"] {
        assert_eq!(office_text(bytes, ROOMY), None, "{bytes:?}");
    }

    assert_eq!(text_of(&[], ROOMY), Some(OfficeText::Unsupported));
    assert_eq!(
        text_of(
            &[
                ("mimetype", "application/vnd.oasis.opendocument.text"),
                ("Pictures/bild.png", "png")
            ],
            ROOMY
        ),
        Some(OfficeText::Unsupported)
    );
}

#[test]
fn spreadsheet_cells_show_their_shared_text_once_and_never_its_index() {
    let strings = "<sst><si><t>Miete</t></si><si><t>Strom</t></si></sst>";
    let sheet = "<worksheet><sheetData><row r=\"1\"><c r=\"A1\" t=\"s\"><v>0</v></c><c r=\"B1\"><v>950</v></c><c r=\"C1\" t=\"s\"><v>1</v></c><c r=\"D1\" t=\"str\"><f>A1</f><v>Miete</v></c><c r=\"E1\" t=\"n\"><v>7</v></c></row></sheetData></worksheet>";

    assert_eq!(
        text_of(
            &[
                ("xl/worksheets/sheet1.xml", sheet),
                ("xl/sharedStrings.xml", strings)
            ],
            ROOMY
        ),
        ready("Miete\nStrom\n950\nMiete\n7\n")
    );
}
