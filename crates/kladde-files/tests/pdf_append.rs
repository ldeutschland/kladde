use flate2::{Compression, write::ZlibEncoder};
use kladde_files::pdf::{PageChange, Unreadable, appended};
use std::{
    io::Write,
    time::{Duration, Instant},
};

const HEADER: &[u8] = b"%PDF-1.7\n";
const END_MARKER: &[u8] = b"\n%%EOF";
const START_KEYWORD: &[u8] = b"startxref";
const CLASSIC_TABLE: &[u8] = b"xref\n0 5\n";
const CATALOG: &[u8] = b"<< /Type /Catalog /Pages 2 0 R >>";
const TWO_PAGES: &[u8] = b"<< /Type /Pages /Kids [3 0 R 4 0 R] /Count 2 /MediaBox [0 0 200 100] >>";
const TURNED_TREE: &[u8] = b"<< /Type /Pages /Kids [3 0 R 4 0 R] /Count 2 /Rotate 90 >>";
const UPRIGHT_PAGE: &[u8] = b"<< /Type /Page /Parent 2 0 R >>";
const TURNED_PAGE: &[u8] = b"<< /Type /Page /Parent 2 0 R /Rotate 90 >>";
const UPSIDE_DOWN_PAGE: &[u8] = b"<< /Type /Page /Parent 2 0 R /Rotate 180 >>";
const REPEATED_ROTATE_PAGE: &[u8] = b"<< /Type /Page /Parent 2 0 R /Rotate 90 /Rotate 180 >>";
const ROTATE_KEY: &[u8] = b"/Rotate";
const NESTED_ROOT: &[u8] = b"<< /Type /Pages /Kids [3 0 R 6 0 R] /Count 3 >>";
const NESTED_BRANCH: &[u8] = b"<< /Type /Pages /Parent 2 0 R /Kids [4 0 R 5 0 R] /Count 2 /MediaBox [0 0 300 400] /Rotate 180 >>";
const BRANCH_PAGE: &[u8] = b"<< /Type /Page /Parent 3 0 R >>";
const UPRIGHT_BRANCH_PAGE: &[u8] = b"<< /Type /Page /Parent 3 0 R /Rotate 0 >>";
const NOTED_PAGE: &[u8] = b"<< /Type /Page /Parent 2 0 R /Annots [5 0 R] >>";
const NOTE: &[u8] = b"<< /Type /Annot /Subtype /Text /Rect [0 0 5 5] >>";
const MARKED_TREE: &[u8] = b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>";
const MARKED_PAGE: &[u8] = b"<< /Type /Page /Parent 2 0 R /Annots [4 0 R] >>";
const INK: &[u8] =
    b"<< /Type /Annot /Subtype /Ink /P 3 0 R /Rect [0 0 10 10] /AP << /N 5 0 R >> /Popup 6 0 R >>";
const POPUP: &[u8] = b"<< /Type /Annot /Subtype /Popup /Parent 4 0 R >>";
const STROKE: &[u8] = b"0 0 m 10 10 l S";
const APPEARANCE: &str = "/Type /XObject /Subtype /Form /BBox [0 0 10 10]";
const PAGE_TREE: usize = 2;
const FIRST_PAGE: usize = 3;
const SECOND_PAGE: usize = 4;
const OBJECT_STREAM: usize = 5;
const XREF_STREAM: usize = 6;
const CLASSIC_SIZE: usize = 5;
const STREAMED_SIZE: usize = 7;
const FIRST_MARK: usize = 4;
const PAGE_COUNT: usize = 2;
const QUARTER: i64 = 90;
const HALF: i64 = 180;
const FULL: i64 = 360;
const HUGE_TURN: i64 = i64::MAX - i64::MAX % QUARTER - QUARTER;
const ROW: usize = 7;
const PNG_UP: u8 = 2;
const FLATE: &str = "/Filter /FlateDecode";
const PNG_PARMS: &str = "/Filter /FlateDecode /DecodeParms << /Predictor 12 /Columns 7 >>";
const PREV_PLACEHOLDER: &[u8] = b"/Prev 0000000000 ";
const MEBIBYTE: usize = 1 << 20;
const MAX_DECODED: usize = 64 * MEBIBYTE;
const SECTION_PADDING: usize = 44 * MEBIBYTE;
const MAX_SECTIONS: usize = 64;
const MAX_TREE_DEPTH: usize = 64;
const TAIL_SEARCH: usize = 4096;
const SHALLOW: usize = 8;
const SHORT_MARK_CHAIN: usize = 3;
const LONG_MARK_CHAIN: usize = 40;
const FAR_BEYOND_ANY_LIMIT: usize = 100_000;
const EMPTY_NODE: &str = "<</Type/Pages/Kids[]/Count 0>>";
const ALIASES: usize = 64;
const ALIASED_KEYS: usize = 4000;
const READ_TIME_LIMIT: Duration = Duration::from_secs(1);
const WIDE_NODES: usize = 40_000;
const ALLOWED_SLOWDOWN: u32 = 4;

type Encoder = fn(&[u8]) -> Vec<u8>;

struct Body {
    bytes: Vec<u8>,
    offsets: Vec<(usize, usize)>,
}

