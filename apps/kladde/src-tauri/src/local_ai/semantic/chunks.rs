use kladde_store::PassageSource;
use sha2::{Digest, Sha256};
use std::collections::HashSet;

const PASSAGE_CHARS: usize = 700;
const BREAK_WINDOW: usize = 200;
const MAX_PASSAGES: usize = 64;
const TITLE_CHARS: usize = 200;
const NO_TITLE: &str = "none";
const MIN_WORDS: usize = 2;
const MIN_WORD_LETTERS: usize = 3;
const LINK_STARTS: [&str; 3] = ["http://", "https://", "www."];

pub(super) fn plain(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_control() && c != '\n' { ' ' } else { c })
        .collect()
}

fn passage_end(chars: &[char], start: usize) -> usize {
    let limit = (start + PASSAGE_CHARS).min(chars.len());

    if limit == chars.len() {
        return limit;
    }

    let earliest = limit - BREAK_WINDOW;
    let window = &chars[earliest..limit];
    let line_break = window.iter().rposition(|c| *c == '\n' || *c == '\u{c}');
    let space = line_break.or_else(|| window.iter().rposition(|c| c.is_whitespace()));

    space.map_or(limit, |at| earliest + at + 1)
}

pub(super) fn passages(text: &str) -> Vec<(u32, String)> {
    let chars: Vec<char> = text.chars().collect();
    let mut found = Vec::new();
    let mut start = 0;

    while start < chars.len() && found.len() < MAX_PASSAGES {
        let end = passage_end(&chars, start);
        let passage = plain(&chars[start..end].iter().collect::<String>());
        let trimmed = passage.trim();

        if !trimmed.is_empty() {
            found.push((start as u32, trimmed.to_owned()));
        }

        start = end;
    }

    found
}

fn is_link(token: &str) -> bool {
    let lowered = token.to_lowercase();

    LINK_STARTS.iter().any(|start| lowered.starts_with(start))
}

pub(super) fn meaningful(text: &str) -> bool {
    let words: HashSet<String> = text
        .split_whitespace()
        .filter(|token| !is_link(token))
        .flat_map(|token| token.split(|c: char| !c.is_alphabetic()))
        .filter(|word| word.chars().count() >= MIN_WORD_LETTERS)
        .map(str::to_lowercase)
        .collect();

    words.len() >= MIN_WORDS
}

pub(super) fn shown_title(title: &str) -> String {
    let title = plain(title).replace('\n', " ");
    let title = title.trim();

    if title.is_empty() {
        return NO_TITLE.into();
    }

    title.chars().take(TITLE_CHARS).collect()
}

pub(super) fn digest(index: &str, source: &PassageSource) -> String {
    let mut hasher = Sha256::new();

    hasher.update(index.as_bytes());
    hasher.update([0]);
    hasher.update(source.title.as_bytes());
    hasher.update([0]);
    hasher.update(source.text.as_bytes());

    hex::encode(hasher.finalize())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_text_is_split_at_line_breaks_within_the_limit() {
        let line = "Ein Satz über den Garten und die Tomaten.\n";
        let text = line.repeat(40);
        let found = passages(&text);

        assert!(found.len() > 1);
        assert!(
            found
                .iter()
                .all(|(_, text)| text.chars().count() <= PASSAGE_CHARS)
        );
        assert!(found.iter().all(|(_, text)| text.ends_with('.')));
        assert_eq!(found[0].0, 0);
    }

    #[test]
    fn passages_are_capped_and_keep_their_offsets() {
        let text = "x".repeat(PASSAGE_CHARS * (MAX_PASSAGES + 5));
        let found = passages(&text);

        assert_eq!(found.len(), MAX_PASSAGES);
        assert_eq!(found[1].0 as usize, PASSAGE_CHARS);
    }

    #[test]
    fn passages_without_real_words_are_not_worth_embedding() {
        assert!(!meaningful("asd"));
        assert!(!meaningful("https://example.org/kladde-share-probe"));
        assert!(!meaningful("12 34 ab"));
        assert!(meaningful("- Milch\n- Eier"));
        assert!(meaningful("Reise nach Lissabon"));
    }

    #[test]
    fn a_new_index_version_changes_every_digest() {
        let source = PassageSource {
            doc: uuid::Uuid::nil(),
            file: None,
            title: "Reise".into(),
            text: "Flug nach Lissabon".into(),
            digest: None,
        };

        assert_ne!(digest("a/1", &source), digest("a/2", &source));
        assert_eq!(digest("a/1", &source), digest("a/1", &source));
    }

    #[test]
    fn titles_are_single_line_and_never_empty() {
        assert_eq!(shown_title(" Reise\nLissabon "), "Reise Lissabon");
        assert_eq!(shown_title("  "), NO_TITLE);
    }
}
