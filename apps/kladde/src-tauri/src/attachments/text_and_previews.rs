use kladde_files::office::{OfficeText, office_text};
use kladde_store::drive_text::is_label;
use serde::Serialize;
use zeroize::Zeroizing;

pub const PREVIEW_EDGE: usize = 2400;
pub const THUMBNAIL_EDGE: usize = 256;
pub(super) const TEXT_LIMIT: usize = 1_048_576;
const MAX_FOUND_BOXES: usize = 64;
const MAX_FILE_BOXES: usize = 1000;
const MIN_LABEL_CONFIDENCE: f32 = 0.35;
const MAX_IMAGE_LABELS: usize = 12;
const LABEL_BUFFER_BYTES: usize = 4096;

unsafe extern "C" {
    fn kladde_file_preview(
        bytes: *const u8,
        length: usize,
        index: usize,
        pdf: bool,
        edge: usize,
        result: *mut std::ffi::c_void,
        copy: unsafe extern "C" fn(*mut std::ffi::c_void, *const u8, usize),
    ) -> usize;

    fn kladde_find_boxes(
        bytes: *const u8,
        length: usize,
        index: usize,
        pdf: bool,
        term: *const std::ffi::c_char,
        boxes: *mut f32,
        capacity: usize,
    ) -> usize;

    fn kladde_find_all(
        bytes: *const u8,
        length: usize,
        pdf: bool,
        term: *const std::ffi::c_char,
        known: *const u8,
        known_length: usize,
        known_pages: usize,
        places: *mut u32,
        boxes: *mut f32,
        capacity: usize,
    ) -> usize;

    fn kladde_recognize(
        bytes: *const u8,
        length: usize,
        pdf: bool,
        buffer: *mut u8,
        capacity: usize,
        written: *mut usize,
    ) -> i32;

    fn kladde_restrict_image_types();

    fn kladde_image_labels(
        bytes: *const u8,
        length: usize,
        minimum: f32,
        limit: usize,
        buffer: *mut u8,
        capacity: usize,
    ) -> usize;
}

pub fn restrict_image_types() {
    unsafe { kladde_restrict_image_types() }
}

pub fn is_pdf(bytes: &[u8]) -> bool {
    bytes[..bytes.len().min(1024)]
        .windows(5)
        .any(|w| w == b"%PDF-")
}

pub type JpegCopy = unsafe extern "C" fn(*mut std::ffi::c_void, *const u8, usize);

pub(super) unsafe extern "C" fn copy_bytes(
    result: *mut std::ffi::c_void,
    data: *const u8,
    len: usize,
) {
    if !data.is_null() && len > 0 {
        let jpeg = unsafe { std::slice::from_raw_parts(data, len) };

        unsafe { &mut *result.cast::<Vec<u8>>() }.extend_from_slice(jpeg);
    }
}

pub fn jpeg_preview(
    render: impl FnOnce(*mut std::ffi::c_void, JpegCopy) -> usize,
) -> Option<(usize, Vec<u8>)> {
    let mut jpeg = Vec::new();
    let pages = render((&raw mut jpeg).cast(), copy_bytes);

    if pages == 0 || jpeg.is_empty() {
        return None;
    }

    Some((pages, jpeg))
}

pub fn as_base64(preview: Option<(usize, Vec<u8>)>) -> Option<(usize, String)> {
    use base64::{Engine, engine::general_purpose::STANDARD};

    preview.map(|(pages, jpeg)| (pages, STANDARD.encode(jpeg)))
}

pub fn preview_jpeg(bytes: &[u8], index: usize, edge: usize) -> Option<(usize, Vec<u8>)> {
    jpeg_preview(|result, copy| unsafe {
        kladde_file_preview(
            bytes.as_ptr(),
            bytes.len(),
            index,
            is_pdf(bytes),
            edge,
            result,
            copy,
        )
    })
}

pub fn preview(bytes: &[u8], index: usize, edge: usize) -> Option<(usize, String)> {
    as_base64(preview_jpeg(bytes, index, edge))
}

