#![no_main]
use kladde_clip::{Clip, Extract, annotate, public_address, read_html};
use libfuzzer_sys::fuzz_target;

const BASES: [&str; 4] = [
    "https://example.com/articles/one",
    "http://192.168.1.2/intern/seite?x=1#teil",
    "https://xn--bcher-kva.example/a/b/",
    "https://[2606:2800:21f:cb07:6820:80da:af6b:8b2c]/",
];
const MAX_IMAGES: usize = 20;
const MAX_MARKDOWN: usize = 300_000;
const MAX_TITLE: usize = 200;
const MAX_META: usize = 200;
const NOTE_BYTES: usize = 512;
const DATE_DASHES: [usize; 2] = [4, 7];
const DATE_LENGTH: usize = 10;

fn hidden(c: char) -> bool {
    (c.is_control() && !c.is_whitespace())
        || matches!(c, '\u{200b}' | '\u{feff}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

fn single_line(text: &str, limit: usize) -> bool {
    let broken = |c: char| hidden(c) || (c.is_whitespace() && c != ' ');

    text.chars().count() <= limit && !text.chars().any(broken)
}

fn date_shaped(text: &str) -> bool {
    let shaped = text.char_indices().all(|(index, c)| {
        if DATE_DASHES.contains(&index) {
            c == '-'
        } else {
            c.is_ascii_digit()
        }
    });

    text.is_empty() || (text.len() == DATE_LENGTH && shaped)
}

fn check(clip: &Clip) {
    assert!(clip.images.len() <= MAX_IMAGES);
    assert!(clip.markdown.len() <= MAX_MARKDOWN);
    assert!(!clip.markdown.chars().any(hidden), "{:?}", clip.markdown);
    assert!(single_line(&clip.title, MAX_TITLE), "{:?}", clip.title);
    assert!(single_line(&clip.site, MAX_META), "{:?}", clip.site);
    assert!(single_line(&clip.byline, MAX_META), "{:?}", clip.byline);
    assert!(date_shaped(&clip.published), "{:?}", clip.published);

    for image in &clip.images {
        assert_eq!(public_address(image).ok().as_ref(), Some(image), "{image}");
    }
}

fn note_of(html: &str) -> &str {
    &html[..html.floor_char_boundary(NOTE_BYTES)]
}

fuzz_target!(|data: &[u8]| {
    let Some((&options, rest)) = data.split_first() else {
        return;
    };

    let html = String::from_utf8_lossy(rest);
    let base = BASES[usize::from(options) % BASES.len()];
    let extract = if options & 0x80 == 0 {
        Extract::Article
    } else {
        Extract::Whole
    };

    let Ok(mut clip) = read_html(&html, base, extract) else {
        return;
    };

    check(&clip);
    annotate(&mut clip, note_of(&html));
    assert!(!clip.markdown.chars().any(hidden), "{:?}", clip.markdown);
});