impl Body {
    fn new() -> Self {
        Self {
            bytes: HEADER.to_vec(),
            offsets: Vec::new(),
        }
    }

    fn add(&mut self, num: usize, content: &[u8]) {
        self.offsets.push((num, self.bytes.len()));
        self.bytes
            .extend_from_slice(format!("{num} 0 obj\n").as_bytes());
        self.bytes.extend_from_slice(content);
        self.bytes.extend_from_slice(b"\nendobj\n");
    }

    fn offset_of(&self, wanted: usize) -> usize {
        self.offsets
            .iter()
            .find(|(num, _)| *num == wanted)
            .map(|(_, offset)| *offset)
            .unwrap()
    }
}

fn finished(mut bytes: Vec<u8>, start: usize) -> Vec<u8> {
    bytes.extend_from_slice(format!("startxref\n{start}\n%%EOF\n").as_bytes());

    bytes
}

fn classic_with(objects: &[&[u8]], trailer: &str) -> Vec<u8> {
    let mut body = Body::new();

    for (index, object) in objects.iter().enumerate() {
        body.add(index + 1, object);
    }

    let start = body.bytes.len();
    let size = objects.len() + 1;
    let mut bytes = body.bytes;

    bytes.extend_from_slice(format!("xref\n0 {size}\n0000000000 65535 f\r\n").as_bytes());

    for (_, offset) in body.offsets {
        bytes.extend_from_slice(format!("{offset:010} 00000 n\r\n").as_bytes());
    }

    bytes.extend_from_slice(
        format!("trailer\n<< /Size {size} /Root 1 0 R {trailer}>>\n").as_bytes(),
    );

    finished(bytes, start)
}

fn classic(objects: &[&[u8]]) -> Vec<u8> {
    classic_with(objects, "")
}

fn two_pages() -> Vec<u8> {
    classic(&[CATALOG, TWO_PAGES, UPRIGHT_PAGE, TURNED_PAGE])
}

fn deflated(data: &[u8]) -> Vec<u8> {
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::fast());

    encoder.write_all(data).unwrap();

    encoder.finish().unwrap()
}

fn raw(data: &[u8]) -> Vec<u8> {
    data.to_vec()
}

fn png_up_deflated(rows: &[u8]) -> Vec<u8> {
    let mut above = [0_u8; ROW];
    let mut predicted = Vec::new();

    for line in rows.chunks(ROW) {
        predicted.push(PNG_UP);
        predicted.extend(
            line.iter()
                .zip(above)
                .map(|(byte, up)| byte.wrapping_sub(up)),
        );
        above.copy_from_slice(line);
    }

    deflated(&predicted)
}

fn bomb_deflated(rows: &[u8]) -> Vec<u8> {
    let mut plain = rows.to_vec();

    plain.resize(MAX_DECODED + 1, 0);

    deflated(&plain)
}

fn stream_claiming(head: &str, data: &[u8], length: &str) -> Vec<u8> {
    let mut object = format!("<< {head} /Length {length} >>\nstream\n").into_bytes();

    object.extend_from_slice(data);
    object.extend_from_slice(b"\nendstream");

    object
}

fn stream(head: &str, data: &[u8]) -> Vec<u8> {
    stream_claiming(head, data, &data.len().to_string())
}

fn packed_pages_claiming(padding: usize, length: Option<&str>) -> Vec<u8> {
    let header = format!("{FIRST_PAGE} 0 {SECOND_PAGE} {} ", UPRIGHT_PAGE.len() + 1);
    let mut plain = [header.as_bytes(), UPRIGHT_PAGE, b"\n", TURNED_PAGE].concat();

    plain.resize(plain.len() + padding, b' ');

    let data = deflated(&plain);
    let head = format!("/Type /ObjStm /N 2 /First {} {FLATE}", header.len());
    let actual = data.len().to_string();

    stream_claiming(&head, &data, length.unwrap_or(&actual))
}

fn packed_pages(padding: usize) -> Vec<u8> {
    packed_pages_claiming(padding, None)
}

fn row(kind: u8, second: usize, third: usize) -> Vec<u8> {
    let second = u32::try_from(second).unwrap();
    let third = u16::try_from(third).unwrap();

    [&[kind][..], &second.to_be_bytes(), &third.to_be_bytes()].concat()
}

fn streamed_with(packed: &[u8], encode: Encoder, filter: &str) -> Vec<u8> {
    let mut body = Body::new();

    body.add(1, CATALOG);
    body.add(PAGE_TREE, TWO_PAGES);
    body.add(OBJECT_STREAM, packed);

    let start = body.bytes.len();
    let rows = [
        row(0, 0, usize::from(u16::MAX)),
        row(1, body.offset_of(1), 0),
        row(1, body.offset_of(PAGE_TREE), 0),
        row(2, OBJECT_STREAM, 0),
        row(2, OBJECT_STREAM, 1),
        row(1, body.offset_of(OBJECT_STREAM), 0),
        row(1, start, 0),
    ]
    .concat();
    let head = format!("/Type /XRef /Size {STREAMED_SIZE} /Root 1 0 R /W [1 4 2] {filter}");

    body.add(XREF_STREAM, &stream(&head, &encode(&rows)));

    finished(body.bytes, start)
}