pub fn image_labels(bytes: &[u8]) -> Vec<String> {
    let mut buffer = [0u8; LABEL_BUFFER_BYTES];
    let written = unsafe {
        kladde_image_labels(
            bytes.as_ptr(),
            bytes.len(),
            MIN_LABEL_CONFIDENCE,
            MAX_IMAGE_LABELS,
            buffer.as_mut_ptr(),
            buffer.len(),
        )
    };

    let Some(text) = buffer
        .get(..written)
        .and_then(|found| std::str::from_utf8(found).ok())
    else {
        return Vec::new();
    };

    let mut labels: Vec<String> = Vec::new();

    for label in text.lines().filter(|label| is_label(label)) {
        if labels.len() < MAX_IMAGE_LABELS && !labels.iter().any(|kept| kept == label) {
            labels.push(label.to_string());
        }
    }

    labels
}

pub type FoundBox = [f32; 4];

pub fn boxes_found(
    term: &str,
    find: impl FnOnce(*const std::ffi::c_char, *mut f32, usize) -> usize,
) -> Vec<FoundBox> {
    let Ok(term) = std::ffi::CString::new(term) else {
        return Vec::new();
    };

    let mut boxes = [[0f32; 4]; MAX_FOUND_BOXES];
    let count = find(term.as_ptr(), boxes.as_mut_ptr().cast(), MAX_FOUND_BOXES);

    boxes[..count.min(MAX_FOUND_BOXES)]
        .iter()
        .filter_map(|found| inside_page(*found))
        .collect()
}

pub fn found_boxes(bytes: &[u8], index: usize, term: &str) -> Vec<FoundBox> {
    boxes_found(term, |term, boxes, capacity| unsafe {
        kladde_find_boxes(
            bytes.as_ptr(),
            bytes.len(),
            index,
            is_pdf(bytes),
            term,
            boxes,
            capacity,
        )
    })
}

#[derive(Serialize)]
pub struct FoundMatch {
    page: u32,
    boxes: Vec<FoundBox>,
}

pub struct IndexedText<'a> {
    pub text: &'a str,
    pub pages: usize,
}

pub struct MatchSlots {
    pub term: *const std::ffi::c_char,
    pub places: *mut u32,
    pub boxes: *mut f32,
    pub capacity: usize,
}

pub fn matches_found(term: &str, find: impl FnOnce(MatchSlots) -> usize) -> Vec<FoundMatch> {
    let Ok(term) = std::ffi::CString::new(term) else {
        return Vec::new();
    };

    let mut places = vec![[0u32; 2]; MAX_FILE_BOXES];
    let mut boxes = vec![[0f32; 4]; MAX_FILE_BOXES];
    let slots = MatchSlots {
        term: term.as_ptr(),
        places: places.as_mut_ptr().cast(),
        boxes: boxes.as_mut_ptr().cast(),
        capacity: MAX_FILE_BOXES,
    };

    let count = find(slots).min(MAX_FILE_BOXES);

    grouped(&places[..count], &boxes[..count])
}

pub fn found_matches(bytes: &[u8], term: &str, indexed: &IndexedText) -> Vec<FoundMatch> {
    matches_found(term, |slots| unsafe {
        kladde_find_all(
            bytes.as_ptr(),
            bytes.len(),
            is_pdf(bytes),
            slots.term,
            indexed.text.as_ptr(),
            indexed.text.len(),
            indexed.pages,
            slots.places,
            slots.boxes,
            slots.capacity,
        )
    })
}

fn grouped(places: &[[u32; 2]], boxes: &[FoundBox]) -> Vec<FoundMatch> {
    let mut found: Vec<(u32, FoundMatch)> = Vec::new();

    for (&[page, number], &found_box) in places.iter().zip(boxes) {
        if found.last().is_none_or(|(last, _)| *last != number) {
            let boxes = Vec::new();

            found.push((number, FoundMatch { page, boxes }));
        }

        if let (Some(inside), Some((_, current))) = (inside_page(found_box), found.last_mut()) {
            current.boxes.push(inside);
        }
    }

    found.into_iter().map(|(_, found)| found).collect()
}

fn inside_page([x, y, width, height]: FoundBox) -> Option<FoundBox> {
    if ![x, y, width, height].iter().all(|v| v.is_finite()) {
        return None;
    }

    let (left, top) = (x.clamp(0.0, 1.0), y.clamp(0.0, 1.0));
    let right = (x + width).clamp(0.0, 1.0);
    let bottom = (y + height).clamp(0.0, 1.0);

    (right > left && bottom > top).then_some([left, top, right - left, bottom - top])
}

