use super::{
    encrypted_files::FILE_PART_BYTES,
    file_reading::FileReadError,
    plain_parts::{PartKey, PlainPart, decrypted_part, recent_part},
    text_and_previews::is_pdf,
};

use crate::notebook::vault::Vault;
use std::{
    ffi::c_void,
    panic::{AssertUnwindSafe, catch_unwind},
    ptr::NonNull,
    sync::mpsc,
};

use tauri::{AppHandle, Manager};
use tokio::runtime::Handle;
use uuid::Uuid;

type ReadAt = unsafe extern "C" fn(*mut c_void, *mut c_void, i64, usize) -> usize;
type ReleaseInfo = unsafe extern "C" fn(*mut c_void);

const NO_RUNTIME: &str = "PDF unavailable";

unsafe extern "C" {
    fn kladde_pdf_open_streamed(
        info: *mut c_void,
        size: usize,
        read: ReadAt,
        release: ReleaseInfo,
    ) -> *mut c_void;
}

pub struct PdfStream {
    app: AppHandle,
    runtime: Handle,
    space: Uuid,
    doc: Uuid,
    parts: Vec<Uuid>,
    size: usize,
}

impl PdfStream {
    pub async fn new(
        app: &AppHandle,
        vault: &Vault,
        space: Uuid,
        doc: Uuid,
        parts: &[Uuid],
    ) -> Result<Option<Self>, FileReadError> {
        let (Some(first), Some(last)) = (parts.first(), parts.last()) else {
            return Err(FileReadError::Invalid);
        };

        let key = |id| PartKey { space, doc, id };
        let head = decrypted_part(app, vault, key(*first)).await?;

        if !is_pdf(&head) {
            return Ok(None);
        }

        let tail = decrypted_part(app, vault, key(*last)).await?;
        let size = (parts.len() - 1)
            .checked_mul(FILE_PART_BYTES)
            .and_then(|full| full.checked_add(tail.len()))
            .ok_or(FileReadError::Invalid)?;
        let runtime =
            Handle::try_current().map_err(|_| FileReadError::from(NO_RUNTIME.to_string()))?;

        Ok(Some(Self {
            app: app.clone(),
            runtime,
            space,
            doc,
            parts: parts.to_vec(),
            size,
        }))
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
        let key = PartKey {
            space: self.space,
            doc: self.doc,
            id: *self.parts.get(index)?,
        };

        let bytes = recent_part(key).or_else(|| self.loaded(key))?;

        self.fits(index, bytes.len()).then_some(bytes)
    }

    fn read_at(&self, position: usize, out: &mut [u8]) -> usize {
        let mut written = 0;

        while written < out.len() {
            let Some(at) = position.checked_add(written) else {
                break;
            };

            let index = at / FILE_PART_BYTES;
            let Some(part) = self.part(index) else {
                break;
            };

            let Some(available) = part.get(at - index * FILE_PART_BYTES..) else {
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