fn streamed() -> Vec<u8> {
    streamed_with(&packed_pages(0), deflated, FLATE)
}

fn with_empty_sections(mut bytes: Vec<u8>, count: usize) -> Vec<u8> {
    for _ in 0..count {
        let prev = start_of(&bytes);
        let start = bytes.len();

        bytes.extend_from_slice(
            format!("xref\n0 0\ntrailer\n<< /Size {CLASSIC_SIZE} /Root 1 0 R /Prev {prev} >>\n")
                .as_bytes(),
        );
        bytes = finished(bytes, start);
    }

    bytes
}

fn with_padded_sections(mut bytes: Vec<u8>, count: usize) -> Vec<u8> {
    let padding = deflated(&vec![0; SECTION_PADDING]);

    for _ in 0..count {
        let head = format!(
            "/Type /XRef /Size {STREAMED_SIZE} /Root 1 0 R /W [1 4 2] /Index [] /Prev {} {FLATE}",
            start_of(&bytes)
        );
        let start = bytes.len();

        bytes.extend_from_slice(format!("{XREF_STREAM} 0 obj\n").as_bytes());
        bytes.extend_from_slice(&stream(&head, &padding));
        bytes.extend_from_slice(b"\nendobj\n");
        bytes = finished(bytes, start);
    }

    bytes
}

fn tall_tree(levels: usize) -> Vec<u8> {
    let nodes: Vec<Vec<u8>> = (0..levels)
        .map(|level| {
            format!(
                "<< /Type /Pages /Kids [{} 0 R] /Count 1 >>",
                PAGE_TREE + level + 1
            )
            .into_bytes()
        })
        .collect();
    let mut objects: Vec<&[u8]> = vec![CATALOG];

    objects.extend(nodes.iter().map(Vec::as_slice));
    objects.push(b"<< /Type /Page >>");

    classic(&objects)
}

fn page_nested_in(open: &str, close: &str, depth: usize) -> Vec<u8> {
    format!(
        "<< /Type /Page /Parent 2 0 R /Deep {}0 {} >>",
        open.repeat(depth),
        close.repeat(depth)
    )
    .into_bytes()
}

fn with_page(first: &[u8], second: &[u8]) -> Vec<u8> {
    classic(&[CATALOG, TWO_PAGES, first, second])
}

fn with_tree(tree: &[u8]) -> Vec<u8> {
    classic(&[CATALOG, tree, UPRIGHT_PAGE, TURNED_PAGE])
}

fn marked_page(annotation: &[u8]) -> Vec<u8> {
    let appearance = stream(APPEARANCE, STROKE);

    classic(&[
        CATALOG,
        MARKED_TREE,
        MARKED_PAGE,
        annotation,
        &appearance,
        POPUP,
    ])
}

fn marks_chained(links: usize) -> Vec<u8> {
    let chain: Vec<Vec<u8>> = (0..=links)
        .map(|at| format!("<< /Type /Annot /Next {} 0 R >>", FIRST_MARK + at + 1).into_bytes())
        .collect();
    let mut objects: Vec<&[u8]> = vec![CATALOG, MARKED_TREE, MARKED_PAGE];

    objects.extend(chain.iter().map(Vec::as_slice));

    classic(&objects)
}

fn find(bytes: &[u8], word: &[u8]) -> Option<usize> {
    bytes.windows(word.len()).position(|window| window == word)
}

fn find_last(bytes: &[u8], word: &[u8]) -> Option<usize> {
    bytes.windows(word.len()).rposition(|window| window == word)
}

fn contains(bytes: &[u8], word: &[u8]) -> bool {
    find(bytes, word).is_some()
}

fn replaced_last(bytes: &[u8], from: &[u8], to: &[u8]) -> Vec<u8> {
    let at = find_last(bytes, from).unwrap();

    [&bytes[..at], to, &bytes[at + from.len()..]].concat()
}

fn pointing_at(original: &[u8], offset: &str) -> Vec<u8> {
    let keyword_end = find_last(original, START_KEYWORD).unwrap() + START_KEYWORD.len();

    [
        &original[..keyword_end],
        format!("\n{offset}\n%%EOF\n").as_bytes(),
    ]
    .concat()
}

fn with_prev(bytes: &[u8], prev: usize) -> Vec<u8> {
    replaced_last(
        bytes,
        PREV_PLACEHOLDER,
        format!("/Prev {prev:010} ").as_bytes(),
    )
}

fn number_at(bytes: &[u8], at: usize) -> usize {
    let digits: String = bytes[at..]
        .iter()
        .skip_while(|byte| byte.is_ascii_whitespace())
        .take_while(|byte| byte.is_ascii_digit())
        .map(|byte| char::from(*byte))
        .collect();

    digits.parse().unwrap()
}

fn number_after_last(bytes: &[u8], word: &[u8]) -> usize {
    number_at(bytes, find_last(bytes, word).unwrap() + word.len())
}

fn start_of(file: &[u8]) -> usize {
    number_after_last(file, START_KEYWORD)
}

