use super::{
    file_reading::{FileReadError, JOINED_PARTS, listed, parts_of, prefetch_parts},
    pdf_stream::{self, PdfStream},
    text_and_previews::{
        FoundBox, FoundMatch, IndexedText, JpegCopy, MatchSlots, boxes_found, copy_bytes, is_pdf,
        jpeg_preview, matches_found,
    },
};

use crate::notebook::vault::Vault;
use std::{
    collections::BTreeMap,
    ffi::{c_char, c_void},
    mem::{ManuallyDrop, take},
    ops::Range,
    ptr::NonNull,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use tauri::AppHandle;
use uuid::Uuid;
use zeroize::Zeroizing;

const KEPT_DOCUMENTS: usize = 2;

#[cfg(target_os = "ios")]
const KEPT_BYTES: usize = 96 * 1024 * 1024;

#[cfg(not(target_os = "ios"))]
const KEPT_BYTES: usize = 512 * 1024 * 1024;
const IDLE: Duration = Duration::from_secs(90);
const SWEEP_EVERY: Duration = Duration::from_secs(30);
const STREAMED_SIZE: usize = 0;
const SEARCHED_PAGES: usize = 5000;
const SEARCH_BATCH: usize = 8;
const PAGE_BREAK: &str = "\u{c}";

type PlainRelease = unsafe extern "C" fn(*mut u8, usize, usize);
type Gate = Arc<tokio::sync::Mutex<()>>;

unsafe extern "C" {
    fn kladde_pdf_open(
        bytes: *mut u8,
        length: usize,
        capacity: usize,
        release: PlainRelease,
    ) -> *mut c_void;

    fn kladde_pdf_close(opened: *mut c_void);

    fn kladde_opened_bytes(opened: *mut c_void, bytes: *mut *const u8, length: *mut usize) -> bool;

    fn kladde_pdf_preview(
        opened: *mut c_void,
        index: usize,
        edge: usize,
        result: *mut c_void,
        copy: JpegCopy,
    ) -> usize;

    fn kladde_pdf_region(
        opened: *mut c_void,
        index: usize,
        region: *const f32,
        edge: usize,
        result: *mut c_void,
        copy: JpegCopy,
    ) -> usize;

    fn kladde_pdf_text_lines(
        opened: *mut c_void,
        index: usize,
        result: *mut c_void,
        copy: JpegCopy,
        image: *mut *mut c_void,
    ) -> i32;

    fn kladde_recognized_text_lines(
        opened: *mut c_void,
        index: usize,
        image: *mut c_void,
        result: *mut c_void,
        copy: JpegCopy,
    ) -> i32;

    fn kladde_pdf_find_boxes(
        opened: *mut c_void,
        index: usize,
        term: *const c_char,
        boxes: *mut f32,
        capacity: usize,
        image: *mut *mut c_void,
    ) -> usize;

    fn kladde_recognized_find_boxes(
        opened: *mut c_void,
        index: usize,
        image: *mut c_void,
        term: *const c_char,
        boxes: *mut f32,
        capacity: usize,
    ) -> usize;

    fn kladde_pdf_find_all(
        opened: *mut c_void,
        term: *const c_char,
        known: *const u8,
        known_length: usize,
        known_pages: usize,
        pages: *mut usize,
        matches: *mut u32,
        places: *mut u32,
        boxes: *mut f32,
        capacity: usize,
    ) -> usize;

    fn kladde_pdf_page_count(opened: *mut c_void) -> usize;
}

unsafe extern "C" fn release_plain(bytes: *mut u8, length: usize, capacity: usize) {
    if bytes.is_null() {
        return;
    }

    drop(Zeroizing::new(unsafe {
        Vec::from_raw_parts(bytes, length, capacity)
    }));
}

pub struct OpenPdf {
    native: NonNull<c_void>,
    using: Mutex<()>,
    parts: OnceLock<Vec<Uuid>>,
    size: usize,
    streamed: bool,
}

unsafe impl Send for OpenPdf {}
unsafe impl Sync for OpenPdf {}

impl OpenPdf {
    fn new(native: NonNull<c_void>, size: usize, streamed: bool) -> Arc<Self> {
        Arc::new(Self {
            native,
            using: Mutex::new(()),
            parts: OnceLock::new(),
            size,
            streamed,
        })
    }

    pub fn parts(&self) -> &[Uuid] {
        self.parts.get().map_or(&[], Vec::as_slice)
    }

    pub fn is_streamed(&self) -> bool {
        self.streamed
    }

    pub fn with<T>(&self, work: impl FnOnce(*mut c_void) -> T) -> Option<T> {
        let _using = self.using.lock().ok()?;

        Some(work(self.native.as_ptr()))
    }

    pub fn with_bytes<T>(&self, work: impl FnOnce(*mut c_void, &[u8]) -> T) -> Option<T> {
        self.with(|native| {
            let mut bytes = std::ptr::null();
            let mut length = 0;
            let found = unsafe { kladde_opened_bytes(native, &raw mut bytes, &raw mut length) };

            if !found || bytes.is_null() {
                return None;
            }

            let plain = unsafe { std::slice::from_raw_parts(bytes, length) };

            Some(work(native, plain))
        })
        .flatten()
    }
}

impl Drop for OpenPdf {
    fn drop(&mut self) {
        unsafe { kladde_pdf_close(self.native.as_ptr()) }
    }
}

pub enum Loaded {
    Pdf(Arc<OpenPdf>),
    Other(Zeroizing<Vec<u8>>),
    Unreadable,
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Key {
    space: Uuid,
    doc: Uuid,
    parts: Vec<Uuid>,
}

struct Kept {
    key: Key,
    pdf: Arc<OpenPdf>,
    used: Instant,
}

static KEPT: Mutex<Vec<Kept>> = Mutex::new(Vec::new());
static GATES: Mutex<BTreeMap<Key, Gate>> = Mutex::new(BTreeMap::new());
static SWEEPING: AtomicBool = AtomicBool::new(false);
static RECOGNIZING: Mutex<()> = Mutex::new(());

pub async fn load(
    app: &AppHandle,
    vault: &Vault,
    space: Uuid,
    doc: Uuid,
    file: Uuid,
) -> Result<Loaded, FileReadError> {
    let key = Key {
        space,
        doc,
        parts: parts_of(app, vault, space, doc, file)?,
    };

    if let Some(pdf) = kept(&key) {
        return Ok(Loaded::Pdf(pdf));
    }

    let gate = gate_of(&key);
    let held = gate.lock().await;
    let loaded = load_once(app, vault, &key).await;

    drop(held);
    release_gate(&key, &gate);

    loaded
}

async fn load_streamed(app: &AppHandle, vault: &Vault, key: &Key) -> Result<Loaded, FileReadError> {
    prefetch_parts(app, vault, key.space, key.doc, &key.parts).await?;

    let Some(stream) = PdfStream::new(app, vault, key.space, key.doc, &key.parts).await? else {
        return Ok(Loaded::Unreadable);
    };

    let opened = tokio::task::spawn_blocking(move || {
        pdf_stream::opened(stream).map(|native| OpenPdf::new(native, STREAMED_SIZE, true))
    })
    .await
    .ok()
    .flatten();

    let Some(pdf) = opened else {
        return Ok(Loaded::Unreadable);
    };

    keep(key.clone(), pdf.clone());

    Ok(Loaded::Pdf(pdf))
}

async fn load_once(app: &AppHandle, vault: &Vault, key: &Key) -> Result<Loaded, FileReadError> {
    if let Some(pdf) = kept(key) {
        return Ok(Loaded::Pdf(pdf));
    }

    if key.parts.len() > JOINED_PARTS {
        return load_streamed(app, vault, key).await;
    }

    let listed = listed(app, vault, key.space, key.doc, &key.parts).await?;

    if !is_pdf(&listed.bytes) {
        return Ok(Loaded::Other(listed.bytes));
    }

    let evenly_split = listed.evenly_split;
    let opened = tokio::task::spawn_blocking(move || open(listed.bytes))
        .await
        .ok()
        .flatten();

    let Some(pdf) = opened else {
        return Ok(Loaded::Unreadable);
    };

    if evenly_split {
        let _ = pdf.parts.set(key.parts.clone());
    }

    keep(key.clone(), pdf.clone());

    Ok(Loaded::Pdf(pdf))
}

pub fn keep_edited(space: Uuid, doc: Uuid, parts: &[Uuid], bytes: Zeroizing<Vec<u8>>) {
    if let Some(pdf) = open(bytes) {
        keep_opened(space, doc, parts, pdf);
    }
}

pub fn keep_opened(space: Uuid, doc: Uuid, parts: &[Uuid], pdf: Arc<OpenPdf>) {
    let _ = pdf.parts.set(parts.to_vec());
    let key = Key {
        space,
        doc,
        parts: parts.to_vec(),
    };

    keep(key, pdf);
}

pub fn open(mut bytes: Zeroizing<Vec<u8>>) -> Option<Arc<OpenPdf>> {
    let mut plain = ManuallyDrop::new(take(&mut *bytes));
    let size = plain.len();
    let native = unsafe {
        kladde_pdf_open(
            plain.as_mut_ptr(),
            plain.len(),
            plain.capacity(),
            release_plain,
        )
    };

    NonNull::new(native).map(|native| OpenPdf::new(native, size, false))
}

fn gate_of(key: &Key) -> Gate {
    let Ok(mut gates) = GATES.lock() else {
        return Gate::default();
    };

    gates.entry(key.clone()).or_default().clone()
}

fn release_gate(key: &Key, gate: &Gate) {
    let Ok(mut gates) = GATES.lock() else {
        return;
    };

    let unused = gates
        .get(key)
        .is_some_and(|kept| Arc::ptr_eq(kept, gate) && Arc::strong_count(gate) <= 2);

    if unused {
        gates.remove(key);
    }
}

fn kept(key: &Key) -> Option<Arc<OpenPdf>> {
    let mut kept = KEPT.lock().ok()?;
    let found = kept.iter_mut().find(|entry| entry.key == *key)?;

    found.used = Instant::now();

    Some(found.pdf.clone())
}

fn keep(key: Key, pdf: Arc<OpenPdf>) {
    let evicted = {
        let Ok(mut kept) = KEPT.lock() else {
            return;
        };

        let replaced: Vec<Kept> = take(&mut *kept)
            .into_iter()
            .filter_map(|entry| (entry.key != key).then_some(entry))
            .collect();

        *kept = replaced;
        kept.push(Kept {
            key,
            pdf,
            used: Instant::now(),
        });
        kept.sort_by_key(|entry| std::cmp::Reverse(entry.used));
        let kept_now = fitting(kept.iter().map(|entry| entry.pdf.size));

        kept.split_off(kept_now)
    };

    drop(evicted);
    sweep_later();
}

fn fitting(sizes: impl ExactSizeIterator<Item = usize>) -> usize {
    let count = sizes.len();
    let mut total = 0_usize;
    let fits = sizes
        .take(KEPT_DOCUMENTS)
        .take_while(|size| {
            total = total.saturating_add(*size);

            total <= KEPT_BYTES
        })
        .count();

    fits.max(1).min(count)
}

fn sweep_later() {
    if SWEEPING.swap(true, Ordering::SeqCst) {
        return;
    }

    tauri::async_runtime::spawn(async {
        loop {
            tokio::time::sleep(SWEEP_EVERY).await;

            if forget_idle() > 0 {
                continue;
            }

            SWEEPING.store(false, Ordering::SeqCst);

            if kept_count() > 0 {
                sweep_later();
            }

            return;
        }
    });
}

fn kept_count() -> usize {
    KEPT.lock().map_or(0, |kept| kept.len())
}

fn forget_idle() -> usize {
    let (idle, left) = {
        let Ok(mut kept) = KEPT.lock() else {
            return 0;
        };

        let (idle, busy): (Vec<Kept>, Vec<Kept>) = take(&mut *kept)
            .into_iter()
            .partition(|entry| entry.used.elapsed() >= IDLE);

        *kept = busy;

        (idle, kept.len())
    };

    drop(idle);

    left
}

#[cfg(target_os = "ios")]
pub fn forget_all() {
    let all = KEPT.lock().map(|mut kept| take(&mut *kept));

    drop(all);
}

pub fn preview_jpeg(pdf: &OpenPdf, index: usize, edge: usize) -> Option<(usize, Vec<u8>)> {
    pdf.with(|native| {
        jpeg_preview(|result, copy| unsafe {
            kladde_pdf_preview(native, index, edge, result, copy)
        })
    })
    .flatten()
}

pub fn region_jpeg(
    pdf: &OpenPdf,
    index: usize,
    region: &[f32; 4],
    edge: usize,
) -> Option<(usize, Vec<u8>)> {
    pdf.with(|native| {
        jpeg_preview(|result, copy| unsafe {
            kladde_pdf_region(native, index, region.as_ptr(), edge, result, copy)
        })
    })
    .flatten()
}

const TEXT_FOUND: i32 = 1;
const IMAGE_FOR_OCR: i32 = 2;

fn collected(work: impl FnOnce(*mut c_void, JpegCopy) -> i32) -> (i32, Zeroizing<Vec<u8>>) {
    let mut text = Zeroizing::new(Vec::new());
    let found = work((&raw mut *text).cast(), copy_bytes);

    (found, text)
}

fn one_at_a_time<T>(recognize: impl FnOnce() -> T) -> T {
    let _held = RECOGNIZING.lock();

    recognize()
}

pub fn text_lines(pdf: &OpenPdf, index: usize) -> Option<Zeroizing<Vec<u8>>> {
    let mut image = std::ptr::null_mut();
    let (found, json) = pdf.with(|native| {
        collected(|result, copy| unsafe {
            kladde_pdf_text_lines(native, index, result, copy, &raw mut image)
        })
    })?;

    match found {
        TEXT_FOUND => Some(json),
        IMAGE_FOR_OCR if !image.is_null() => {
            let native = pdf.native.as_ptr();
            let (read, json) = one_at_a_time(|| {
                collected(|result, copy| unsafe {
                    kladde_recognized_text_lines(native, index, image, result, copy)
                })
            });

            (read == TEXT_FOUND).then_some(json)
        }
        _ => None,
    }
}

pub fn found_boxes(pdf: &OpenPdf, index: usize, term: &str) -> Vec<FoundBox> {
    let mut image = std::ptr::null_mut();
    let embedded = pdf.with(|native| {
        boxes_found(term, |term, boxes, capacity| unsafe {
            kladde_pdf_find_boxes(native, index, term, boxes, capacity, &raw mut image)
        })
    });

    if image.is_null() {
        return embedded.unwrap_or_default();
    }

    let native = pdf.native.as_ptr();

    one_at_a_time(|| {
        boxes_found(term, |term, boxes, capacity| unsafe {
            kladde_recognized_find_boxes(native, index, image, term, boxes, capacity)
        })
    })
}

struct SearchBatch<'a> {
    known: &'a [&'a str],
    pages: [usize; 2],
    matches: u32,
}

