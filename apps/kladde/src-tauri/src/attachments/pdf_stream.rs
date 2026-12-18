use super::{
    encrypted_files::FILE_PART_BYTES,
    file_reading::{FileReadError, touch},
    part_files,
    plain_parts::{PartKey, PlainPart, decrypted_part, recent_part},
    text_and_previews::is_pdf,
};

use crate::notebook::vault::Vault;
use kladde_crypto::{
    Key,
    files::{CHUNK, LAYOUT_HEAD, Layout},
};

use std::{
    collections::VecDeque,
    ffi::c_void,
    panic::{AssertUnwindSafe, catch_unwind},
    path::{Path, PathBuf},
    ptr::NonNull,
    sync::{Arc, Mutex, OnceLock, mpsc},
};

use tauri::{AppHandle, Manager};
use tokio::runtime::Handle;
use uuid::Uuid;
use zeroize::Zeroizing;

type ReadAt = unsafe extern "C" fn(*mut c_void, *mut c_void, i64, usize) -> usize;
type ReleaseInfo = unsafe extern "C" fn(*mut c_void);
type PlainChunk = Arc<Zeroizing<Vec<u8>>>;

const NO_RUNTIME: &str = "PDF unavailable";
const PART_CHUNKS: usize = FILE_PART_BYTES / CHUNK;
const KEPT_CHUNKS: usize = 64;

unsafe extern "C" {
    fn kladde_pdf_open_streamed(
        info: *mut c_void,
        size: usize,
        read: ReadAt,
        release: ReleaseInfo,
    ) -> *mut c_void;
}

struct StoredPart {
    id: Uuid,
    key: Key,
    layout: Layout,
    length: usize,
}

impl StoredPart {
    fn found(
        app: &AppHandle,
        vault: &Vault,
        dir: &Path,
        owner: PartKey,
    ) -> Result<Option<Self>, FileReadError> {
        let PartKey { space, doc, id } = owner;
        let Some(part) = vault.read(app, |store| store.part_key(space, id))? else {
            return Ok(None);
        };

        if part.doc != doc {
            return Err(FileReadError::Invalid);
        }

        let Some(head) = part_files::read_span(dir, id, 0, LAYOUT_HEAD)? else {
            return Ok(None);
        };

        let layout = Layout::of(&head).map_err(|_| FileReadError::Invalid)?;
        let length = part_files::size(dir, id)
            .and_then(|stored| layout.plain_length(stored))
            .ok_or(FileReadError::Invalid)?;

        touch(app, vault, id);

        Ok(Some(Self {
            id,
            key: part.key,
            layout,
            length,
        }))
    }

    fn chunk(&self, dir: &Path, index: usize) -> Option<Zeroizing<Vec<u8>>> {
        let span = self.layout.span(index)?;
        let stored = part_files::read_span(dir, self.id, span.offset, span.length).ok()??;

        self.layout.opened(&self.key, index, &stored).ok()
    }
}

pub struct PdfStream {
    app: AppHandle,
    runtime: Handle,
    dir: PathBuf,
    space: Uuid,
    doc: Uuid,
    parts: Vec<Uuid>,
    size: usize,
    stored: Vec<OnceLock<Option<StoredPart>>>,
    recent: Mutex<VecDeque<(usize, PlainChunk)>>,
}

impl PdfStream {
    pub async fn new(
        app: &AppHandle,
        vault: &Vault,
        space: Uuid,
        doc: Uuid,
        parts: &[Uuid],
    ) -> Result<Option<Self>, FileReadError> {
        if parts.is_empty() {
            return Err(FileReadError::Invalid);
        }

        let runtime =
            Handle::try_current().map_err(|_| FileReadError::from(NO_RUNTIME.to_string()))?;
        let mut stream = Self {
            app: app.clone(),
            runtime,
            dir: part_files::folder(app)?,
            space,
            doc,
            parts: parts.to_vec(),
            size: 0,
            stored: parts.iter().map(|_| OnceLock::new()).collect(),
            recent: Mutex::new(VecDeque::new()),
        };

        let tail = stream.part_length(vault, parts.len() - 1).await?;

        stream.size = (parts.len() - 1)
            .checked_mul(FILE_PART_BYTES)
            .and_then(|full| full.checked_add(tail))
            .ok_or(FileReadError::Invalid)?;

        Ok(stream.starts_as_pdf(vault).await?.then_some(stream))
    }

    fn key(&self, index: usize) -> Option<PartKey> {
        Some(PartKey {
            space: self.space,
            doc: self.doc,
            id: *self.parts.get(index)?,
        })
    }

    fn stored_part(&self, index: usize) -> Option<&StoredPart> {
        let found = self.stored.get(index)?.get_or_init(|| {
            let vault = self.app.state::<Vault>();
            let key = self.key(index)?;

            StoredPart::found(&self.app, &vault, &self.dir, key)
                .ok()
                .flatten()
        });

        found.as_ref()
    }