fn object_in(tail: &[u8], num: usize) -> Option<&[u8]> {
    let header = format!("{num} 0 obj\n");
    let found = (0..tail.len()).find(|at| {
        tail[*at..].starts_with(header.as_bytes()) && (*at == 0 || !tail[at - 1].is_ascii_digit())
    })?;
    let start = found + header.len();
    let length = find(&tail[start..], b"\nendobj")?;

    Some(&tail[start..start + length])
}

fn object_says(tail: &[u8], num: usize, text: &str) -> bool {
    object_in(tail, num).is_some_and(|object| contains(object, text.as_bytes()))
}

fn listed_objects(file: &[u8]) -> Vec<(usize, usize)> {
    let table = &file[start_of(file)..];
    let end = find(table, b"trailer").unwrap();
    let mut tokens = std::str::from_utf8(&table[..end])
        .unwrap()
        .split_whitespace()
        .skip(1);
    let mut listed = Vec::new();

    while let Some(first) = tokens.next() {
        let first: usize = first.parse().unwrap();
        let count: usize = tokens.next().unwrap().parse().unwrap();

        for num in first..first + count {
            listed.push((num, tokens.next().unwrap().parse().unwrap()));
            tokens.nth(1);
        }
    }

    listed
}

fn assert_listed_where_written(file: &[u8], after: usize) {
    for (num, offset) in listed_objects(file) {
        assert!(offset >= after, "object {num} listed inside the original");
        assert!(file[offset..].starts_with(format!("{num} 0 obj\n").as_bytes()));
    }
}

fn turned(source: usize, turn: i64) -> PageChange<'static> {
    PageChange {
        source,
        turn,
        marked: None,
    }
}

fn kept(source: usize) -> PageChange<'static> {
    turned(source, 0)
}

fn ordered(sources: &[usize]) -> Vec<PageChange<'static>> {
    sources.iter().copied().map(kept).collect()
}

fn unchanged(count: usize) -> Vec<PageChange<'static>> {
    (0..count).map(kept).collect()
}

fn turning(count: usize, page: usize, turn: i64) -> Vec<PageChange<'static>> {
    let mut changes = unchanged(count);

    changes[page].turn = turn;

    changes
}

fn joined(original: &[u8], tail: &[u8]) -> Vec<u8> {
    [original, tail].concat()
}

fn updated(original: &[u8], changes: &[PageChange]) -> Vec<u8> {
    joined(original, &appended(original, changes).unwrap())
}

fn large_node(keys: usize) -> Vec<u8> {
    let entries: String = (0..keys).map(|key| format!("/k{key} 0")).collect();

    format!("<</Type/Pages/Kids[]/Count 0{entries}>>").into_bytes()
}

fn object_stream_of(offsets: &[usize], content: &[u8]) -> Vec<u8> {
    let header: String = offsets
        .iter()
        .enumerate()
        .map(|(at, offset)| format!("{} {offset} ", FIRST_PAGE + at))
        .collect();
    let plain = [header.as_bytes(), content].concat();
    let head = format!(
        "/Type /ObjStm /N {} /First {} {FLATE}",
        offsets.len(),
        header.len()
    );

    stream(&head, &deflated(&plain))
}

fn wide_root(nodes: usize) -> Vec<u8> {
    let kids: String = (0..nodes + PAGE_COUNT)
        .map(|at| format!("{} 0 R ", FIRST_PAGE + at))
        .collect();

    format!("<< /Type /Pages /Count {PAGE_COUNT} /Kids [{kids}] >>").into_bytes()
}

fn packed_tree(nodes: usize, packed: &[u8], index_of: fn(usize) -> usize) -> Vec<u8> {
    let first_page = FIRST_PAGE + nodes;
    let pages = [first_page, first_page + 1];
    let object_stream = first_page + PAGE_COUNT;
    let mut body = Body::new();

    body.add(1, CATALOG);
    body.add(PAGE_TREE, &wide_root(nodes));
    body.add(pages[0], UPRIGHT_PAGE);
    body.add(pages[1], UPRIGHT_PAGE);
    body.add(object_stream, packed);

    let start = body.bytes.len();
    let mut rows = vec![row(0, 0, usize::from(u16::MAX))];

    rows.extend([1, PAGE_TREE].map(|num| row(1, body.offset_of(num), 0)));
    rows.extend((0..nodes).map(|at| row(2, object_stream, index_of(at))));
    rows.extend([pages[0], pages[1], object_stream].map(|num| row(1, body.offset_of(num), 0)));
    rows.push(row(1, start, 0));

    let head = format!(
        "/Type /XRef /Size {} /Root 1 0 R /W [1 4 2] {FLATE}",
        object_stream + 2
    );

    body.add(object_stream + 1, &stream(&head, &deflated(&rows.concat())));

    finished(body.bytes, start)
}

fn time_to_read(file: &[u8]) -> Duration {
    let started = Instant::now();
    let _ = turns_first_page(file, PAGE_COUNT);

    started.elapsed()
}

fn turns_first_page(file: &[u8], count: usize) -> Result<Vec<u8>, Unreadable> {
    appended(file, &turning(count, 0, QUARTER))
}

fn unreadable(file: &[u8]) -> bool {
    turns_first_page(file, PAGE_COUNT) == Err(Unreadable)
}

