use super::{
    file_reading::FileReadError,
    pdf_documents::{self, Loaded},
    text_and_previews::{self, PREVIEW_EDGE, THUMBNAIL_EDGE},
};

use crate::notebook::vault::Vault;
use serde::{Deserialize, Serialize};
use std::{ops::Range, time::Duration};
use tauri::{AppHandle, State, ipc::Response};
use uuid::Uuid;
use zeroize::Zeroizing;

const MAX_FOUND_TERM: usize = 2048;
const REGION_EDGE: usize = 4096;
const SMALLEST_REGION: f32 = 0.005;
const REGION_SLACK: f32 = 0.001;
const INVALID_REGION: &str = "Invalid page region";
const INVALID_PAGES: &str = "Invalid page range";
const MAX_PAGE_LINES: usize = 4000;
const MAX_LINE_BYTES: usize = 4096;
const BOX_SLACK: f32 = 0.05;
const QUARTER_TURNS: [u16; 4] = [0, 90, 180, 270];
const PAGE_BREAK: char = '\u{c}';
const PARTIAL: &str = "partial";
const SEARCH_UNAVAILABLE: &str = "File search unavailable";
const SEARCH_BUDGET: Duration = Duration::from_millis(150);

async fn loaded(
    app: &AppHandle,
    vault: &Vault,
    space: Uuid,
    doc: Uuid,
    file: Uuid,
) -> Result<Loaded, String> {
    pdf_documents::load(app, vault, space, doc, file)
        .await
        .map_err(FileReadError::reason)
}

type Preview = Option<(usize, String)>;
type Jpeg = Option<(usize, Vec<u8>)>;

async fn page_jpeg(loaded: Loaded, index: usize, edge: usize) -> Result<Jpeg, String> {
    tokio::task::spawn_blocking(move || match loaded {
        Loaded::Pdf(pdf) => pdf_documents::preview_jpeg(&pdf, index, edge),
        Loaded::Other(bytes) => text_and_previews::preview_jpeg(&bytes, index, edge),
        Loaded::Unreadable => None,
    })
    .await
    .map_err(|_| "File preview unavailable".into())
}

async fn page_preview(loaded: Loaded, index: usize, edge: usize) -> Result<Preview, String> {
    Ok(text_and_previews::as_base64(
        page_jpeg(loaded, index, edge).await?,
    ))
}

#[tauri::command]
pub async fn preview_attachment(
    app: AppHandle,
    vault: State<'_, Vault>,
    space: Uuid,
    doc: Uuid,
    file: Uuid,
    index: usize,
) -> Result<Preview, String> {
    let loaded = loaded(&app, &vault, space, doc, file).await?;

    page_preview(loaded, index, PREVIEW_EDGE).await
}