pub struct Extraction {
    pub status: &'static str,
    pub text: Zeroizing<String>,
}

impl Extraction {
    pub(crate) fn new(status: &'static str, text: String) -> Self {
        Self {
            status,
            text: Zeroizing::new(text.replace(['\0', '\u{1e}', '\u{1f}'], " ")),
        }
    }
}

pub fn extract(bytes: &[u8], name: &str) -> Extraction {
    if bytes.starts_with(b"PK\x03\x04") {
        return office(bytes).unwrap_or_else(|| Extraction::new("unreadable", String::new()));
    }

    let pdf = is_pdf(bytes);

    if !pdf
        && let Ok(text) = std::str::from_utf8(bytes)
        && text.chars().all(|c| !c.is_control() || c.is_whitespace())
    {
        let end = text.floor_char_boundary(TEXT_LIMIT.min(text.len()));
        let status = if end < text.len() { "partial" } else { "ready" };

        return Extraction::new(
            status,
            text[..end].trim_start_matches('\u{feff}').to_owned(),
        );
    }

    let mut buffer = Zeroizing::new(vec![0; TEXT_LIMIT]);
    let mut length = 0;
    let result = unsafe {
        kladde_recognize(
            bytes.as_ptr(),
            bytes.len(),
            pdf,
            buffer.as_mut_ptr(),
            buffer.len(),
            &mut length,
        )
    };

    let status = match result {
        0 => "ready",
        1 => "partial",
        -2 if !name.to_lowercase().ends_with(".pdf") => "unsupported",
        _ => "unreadable",
    };

    let Some(text) = buffer
        .get(..length)
        .and_then(|b| std::str::from_utf8(b).ok())
    else {
        return Extraction::new("unreadable", String::new());
    };

    Extraction::new(status, text.to_owned())
}