#[test]
fn the_update_follows_the_untouched_original_and_points_back_to_it() {
    let complete = classic_with(
        &[CATALOG, TWO_PAGES, UPRIGHT_PAGE, TURNED_PAGE],
        "/ID [<0A1B> <0A1B>] ",
    );
    let unterminated = complete[..complete.len() - 1].to_vec();

    for original in [complete, unterminated] {
        let tail = appended(&original, &turning(PAGE_COUNT, 0, QUARTER)).unwrap();
        let file = joined(&original, &tail);

        assert!(tail.ends_with(b"%%EOF\n"));
        assert!(file[start_of(&file)..].starts_with(b"xref\n"));
        assert_eq!(number_after_last(&tail, b"/Prev"), start_of(&original));
        assert!(contains(
            &tail,
            b"/Size 5 /Root 1 0 R /ID [<0A1B> <0A1B>] /Prev"
        ));
        assert_eq!(listed_objects(&file).len(), 1);
        assert_listed_where_written(&file, original.len());
    }
}

#[test]
fn a_turn_adds_to_the_rotation_a_page_has_or_inherits() {
    let tail = appended(
        &two_pages(),
        &[turned(0, -QUARTER), turned(1, FULL + QUARTER)],
    )
    .unwrap();

    assert!(object_says(&tail, FIRST_PAGE, "/Rotate 270 "));
    assert!(object_says(&tail, SECOND_PAGE, "/Rotate 180 "));

    let inherited = classic(&[CATALOG, TURNED_TREE, UPRIGHT_PAGE, UPRIGHT_PAGE]);
    let tail = appended(&inherited, &turning(PAGE_COUNT, 1, QUARTER)).unwrap();

    assert!(object_says(&tail, SECOND_PAGE, "/Rotate 180 "));
    assert!(object_in(&tail, FIRST_PAGE).is_none());
}

#[test]
fn changing_nothing_appends_nothing() {
    let nothing = Ok(Vec::new());

    assert_eq!(appended(&two_pages(), &unchanged(PAGE_COUNT)), nothing);
    assert_eq!(
        appended(&two_pages(), &turning(PAGE_COUNT, 0, FULL)),
        nothing
    );
    assert_eq!(appended(&streamed(), &unchanged(PAGE_COUNT)), nothing);
}

#[test]
fn a_new_page_order_lists_every_page_directly_under_the_root() {
    let tail = appended(&two_pages(), &ordered(&[1, 0])).unwrap();

    assert!(object_says(
        &tail,
        PAGE_TREE,
        "/Kids [4 0 R 3 0 R] /Count 2 "
    ));

    for page in [FIRST_PAGE, SECOND_PAGE] {
        assert!(object_says(&tail, page, "/Parent 2 0 R "));
        assert!(object_says(&tail, page, "/MediaBox [0 0 200 100] "));
    }

    assert!(object_says(&tail, SECOND_PAGE, "/Rotate 90 "));
}

#[test]
fn a_flattened_page_tree_keeps_what_its_pages_inherited_for_later_updates() {
    let original = classic(&[
        CATALOG,
        NESTED_ROOT,
        NESTED_BRANCH,
        BRANCH_PAGE,
        UPRIGHT_BRANCH_PAGE,
        UPRIGHT_PAGE,
    ]);
    let tail = appended(&original, &ordered(&[2, 0, 1])).unwrap();

    assert!(object_says(
        &tail,
        PAGE_TREE,
        "/Kids [6 0 R 4 0 R 5 0 R] /Count 3 "
    ));
    assert!(object_says(
        &tail,
        4,
        "/Parent 2 0 R /MediaBox [0 0 300 400] /Rotate 180 "
    ));
    assert!(object_says(&tail, 5, "/Rotate 0 /MediaBox [0 0 300 400] "));
    assert!(!object_says(&tail, 6, "/MediaBox"));

    let file = joined(&original, &tail);
    let later = appended(&file, &[turned(0, QUARTER), turned(1, QUARTER), kept(2)]).unwrap();

    assert!(object_says(&later, 6, "/Rotate 90 "));
    assert!(object_says(&later, 4, "/Rotate 270 "));
    assert!(object_in(&later, 5).is_none());
    assert!(object_in(&later, PAGE_TREE).is_none());
}

#[test]
fn a_further_update_reads_the_one_before_and_points_back_to_it() {
    let once = updated(&two_pages(), &turning(PAGE_COUNT, 0, QUARTER));
    let tail = appended(&once, &turning(PAGE_COUNT, 0, QUARTER)).unwrap();
    let twice = joined(&once, &tail);

    assert_eq!(number_after_last(&tail, b"/Prev"), start_of(&once));
    assert!(object_says(&tail, FIRST_PAGE, "/Rotate 180 "));
    assert_listed_where_written(&twice, once.len());

    let back = appended(&twice, &turning(PAGE_COUNT, 0, HALF)).unwrap();

    assert_eq!(number_after_last(&back, b"/Prev"), start_of(&twice));
    assert!(object_says(&back, FIRST_PAGE, "/Rotate 0 "));
}