#[tauri::command]
pub async fn page_picture(
    app: AppHandle,
    vault: State<'_, Vault>,
    space: Uuid,
    doc: Uuid,
    file: Uuid,
    index: usize,
    edge: usize,
) -> Result<Response, String> {
    let loaded = loaded(&app, &vault, space, doc, file).await?;
    let edge = edge.clamp(THUMBNAIL_EDGE, PREVIEW_EDGE);
    let jpeg = page_jpeg(loaded, index, edge).await?;

    Ok(Response::new(
        jpeg.map(|(_, bytes)| bytes).unwrap_or_default(),
    ))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PageArea {
    index: usize,
    region: [f32; 4],
    edge: usize,
}

fn valid_region(region: &[f32; 4]) -> bool {
    let [x, y, width, height] = *region;

    region.iter().all(|value| value.is_finite())
        && x >= 0.0
        && y >= 0.0
        && width >= SMALLEST_REGION
        && height >= SMALLEST_REGION
        && x + width <= 1.0 + REGION_SLACK
        && y + height <= 1.0 + REGION_SLACK
}

#[tauri::command]
pub async fn page_region(
    app: AppHandle,
    vault: State<'_, Vault>,
    space: Uuid,
    doc: Uuid,
    file: Uuid,
    area: PageArea,
) -> Result<Response, String> {
    if !valid_region(&area.region) {
        return Err(INVALID_REGION.into());
    }

    let loaded = loaded(&app, &vault, space, doc, file).await?;
    let edge = area.edge.clamp(THUMBNAIL_EDGE, REGION_EDGE);
    let jpeg = tokio::task::spawn_blocking(move || match loaded {
        Loaded::Pdf(pdf) => pdf_documents::region_jpeg(&pdf, area.index, &area.region, edge),
        Loaded::Other(_) | Loaded::Unreadable => None,
    })
    .await
    .map_err(|_| "File preview unavailable")?;

    Ok(Response::new(
        jpeg.map(|(_, bytes)| bytes).unwrap_or_default(),
    ))
}

#[derive(Deserialize, Serialize)]
pub struct PageLine {
    t: String,
    b: [f32; 4],
}

#[derive(Default, Deserialize, Serialize)]
pub struct PageText {
    r: u16,
    l: Vec<PageLine>,
}

fn valid_line(line: &PageLine) -> bool {
    let [x, y, width, height] = line.b;
    let inside = |value: f32| (-BOX_SLACK..=1.0 + BOX_SLACK).contains(&value);

    !line.t.is_empty()
        && line.t.len() <= MAX_LINE_BYTES
        && !line.t.contains('\0')
        && line.b.iter().all(|value| value.is_finite())
        && inside(x)
        && inside(y)
        && width > 0.0
        && height > 0.0
        && inside(x + width)
        && inside(y + height)
}

fn checked_text(json: &[u8]) -> PageText {
    let Ok(text) = serde_json::from_slice::<PageText>(json) else {
        return PageText::default();
    };

    if !QUARTER_TURNS.contains(&text.r) {
        return PageText::default();
    }

    PageText {
        r: text.r,
        l: text
            .l
            .into_iter()
            .filter(valid_line)
            .take(MAX_PAGE_LINES)
            .collect(),
    }
}

#[tauri::command]
pub async fn page_text(
    app: AppHandle,
    vault: State<'_, Vault>,
    space: Uuid,
    doc: Uuid,
    file: Uuid,
    index: usize,
) -> Result<PageText, String> {
    let loaded = loaded(&app, &vault, space, doc, file).await?;

    tokio::task::spawn_blocking(move || match loaded {
        Loaded::Pdf(pdf) => pdf_documents::text_lines(&pdf, index)
            .map(|json| checked_text(&json))
            .unwrap_or_default(),
        Loaded::Other(_) | Loaded::Unreadable => PageText::default(),
    })
    .await
    .map_err(|_| SEARCH_UNAVAILABLE.into())
}

#[tauri::command]
pub async fn find_in_attachment(
    app: AppHandle,
    vault: State<'_, Vault>,
    space: Uuid,
    doc: Uuid,
    file: Uuid,
    index: usize,
    term: String,
) -> Result<Vec<text_and_previews::FoundBox>, String> {
    check_term(&term)?;
    let loaded = loaded(&app, &vault, space, doc, file).await?;

    tokio::task::spawn_blocking(move || match loaded {
        Loaded::Pdf(pdf) => pdf_documents::found_boxes(&pdf, index, &term),
        Loaded::Other(bytes) => text_and_previews::found_boxes(&bytes, index, &term),
        Loaded::Unreadable => Vec::new(),
    })
    .await
    .map_err(|_| SEARCH_UNAVAILABLE.into())
}

fn check_term(term: &str) -> Result<(), String> {
    if term.trim().is_empty() || term.len() > MAX_FOUND_TERM || term.contains('\0') {
        return Err("Invalid search term".into());
    }

    Ok(())
}

fn indexed_text(
    app: &AppHandle,
    vault: &Vault,
    space: Uuid,
    doc: Uuid,
    file: Uuid,
) -> (Zeroizing<String>, usize) {
    let stored = vault.access(app, |store| store.attachment_words(space, doc, file));
    let Ok(Some(found)) = stored else {
        return (Zeroizing::new(String::new()), 0);
    };

    let text = Zeroizing::new(found.text);
    let pages = covered_pages(&text, &found.status);

    (text, pages)
}

fn covered_pages(text: &str, status: &str) -> usize {
    let pages = text.split(PAGE_BREAK).count();

    if status == PARTIAL {
        return pages.saturating_sub(1);
    }

    pages
}

#[derive(Serialize)]
pub struct FoundPages {
    matches: Vec<text_and_previews::FoundMatch>,
    next: usize,
    pages: usize,
}

fn found_pages(
    loaded: Loaded,
    term: &str,
    indexed: &text_and_previews::IndexedText,
    wanted: Range<usize>,
) -> FoundPages {
    match loaded {
        Loaded::Pdf(pdf) => {
            let found = pdf_documents::found_matches(&pdf, term, indexed, wanted, SEARCH_BUDGET);

            FoundPages {
                matches: found.matches,
                next: found.next,
                pages: found.pages,
            }
        }
        Loaded::Other(bytes) if wanted.start == 0 && wanted.end > 0 => FoundPages {
            matches: text_and_previews::found_matches(&bytes, term, indexed),
            next: 1,
            pages: 1,
        },
        Loaded::Other(_) => FoundPages {
            matches: Vec::new(),
            next: 1,
            pages: 1,
        },
        Loaded::Unreadable => FoundPages {
            matches: Vec::new(),
            next: 0,
            pages: 0,
        },
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SearchedPages {
    first: usize,
    end: usize,
}

#[tauri::command]
pub async fn find_all_in_attachment(
    app: AppHandle,
    vault: State<'_, Vault>,
    space: Uuid,
    doc: Uuid,
    file: Uuid,
    term: String,
    pages: SearchedPages,
) -> Result<FoundPages, String> {
    check_term(&term)?;

    if pages.first > pages.end {
        return Err(INVALID_PAGES.into());
    }

    let loaded = loaded(&app, &vault, space, doc, file).await?;
    let (text, known) = indexed_text(&app, &vault, space, doc, file);

    tokio::task::spawn_blocking(move || {
        let indexed = text_and_previews::IndexedText {
            text: &text,
            pages: known,
        };

        found_pages(loaded, &term, &indexed, pages.first..pages.end)
    })
    .await
    .map_err(|_| SEARCH_UNAVAILABLE.into())
}

#[tauri::command]
pub async fn attachment_thumbnail(
    app: AppHandle,
    vault: State<'_, Vault>,
    space: Uuid,
    doc: Uuid,
    file: Uuid,
    index: Option<usize>,
) -> Result<Preview, String> {
    let loaded = loaded(&app, &vault, space, doc, file).await?;

    page_preview(loaded, index.unwrap_or_default(), THUMBNAIL_EDGE).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_partial_text_vouches_only_for_its_complete_pages() {
        assert_eq!(covered_pages("eins\u{c}zwei\u{c}drei", "ready"), 3);
        assert_eq!(covered_pages("eins\u{c}zwei\u{c}dr", PARTIAL), 2);
        assert_eq!(covered_pages("", "ready"), 1);
        assert_eq!(covered_pages("ein", PARTIAL), 0);
    }

    #[test]
    fn a_search_term_is_short_visible_text_without_nul() {
        let too_long = "a".repeat(MAX_FOUND_TERM + 1);

        assert!(check_term("Betrag").is_ok());
        assert!(check_term(&"ä".repeat(MAX_FOUND_TERM / 2)).is_ok());

        for term in ["", "   ", "Bet\0rag", too_long.as_str()] {
            assert!(check_term(term).is_err(), "{term:?}");
        }
    }
}
