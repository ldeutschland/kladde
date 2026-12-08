use super::{
    encrypted_files::{self, FILE_PART_BYTES, Saved, content_hash},
    pdf_documents::{self, OpenPdf},
    pdf_editing::{EditCopy, PageEdit, PdfEdit, edit_output, opened_pages},
    search_index,
    text_and_previews::TEXT_LIMIT,
};

use crate::notebook::vault::Vault;
use kladde_files::pdf::{PageChange, appended};
use std::{ffi::c_void, sync::Arc};
use tauri::AppHandle;
use uuid::Uuid;
use zeroize::Zeroizing;

unsafe extern "C" {
    fn kladde_pdf_marked_page(
        opened: *mut c_void,
        index: usize,
        plan: *const u8,
        plan_length: usize,
        result: *mut c_void,
        copy: EditCopy,
    ) -> i32;
}

const SIZE_TOLERANCE: f64 = 0.5;
const HALF_TURN: u16 = 180;
const QUARTER_TURN: u16 = 90;
const PAGE_BREAK: char = '\u{c}';
const READY: &str = "ready";
const PARTIAL: &str = "partial";
const UNAVAILABLE: &str = "PDF unavailable";

pub struct SavedFile {
    pub space: Uuid,
    pub doc: Uuid,
    pub file: Uuid,
}

struct Appended {
    pdf: Arc<OpenPdf>,
    reusable: Vec<(Uuid, String)>,
}

type Marked = Option<Zeroizing<Vec<u8>>>;
type Joined = (Zeroizing<Vec<u8>>, Vec<(Uuid, String)>);

pub fn save_appended(
    app: &AppHandle,
    vault: &Vault,
    target: &SavedFile,
    original: &OpenPdf,
    edit: &PdfEdit,
) -> Option<Result<Saved, String>> {
    let appended = appended_edit(original, edit)?;
    let saved = match stored(app, vault, target, &appended) {
        Ok(saved) => saved,
        Err(problem) => return Some(Err(problem)),
    };

    carry_text(app, vault, target, &saved.parts, edit);
    pdf_documents::keep_opened(target.space, target.doc, &saved.parts, appended.pdf);

    Some(Ok(saved))
}

fn appended_edit(original: &OpenPdf, edit: &PdfEdit) -> Option<Appended> {
    let expected = expected_sizes(original, edit)?;
    let parts = original.parts();
    let (whole, reusable) =
        original.with_bytes(|native, bytes| joined(native, bytes, parts, edit))??;
    let pdf = pdf_documents::open(whole)?;
    let found = opened_pages(&pdf).ok()?;

    sizes_match(&found.sizes, &expected).then_some(Appended { pdf, reusable })
}

fn joined(native: *mut c_void, bytes: &[u8], parts: &[Uuid], edit: &PdfEdit) -> Option<Joined> {
    let marked = marked_pages(native, edit)?;
    let changes: Vec<PageChange> = edit
        .pages
        .iter()
        .zip(&marked)
        .map(|(page, marked)| PageChange {
            source: page.source,
            turn: i64::from(page.turn),
            marked: marked.as_deref().map(Vec::as_slice),
        })
        .collect();
    let tail = appended(bytes, &changes).ok()?;
    let mut whole = Zeroizing::new(Vec::with_capacity(bytes.len() + tail.len()));

    whole.extend_from_slice(bytes);
    whole.extend_from_slice(&tail);

    Some((whole, hashed_parts(parts, bytes)))
}

fn marked_pages(native: *mut c_void, edit: &PdfEdit) -> Option<Vec<Marked>> {
    edit.pages
        .iter()
        .map(|page| marked_page(native, page))
        .collect()
}

fn marked_page(native: *mut c_void, page: &PageEdit) -> Option<Marked> {
    if page.marks.is_empty() {
        return Some(None);
    }

    let plan = Zeroizing::new(serde_json::to_vec(page).ok()?);
    let output = edit_output(|result, copy| unsafe {
        kladde_pdf_marked_page(native, page.source, plan.as_ptr(), plan.len(), result, copy)
    });

    output.ok().map(Some)
}

fn hashed_parts(parts: &[Uuid], bytes: &[u8]) -> Vec<(Uuid, String)> {
    let hashes = bytes
        .chunks(FILE_PART_BYTES)
        .map(|chunk| hex::encode(content_hash(chunk)));

    parts.iter().copied().zip(hashes).collect()
}

fn expected_sizes(original: &OpenPdf, edit: &PdfEdit) -> Option<Vec<[f64; 2]>> {
    let pages = opened_pages(original).ok()?;

    edit.pages
        .iter()
        .map(|page| {
            let [width, height] = *pages.sizes.get(page.source)?;

            Some(match page.turn % HALF_TURN == QUARTER_TURN {
                true => [height, width],
                false => [width, height],
            })
        })
        .collect()
}

fn sizes_match(found: &[[f64; 2]], expected: &[[f64; 2]]) -> bool {
    let close = |a: f64, b: f64| (a - b).abs() <= SIZE_TOLERANCE;

    found.len() == expected.len()
        && found
            .iter()
            .zip(expected)
            .all(|(a, b)| close(a[0], b[0]) && close(a[1], b[1]))
}

fn stored(
    app: &AppHandle,
    vault: &Vault,
    target: &SavedFile,
    appended: &Appended,
) -> Result<Saved, String> {
    let reuse = |index: usize, hash: &str| {
        let (part, known) = appended.reusable.get(index)?;

        (known == hash).then_some(*part)
    };

    appended
        .pdf
        .with_bytes(|_, mut whole| {
            encrypted_files::store_parts_reusing(
                app,
                vault,
                target.space,
                target.doc,
                &mut whole,
                &reuse,
            )
        })
        .ok_or(UNAVAILABLE)?
}

pub fn carry_text(
    app: &AppHandle,
    vault: &Vault,
    target: &SavedFile,
    parts: &[Uuid],
    edit: &PdfEdit,
) {
    let found = vault.access(app, |store| {
        store.attachment_words(target.space, target.doc, target.file)
    });
    let Ok(Some(found)) = found else {
        return;
    };

    let (status, text) = carried(&found.status, &found.text, edit);

    search_index::carry_text(target.doc, parts.to_vec(), status, Zeroizing::new(text));
}

fn carried(status: &str, text: &str, edit: &PdfEdit) -> (&'static str, String) {
    let pages: Vec<&str> = text.split(PAGE_BREAK).collect();
    let mut partial = status != READY;
    let mut segments = Vec::with_capacity(edit.pages.len());

    for page in &edit.pages {
        let known = pages.get(page.source).copied();

        partial |= known.is_none();
        segments.push(segment(known.unwrap_or_default(), page));
    }

    let mut joined = segments.join(&PAGE_BREAK.to_string());

    if joined.len() > TEXT_LIMIT {
        joined.truncate(joined.floor_char_boundary(TEXT_LIMIT));
        partial = true;
    }

    (if partial { PARTIAL } else { READY }, joined)
}

fn segment(known: &str, page: &PageEdit) -> String {
    let notes = page.marks.iter().filter_map(|mark| mark.text.as_deref());

    std::iter::once(known)
        .chain(notes)
        .collect::<Vec<_>>()
        .join("\n")
}