#[test]
fn a_file_with_a_cross_reference_stream_is_updated_with_one() {
    let predicted = streamed_with(&packed_pages(0), png_up_deflated, PNG_PARMS);

    for original in [streamed(), predicted] {
        let tail = appended(&original, &turning(PAGE_COUNT, 1, QUARTER)).unwrap();
        let file = joined(&original, &tail);

        assert!(object_says(&tail, STREAMED_SIZE, "/Type /XRef "));
        assert!(!contains(&tail, b"trailer"));
        assert!(file[start_of(&file)..].starts_with(b"7 0 obj\n"));
        assert_eq!(number_after_last(&tail, b"/Prev"), start_of(&original));
        assert!(object_says(&tail, SECOND_PAGE, "/Rotate 180 "));

        let again = appended(&file, &turning(PAGE_COUNT, 1, QUARTER)).unwrap();

        assert!(object_says(&again, SECOND_PAGE, "/Rotate 270 "));
    }
}

#[test]
fn marks_are_copied_onto_their_page_under_fresh_object_numbers() {
    let original = classic(&[CATALOG, TWO_PAGES, UPRIGHT_PAGE, NOTED_PAGE, NOTE]);
    let marks = marked_page(INK);
    let changes = [
        kept(0),
        PageChange {
            source: 1,
            turn: 0,
            marked: Some(&marks),
        },
    ];
    let tail = appended(&original, &changes).unwrap();

    assert!(object_says(&tail, SECOND_PAGE, "/Annots [5 0 R 6 0 R] "));
    assert!(object_says(
        &tail,
        6,
        "/P 4 0 R /Rect [0 0 10 10] /AP <</N 7 0 R >> /Popup 8 0 R "
    ));
    assert!(object_says(&tail, 7, "0 0 m 10 10 l S"));
    assert!(object_says(&tail, 8, "/Parent 6 0 R "));
    assert!(object_in(&tail, FIRST_PAGE).is_none());
    assert_eq!(number_after_last(&tail, b"/Size"), 9);

    let file = joined(&original, &tail);
    let later = appended(&file, &turning(PAGE_COUNT, 1, QUARTER)).unwrap();

    assert!(object_says(&later, SECOND_PAGE, "/Annots [5 0 R 6 0 R] "));
}

#[test]
fn marks_that_reach_beyond_their_own_page_are_refused() {
    let original = two_pages();
    let short_chain = marks_chained(SHORT_MARK_CHAIN);
    let refused = [
        marked_page(b"<< /Type /Annot /Subtype /Link /Parent 2 0 R >>"),
        marked_page(b"<< /Type /Annot /Subtype /Link /Dest [1 0 R /Fit] >>"),
        marks_chained(LONG_MARK_CHAIN),
        two_pages(),
        b"no marks".to_vec(),
    ];

    assert!(
        appended(
            &original,
            &[
                kept(0),
                PageChange {
                    source: 1,
                    turn: 0,
                    marked: Some(&short_chain)
                }
            ]
        )
        .is_ok()
    );

    for marks in &refused {
        let changes = [
            kept(0),
            PageChange {
                source: 1,
                turn: 0,
                marked: Some(marks),
            },
        ];

        assert_eq!(appended(&original, &changes), Err(Unreadable));
    }
}

#[test]
fn changes_that_do_not_name_every_page_exactly_once_are_refused() {
    let original = two_pages();
    let refused = [
        Vec::new(),
        ordered(&[0]),
        ordered(&[0, 2]),
        ordered(&[0, usize::MAX]),
        ordered(&[1, 1]),
        ordered(&[0, 1, 2]),
        turning(PAGE_COUNT, 0, QUARTER / 2),
    ];

    for changes in refused {
        assert_eq!(appended(&original, &changes), Err(Unreadable));
    }
}

#[test]
fn a_huge_turn_is_refused_or_lands_on_the_right_rotation() {
    let original = with_page(UPRIGHT_PAGE, UPSIDE_DOWN_PAGE);
    let landing = (i128::from(HALF) + i128::from(HUGE_TURN)).rem_euclid(i128::from(FULL));

    match appended(&original, &turning(PAGE_COUNT, 1, HUGE_TURN)) {
        Err(Unreadable) => {}
        Ok(tail) => assert!(object_says(
            &tail,
            SECOND_PAGE,
            &format!("/Rotate {landing} ")
        )),
    }
}

#[test]
fn every_truncation_of_a_file_is_unreadable() {
    for original in [two_pages(), streamed()] {
        let complete = find_last(&original, END_MARKER).unwrap();

        for cut in 0..complete {
            assert!(unreadable(&original[..cut]), "cut at {cut}");
        }
    }
}

#[test]
fn a_file_whose_cross_reference_cannot_be_found_is_unreadable() {
    let original = two_pages();
    let objects: [&[u8]; 4] = [CATALOG, TWO_PAGES, UPRIGHT_PAGE, TURNED_PAGE];
    let far = (2 * original.len()).to_string();
    let cases = [
        ("empty", Vec::new()),
        ("header only", HEADER.to_vec()),
        (
            "keyword missing",
            replaced_last(&original, START_KEYWORD, b"startxreF"),
        ),
        ("offset missing", pointing_at(&original, "")),
        ("negative offset", pointing_at(&original, "-1")),
        ("offset into an object", pointing_at(&original, "1")),
        ("offset past the end", pointing_at(&original, &far)),
        (
            "overflowing offset",
            pointing_at(&original, "99999999999999999999999"),
        ),
        (
            "keyword buried",
            [original.as_slice(), &vec![b' '; TAIL_SEARCH]].concat(),
        ),
        (
            "prev past the end",
            classic_with(&objects, "/Prev 99999999 "),
        ),
        ("negative prev", classic_with(&objects, "/Prev -1 ")),
    ];

    for (case, file) in cases {
        assert!(unreadable(&file), "{case}");
    }
}