    async fn part_length(&self, vault: &Vault, index: usize) -> Result<usize, FileReadError> {
        if let Some(stored) = self.stored_part(index) {
            return Ok(stored.length);
        }

        let key = self.key(index).ok_or(FileReadError::Invalid)?;

        Ok(decrypted_part(&self.app, vault, key).await?.len())
    }

    async fn starts_as_pdf(&self, vault: &Vault) -> Result<bool, FileReadError> {
        if let Some(stored) = self.stored_part(0) {
            let head = stored.chunk(&self.dir, 0).ok_or(FileReadError::Invalid)?;

            return Ok(is_pdf(&head));
        }

        let key = self.key(0).ok_or(FileReadError::Invalid)?;

        Ok(is_pdf(&decrypted_part(&self.app, vault, key).await?))
    }

    fn fits(&self, index: usize, length: usize) -> bool {
        if index + 1 < self.parts.len() {
            return length == FILE_PART_BYTES;
        }

        index
            .checked_mul(FILE_PART_BYTES)
            .and_then(|start| self.size.checked_sub(start))
            == Some(length)
    }

    fn loaded(&self, key: PartKey) -> Option<PlainPart> {
        let (sender, receiver) = mpsc::sync_channel(1);
        let app = self.app.clone();

        self.runtime.spawn(async move {
            let vault = app.state::<Vault>();
            let _ = sender.send(decrypted_part(&app, &vault, key).await.ok());
        });

        receiver.recv().ok().flatten()
    }

    fn part(&self, index: usize) -> Option<PlainPart> {
        let key = self.key(index)?;
        let bytes = recent_part(key).or_else(|| self.loaded(key))?;

        self.fits(index, bytes.len()).then_some(bytes)
    }

    fn cut_from_part(&self, index: usize, chunk: usize) -> Option<Zeroizing<Vec<u8>>> {
        let part = self.part(index)?;
        let rest = part.get(chunk * CHUNK..)?;

        Some(Zeroizing::new(rest[..rest.len().min(CHUNK)].to_vec()))
    }

    fn chunk_length(&self, at: usize) -> usize {
        self.size.saturating_sub(at * CHUNK).min(CHUNK)
    }

    fn recalled(&self, at: usize) -> Option<PlainChunk> {
        let mut recent = self.recent.lock().ok()?;
        let position = recent.iter().position(|(known, _)| *known == at)?;
        let entry = recent.remove(position)?;
        let chunk = entry.1.clone();

        recent.push_front(entry);

        Some(chunk)
    }

    fn remember(&self, at: usize, chunk: &PlainChunk) {
        let Ok(mut recent) = self.recent.lock() else {
            return;
        };

        recent.truncate(KEPT_CHUNKS - 1);
        recent.push_front((at, chunk.clone()));
    }

    fn decrypted(&self, at: usize) -> Option<Zeroizing<Vec<u8>>> {
        let (part, chunk) = (at / PART_CHUNKS, at % PART_CHUNKS);
        let stored = self.stored_part(part);
        let plain = stored
            .and_then(|stored| stored.chunk(&self.dir, chunk))
            .or_else(|| self.cut_from_part(part, chunk))?;

        (plain.len() == self.chunk_length(at)).then_some(plain)
    }

    fn chunk(&self, at: usize) -> Option<PlainChunk> {
        if let Some(known) = self.recalled(at) {
            return Some(known);
        }

        let chunk = Arc::new(self.decrypted(at)?);

        self.remember(at, &chunk);

        Some(chunk)
    }

    fn read_at(&self, position: usize, out: &mut [u8]) -> usize {
        let mut written = 0;

        while written < out.len() {
            let Some(at) = position.checked_add(written) else {
                break;
            };

            let Some(chunk) = self.chunk(at / CHUNK) else {
                break;
            };

            let Some(available) = chunk.get(at % CHUNK..) else {
                break;
            };

            let count = available.len().min(out.len() - written);

            if count == 0 {
                break;
            }

            out[written..written + count].copy_from_slice(&available[..count]);
            written += count;
        }

        written
    }
}

unsafe extern "C" fn read_streamed(
    info: *mut c_void,
    buffer: *mut c_void,
    position: i64,
    count: usize,
) -> usize {
    let Ok(position) = usize::try_from(position) else {
        return 0;
    };

    if info.is_null() || buffer.is_null() || count == 0 {
        return 0;
    }

    let stream = unsafe { &*info.cast::<PdfStream>() };
    let out = unsafe { std::slice::from_raw_parts_mut(buffer.cast::<u8>(), count) };

    catch_unwind(AssertUnwindSafe(|| stream.read_at(position, out))).unwrap_or(0)
}

unsafe extern "C" fn release_streamed(info: *mut c_void) {
    if !info.is_null() {
        drop(unsafe { Box::from_raw(info.cast::<PdfStream>()) });
    }
}

pub fn opened(stream: PdfStream) -> Option<NonNull<c_void>> {
    let size = stream.size;
    let info = Box::into_raw(Box::new(stream)).cast::<c_void>();

    NonNull::new(unsafe { kladde_pdf_open_streamed(info, size, read_streamed, release_streamed) })
}