fn office(bytes: &[u8]) -> Option<Extraction> {
    Some(match office_text(bytes, TEXT_LIMIT)? {
        OfficeText::Ready(text) => Extraction::new("ready", text),
        OfficeText::Partial(text) => Extraction::new("partial", text),
        OfficeText::Unsupported => Extraction::new("unsupported", String::new()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::{Engine, engine::general_purpose::STANDARD};

    const WIDTH: u32 = 600;
    const HEIGHT: u32 = 400;
    const BITMAP_HEADER: u32 = 54;
    const FONT: &str = "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>";
    const WORD_BOX: FoundBox = [0.307, 0.088, 0.116, 0.035];
    const NO_INDEX: IndexedText = IndexedText { text: "", pages: 0 };

    fn bitmap() -> Vec<u8> {
        let pixels = WIDTH * HEIGHT * 3;
        let mut bytes = b"BM".to_vec();

        bytes.extend((BITMAP_HEADER + pixels).to_le_bytes());
        bytes.extend([0; 4]);
        bytes.extend(BITMAP_HEADER.to_le_bytes());
        bytes.extend(40u32.to_le_bytes());
        bytes.extend(WIDTH.to_le_bytes());
        bytes.extend(HEIGHT.to_le_bytes());
        bytes.extend(1u16.to_le_bytes());
        bytes.extend(24u16.to_le_bytes());
        bytes.extend([0; 24]);
        bytes.extend(std::iter::repeat_n(200u8, pixels as usize));

        bytes
    }

    fn jpeg_size(jpeg: &[u8]) -> (usize, usize) {
        let frame = jpeg
            .windows(2)
            .position(|w| w[0] == 0xff && matches!(w[1], 0xc0 | 0xc2))
            .unwrap();
        let size = |at: usize| usize::from(u16::from_be_bytes([jpeg[at], jpeg[at + 1]]));

        (size(frame + 7), size(frame + 5))
    }

    fn longest_edge(jpeg: &[u8]) -> usize {
        let (width, height) = jpeg_size(jpeg);

        width.max(height)
    }

    fn stream(dictionary: &str, content: &[u8]) -> Vec<u8> {
        let mut body =
            format!("<< {dictionary} /Length {} >>\nstream\n", content.len()).into_bytes();

        body.extend(content);
        body.extend(b"\nendstream");

        body
    }

    fn page_object(contents: usize, rotate: u32, resources: &str) -> Vec<u8> {
        format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Rotate {rotate} /Resources << {resources} >> /Contents {contents} 0 R >>"
        )
        .into_bytes()
    }

    fn assembled(objects: &[Vec<u8>]) -> Vec<u8> {
        let mut pdf = b"%PDF-1.4\n".to_vec();
        let mut offsets = Vec::new();

        for (number, body) in (1..).zip(objects) {
            offsets.push(pdf.len());
            pdf.extend(format!("{number} 0 obj\n").bytes());
            pdf.extend(body);
            pdf.extend(b"\nendobj\n");
        }

        let table = pdf.len();
        let size = objects.len() + 1;

        pdf.extend(format!("xref\n0 {size}\n0000000000 65535 f \n").bytes());

        for offset in offsets {
            pdf.extend(format!("{offset:010} 00000 n \n").bytes());
        }

        pdf.extend(
            format!("trailer\n<< /Size {size} /Root 1 0 R >>\nstartxref\n{table}\n%%EOF\n").bytes(),
        );

        pdf
    }

    fn document(pages: usize, mut objects: Vec<Vec<u8>>) -> Vec<u8> {
        let kids: Vec<String> = (0..pages).map(|at| format!("{} 0 R", 4 + 2 * at)).collect();
        let mut all = vec![
            b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
            format!(
                "<< /Type /Pages /Kids [{}] /Count {pages} >>",
                kids.join(" ")
            )
            .into_bytes(),
        ];

        all.append(&mut objects);

        assembled(&all)
    }

    fn text_pages_pdf(texts: &[&str], rotate: u32) -> Vec<u8> {
        let mut objects = vec![FONT.as_bytes().to_vec()];

        for (at, text) in texts.iter().enumerate() {
            let content = format!("BT /F1 24 Tf 72 700 Td ({text}) Tj ET");

            objects.push(page_object(5 + 2 * at, rotate, "/Font << /F1 3 0 R >>"));
            objects.push(stream("", content.as_bytes()));
        }

        document(texts.len(), objects)
    }

    fn text_pdf(rotate: u32) -> Vec<u8> {
        text_pages_pdf(&["Rechnung Betrag 4711"], rotate)
    }

    fn scanned_pdf(jpeg: &[u8]) -> Vec<u8> {
        let (width, height) = jpeg_size(jpeg);
        let image = format!(
            "/Type /XObject /Subtype /Image /Width {width} /Height {height} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode"
        );

        document(
            1,
            vec![
                stream(&image, jpeg),
                page_object(5, 0, "/XObject << /Im1 3 0 R >>"),
                stream("", b"q 612 0 0 792 0 0 cm /Im1 Do Q"),
            ],
        )
    }

    fn photo() -> Vec<u8> {
        let (_, jpeg) = preview(&text_pdf(0), 0, PREVIEW_EDGE).unwrap();

        STANDARD.decode(jpeg).unwrap()
    }

    fn pages_and_boxes(found: &[FoundMatch]) -> Vec<(u32, usize)> {
        found
            .iter()
            .map(|found| (found.page, found.boxes.len()))
            .collect()
    }

    fn assert_near(found: &[FoundBox], expected: FoundBox, tolerance: f32) {
        assert_eq!(found.len(), 1, "{found:?}");
        let close = found[0]
            .iter()
            .zip(expected)
            .all(|(value, wanted)| (value - wanted).abs() < tolerance);
        assert!(close, "{found:?} is not near {expected:?}");
    }

    #[test]
    fn the_found_word_is_boxed_on_the_page_as_shown() {
        let word = WORD_BOX;

        assert_near(&found_boxes(&text_pdf(0), 0, "betrag"), word, 0.02);
        let turned = [1.0 - word[1] - word[3], word[0], word[3], word[2]];

        assert_near(&found_boxes(&text_pdf(90), 0, "BETRAG"), turned, 0.02);
        assert!(found_boxes(&text_pdf(0), 0, "fehlt").is_empty());
        assert!(found_boxes(&text_pdf(0), 1, "betrag").is_empty());
    }

    #[test]
    fn the_found_word_is_boxed_in_a_photo_by_text_recognition() {
        assert_near(&found_boxes(&photo(), 0, "Betrag"), WORD_BOX, 0.04);
    }

    #[test]
    fn boxes_of_one_match_stay_together_and_an_empty_box_marks_only_its_page() {
        let line = [0.25, 0.5, 0.25, 0.125];
        let next_line = [0.25, 0.625, 0.5, 0.125];
        let nothing = [0.0, 1.0, 0.0, 0.0];
        let places = [[0, 0], [0, 0], [2, 1], [5, 2]];
        let found = grouped(&places, &[line, next_line, line, nothing]);

        assert_eq!(pages_and_boxes(&found), [(0, 2), (2, 1), (5, 0)]);
        assert_eq!(found[0].boxes, [line, next_line]);
    }

    #[test]
    fn every_match_in_a_pdf_is_found_on_its_page() {
        let pdf = text_pages_pdf(
            &[
                "Rechnung Betrag 4711",
                "Nichts zu sehen",
                "Betrag hier und betrag dort",
            ],
            0,
        );
        let found = found_matches(&pdf, "betrag", &NO_INDEX);

        assert_eq!(pages_and_boxes(&found), [(0, 1), (2, 1), (2, 1)]);
        assert_near(&found[0].boxes, WORD_BOX, 0.02);
        assert_eq!(
            pages_and_boxes(&found_matches(&pdf, "BETRÄG", &NO_INDEX)),
            pages_and_boxes(&found)
        );
        assert!(found_matches(&pdf, "fehlt", &NO_INDEX).is_empty());
    }

    #[test]
    fn indexed_pages_are_searched_only_where_the_index_names_the_word() {
        let pdf = text_pages_pdf(
            &["Rechnung Betrag 4711", "Nichts zu sehen", "Betrag hier"],
            0,
        );
        let index = IndexedText {
            text: "Rechnung Betrag 4711\u{c}Nichts zu sehen\u{c}Anderes",
            pages: 3,
        };

        let partial = IndexedText {
            text: "Rechnung",
            pages: 1,
        };

        assert_eq!(
            pages_and_boxes(&found_matches(&pdf, "betrag", &index)),
            [(0, 1)]
        );
        assert_eq!(
            pages_and_boxes(&found_matches(&pdf, "betrag", &partial)),
            [(2, 1)]
        );
    }

    #[test]
    fn a_scanned_page_is_recognized_where_the_index_names_the_word() {
        let scan = scanned_pdf(&photo());
        let index = IndexedText {
            text: "Rechnung Betrag 4711\n",
            pages: 1,
        };

        let found = found_matches(&scan, "betrag", &index);

        assert!(found_matches(&scan, "betrag", &NO_INDEX).is_empty());
        assert_eq!(pages_and_boxes(&found), [(0, 1)]);
        assert_near(&found[0].boxes, WORD_BOX, 0.04);
    }

    #[test]
    fn a_photo_is_recognized_unless_its_index_lacks_the_word() {
        let photo = photo();
        let empty = IndexedText { text: "", pages: 1 };
        let found = found_matches(&photo, "betrag", &NO_INDEX);

        assert_eq!(pages_and_boxes(&found), [(0, 1)]);
        assert_near(&found[0].boxes, WORD_BOX, 0.04);
        assert!(found_matches(&photo, "betrag", &empty).is_empty());
    }

    #[test]
    fn a_word_only_the_index_knows_still_points_to_its_page() {
        let index = IndexedText {
            text: "Rechnung Betrag 4711 Fußnote\n",
            pages: 1,
        };

        assert_eq!(
            pages_and_boxes(&found_matches(&photo(), "Fußnote", &index)),
            [(0, 0)]
        );
    }

    #[test]
    fn a_thumbnail_is_scaled_down_and_a_preview_is_not() {
        let image = bitmap();
        let edge_of = |edge| {
            let (pages, jpeg) = preview(&image, 0, edge).unwrap();

            assert_eq!(pages, 1);

            longest_edge(&STANDARD.decode(jpeg).unwrap())
        };

        assert_eq!(edge_of(THUMBNAIL_EDGE), THUMBNAIL_EDGE);
        assert_eq!(edge_of(PREVIEW_EDGE), WIDTH as usize);
        assert!(preview(&image, 0, PREVIEW_EDGE + 1).is_none());
        assert!(preview(&image, 0, 0).is_none());
    }
}