#[test]
fn a_circular_or_overlong_chain_of_updates_is_unreadable() {
    let objects: [&[u8]; 4] = [CATALOG, TWO_PAGES, UPRIGHT_PAGE, TURNED_PAGE];
    let pointing = classic_with(&objects, std::str::from_utf8(PREV_PLACEHOLDER).unwrap());
    let to_itself = with_prev(&pointing, start_of(&pointing));
    let extended = with_empty_sections(pointing, 1);
    let in_a_circle = with_prev(&extended, start_of(&extended));

    assert!(unreadable(&to_itself));
    assert!(unreadable(&in_a_circle));
    assert!(!unreadable(&with_empty_sections(
        two_pages(),
        MAX_SECTIONS - 1
    )));
    assert!(unreadable(&with_empty_sections(two_pages(), MAX_SECTIONS)));
}

#[test]
fn a_stream_measured_by_itself_is_unreadable() {
    let measured_elsewhere = classic(&[
        &stream_claiming("/Type /Catalog /Pages 2 0 R", b"x", "5 0 R"),
        TWO_PAGES,
        UPRIGHT_PAGE,
        TURNED_PAGE,
        b"1",
    ]);
    let catalog_measured_by_itself = classic(&[
        &stream_claiming("/Type /Catalog /Pages 2 0 R", b"x", "1 0 R"),
        TWO_PAGES,
        UPRIGHT_PAGE,
        TURNED_PAGE,
    ]);
    let packed_measured_by_itself =
        streamed_with(&packed_pages_claiming(0, Some("5 0 R")), deflated, FLATE);
    let packed_measured_by_its_content =
        streamed_with(&packed_pages_claiming(0, Some("3 0 R")), deflated, FLATE);

    assert!(!unreadable(&measured_elsewhere));
    assert!(unreadable(&catalog_measured_by_itself));
    assert!(unreadable(&packed_measured_by_itself));
    assert!(unreadable(&packed_measured_by_its_content));
}

#[test]
fn a_page_tree_that_loops_is_unreadable() {
    let cases = [
        with_tree(b"<< /Type /Pages /Kids [3 0 R 2 0 R] /Count 2 >>"),
        with_tree(b"<< /Type /Pages /Kids [3 0 R 3 0 R] /Count 2 >>"),
        classic(&[
            CATALOG,
            b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
            b"<< /Type /Pages /Parent 2 0 R /Kids [4 0 R 2 0 R] /Count 1 >>",
            TURNED_PAGE,
        ]),
        classic(&[
            b"<< /Type /Catalog /Pages 1 0 R >>",
            TWO_PAGES,
            UPRIGHT_PAGE,
            TURNED_PAGE,
        ]),
    ];

    for file in cases {
        assert!(unreadable(&file));
    }
}

#[test]
fn deeply_nested_objects_and_page_trees_are_unreadable() {
    assert!(!unreadable(&with_page(
        UPRIGHT_PAGE,
        &page_nested_in("[", "]", SHALLOW)
    )));
    assert!(unreadable(&with_page(
        UPRIGHT_PAGE,
        &page_nested_in("[", "]", FAR_BEYOND_ANY_LIMIT)
    )));
    assert!(unreadable(&with_page(
        UPRIGHT_PAGE,
        &page_nested_in("<< /Deeper ", " >>", FAR_BEYOND_ANY_LIMIT)
    )));
    assert!(turns_first_page(&tall_tree(SHALLOW), 1).is_ok());
    assert_eq!(
        turns_first_page(&tall_tree(MAX_TREE_DEPTH + 1), 1),
        Err(Unreadable)
    );
}

#[test]
fn huge_object_numbers_and_counts_are_unreadable() {
    let original = two_pages();
    let subsections = [
        "xref\n4294967295 1\n",
        "xref\n0 4294967295\n",
        "xref\n0 18446744073709551616\n",
        "xref\n7999999 2\n",
        "xref\n0 2000000\n",
    ];

    for subsection in subsections {
        let file = replaced_last(&original, CLASSIC_TABLE, subsection.as_bytes());

        assert!(unreadable(&file), "{subsection}");
    }

    let packed_count = replaced_last(&packed_pages(0), b"/N 2 ", b"/N 4294967295 ");
    let cases = [
        with_tree(b"<< /Type /Pages /Kids [3 0 R 4294967295 0 R] /Count 2 >>"),
        with_tree(b"<< /Type /Pages /Kids [3 0 R 4 65536 R] /Count 2 >>"),
        streamed_with(
            &packed_pages(0),
            deflated,
            "/Filter /FlateDecode /Index [0 4294967295]",
        ),
        streamed_with(
            &packed_pages(0),
            deflated,
            "/Filter /FlateDecode /W [1 9 2]",
        ),
        streamed_with(&packed_count, deflated, FLATE),
    ];

    for file in cases {
        assert!(unreadable(&file));
    }
}