fn searched_batch(
    pdf: &OpenPdf,
    slots: &MatchSlots,
    written: usize,
    batch: &mut SearchBatch,
) -> usize {
    let known = Zeroizing::new(batch.known.join(PAGE_BREAK));
    let capacity = slots.capacity.saturating_sub(written);

    if capacity == 0 {
        return 0;
    }

    pdf.with(|native| unsafe {
        kladde_pdf_find_all(
            native,
            slots.term,
            known.as_ptr(),
            known.len(),
            batch.known.len(),
            batch.pages.as_mut_ptr(),
            &raw mut batch.matches,
            slots.places.add(written * 2),
            slots.boxes.add(written * 4),
            capacity,
        )
    })
    .unwrap_or_default()
    .min(capacity)
}

pub struct Searched {
    pub matches: Vec<FoundMatch>,
    pub next: usize,
    pub pages: usize,
}

pub fn searchable_pages(pdf: &OpenPdf) -> usize {
    pdf.with(|native| unsafe { kladde_pdf_page_count(native) })
        .unwrap_or_default()
        .min(SEARCHED_PAGES)
}

pub fn found_matches(
    pdf: &OpenPdf,
    term: &str,
    indexed: &IndexedText,
    wanted: Range<usize>,
    budget: Duration,
) -> Searched {
    let pages = searchable_pages(pdf);
    let end = wanted.end.min(pages);
    let known: Vec<&str> = indexed.text.split(PAGE_BREAK).take(indexed.pages).collect();
    let started = Instant::now();
    let mut next = wanted.start.min(end);
    let matches = matches_found(term, |slots| {
        let mut written = 0;
        let mut matches = 0;

        while next < end && written < slots.capacity {
            let batch_end = (next + SEARCH_BATCH).min(end);
            let mut batch = SearchBatch {
                known: known
                    .get(next..batch_end.min(known.len()))
                    .unwrap_or_default(),
                pages: [next, batch_end],
                matches,
            };

            written += searched_batch(pdf, &slots, written, &mut batch);
            matches = batch.matches;
            next = reached(next, batch.pages[0], batch_end);

            if started.elapsed() >= budget {
                break;
            }
        }

        written
    });

    Searched {
        matches,
        next,
        pages,
    }
}

fn reached(from: usize, reported: usize, batch_end: usize) -> usize {
    if reported > from {
        return reported.min(batch_end);
    }

    batch_end
}
