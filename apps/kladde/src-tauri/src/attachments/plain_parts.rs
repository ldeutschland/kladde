use super::{
    encrypted_files::FILE_PART_BYTES,
    file_reading::{FileReadError, part_bytes},
};

use crate::notebook::vault::Vault;
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
};

use tauri::AppHandle;
use uuid::Uuid;
use zeroize::Zeroizing;

const KEPT_PARTS: usize = 4;

pub type PlainPart = Arc<Zeroizing<Vec<u8>>>;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct PartKey {
    pub space: Uuid,
    pub doc: Uuid,
    pub id: Uuid,
}

static RECENT_PARTS: Mutex<VecDeque<(PartKey, PlainPart)>> = Mutex::new(VecDeque::new());

pub async fn decrypted_part(
    app: &AppHandle,
    vault: &Vault,
    key: PartKey,
) -> Result<PlainPart, FileReadError> {
    if let Some(bytes) = recent_part(key) {
        return Ok(bytes);
    }

    let bytes = Arc::new(part_bytes(app, vault, key.space, key.doc, key.id).await?);

    if bytes.len() <= FILE_PART_BYTES {
        remember_part(key, &bytes);
    }

    Ok(bytes)
}

pub fn recent_part(key: PartKey) -> Option<PlainPart> {
    let mut recent = RECENT_PARTS.lock().ok()?;
    let position = recent.iter().position(|(known, _)| *known == key)?;
    let entry = recent.remove(position)?;
    let bytes = entry.1.clone();

    recent.push_front(entry);

    Some(bytes)
}

#[cfg(target_os = "ios")]
pub fn forget_recent() {
    let recent = RECENT_PARTS
        .lock()
        .map(|mut parts| std::mem::take(&mut *parts));

    drop(recent);
}

fn remember_part(key: PartKey, bytes: &PlainPart) {
    let Ok(mut recent) = RECENT_PARTS.lock() else {
        return;
    };

    recent.retain(|(known, _)| *known != key);
    recent.truncate(KEPT_PARTS - 1);
    recent.push_front((key, bytes.clone()));
}