#[test]
fn a_stream_length_that_lies_is_unreadable() {
    let original = streamed();
    let real = number_after_last(&original, b"/Length");
    let honest = format!("/Length {real} >>");
    let lies = [
        (real / 2).to_string(),
        (real + 2).to_string(),
        original.len().to_string(),
        usize::MAX.to_string(),
        "99999999999999999999999".to_string(),
        "-1".to_string(),
        "1.5".to_string(),
    ];

    for lie in lies {
        let lied = replaced_last(
            &original,
            honest.as_bytes(),
            format!("/Length {lie} >>").as_bytes(),
        );

        assert!(unreadable(&lied), "{lie}");
    }

    let packed_too_short = streamed_with(&packed_pages_claiming(0, Some("3")), deflated, FLATE);

    assert!(unreadable(&packed_too_short));
}

#[test]
fn decoding_is_capped_for_each_stream_and_across_the_whole_file() {
    let packed_bomb = streamed_with(&packed_pages(MAX_DECODED), deflated, FLATE);
    let listing_bomb = streamed_with(&packed_pages(0), bomb_deflated, FLATE);

    assert!(unreadable(&packed_bomb));
    assert!(unreadable(&listing_bomb));
    assert!(!unreadable(&with_padded_sections(streamed(), 2)));
    assert!(unreadable(&with_padded_sections(streamed(), 3)));
}

#[test]
fn tree_nodes_packed_at_one_shared_place_are_refused_quickly() {
    let packed = object_stream_of(&vec![0; ALIASES], &large_node(ALIASED_KEYS));
    let file = packed_tree(ALIASES, &packed, |at| at);
    let took = time_to_read(&file);

    assert!(unreadable(&file));
    assert!(took < READ_TIME_LIMIT, "{} bytes took {took:?}", file.len());
}

#[test]
fn many_large_tree_nodes_are_read_quickly() {
    let node = large_node(ALIASED_KEYS);
    let offsets: Vec<usize> = (0..ALIASES).map(|at| at * node.len()).collect();
    let packed = object_stream_of(&offsets, &node.repeat(ALIASES));
    let file = packed_tree(ALIASES, &packed, |at| at);
    let took = time_to_read(&file);

    assert!(turns_first_page(&file, PAGE_COUNT).is_ok());
    assert!(took < READ_TIME_LIMIT, "{} bytes took {took:?}", file.len());
}

#[test]
fn a_key_given_twice_keeps_its_last_value() {
    let original = with_page(UPRIGHT_PAGE, REPEATED_ROTATE_PAGE);
    let tail = appended(&original, &turning(PAGE_COUNT, 1, QUARTER)).unwrap();
    let page = object_in(&tail, SECOND_PAGE).unwrap();

    assert!(object_says(&tail, SECOND_PAGE, "/Rotate 270 "));
    assert_eq!(
        page.windows(ROTATE_KEY.len())
            .filter(|at| *at == ROTATE_KEY)
            .count(),
        1
    );
}

#[test]
fn packed_objects_listed_under_a_wrong_index_cost_no_more_than_correctly_listed_ones() {
    let node = format!("{EMPTY_NODE} ");
    let offsets: Vec<usize> = (0..WIDE_NODES).map(|at| at * node.len()).collect();
    let packed = object_stream_of(&offsets, node.repeat(WIDE_NODES).as_bytes());
    let listed_right = packed_tree(WIDE_NODES, &packed, |at| at);
    let listed_wrong = packed_tree(WIDE_NODES, &packed, |_| 0);

    assert!(turns_first_page(&listed_right, PAGE_COUNT).is_ok());

    let right = time_to_read(&listed_right);
    let wrong = time_to_read(&listed_wrong);

    assert!(
        wrong < right * ALLOWED_SLOWDOWN,
        "{wrong:?} against {right:?}"
    );
}

#[test]
fn what_the_reader_does_not_handle_is_refused_rather_than_guessed() {
    let objects: [&[u8]; 4] = [CATALOG, TWO_PAGES, UPRIGHT_PAGE, TURNED_PAGE];
    let unfiltered = streamed_with(&packed_pages(0), raw, "");

    assert!(!unreadable(&unfiltered));

    let cases = [
        classic_with(&objects, "/Encrypt 9 0 R "),
        with_page(UPRIGHT_PAGE, b"<< /Type /Page /Parent 2 0 R /Rotate 45 >>"),
        with_page(UPRIGHT_PAGE, b"<< /Type /Annot /Parent 2 0 R >>"),
        with_tree(b"<< /Type /Pages /Kids 7 /Count 2 >>"),
        streamed_with(&packed_pages(0), raw, "/Filter /LZWDecode"),
        streamed_with(
            &packed_pages(0),
            deflated,
            "/Filter [/FlateDecode /FlateDecode]",
        ),
        streamed_with(
            &packed_pages(0),
            deflated,
            "/Filter /FlateDecode /DecodeParms << /Predictor 2 >>",
        ),
    ];

    for file in cases {
        assert!(unreadable(&file));
    }
}
