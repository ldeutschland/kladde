use super::{Content, UNAVAILABLE, UNREADABLE, inbox, reader};

use crate::{
    attachments::encrypted_files::{Saved, store_parts},
    capture::web_clips::{Inbound, inbound, plain_inbound, refusal_text},
    notebook::vault::Vault,
};

use kladde_clip::Message;
use kladde_crypto::Key;
use kladde_store::{NOTEBOOK, Store};
use std::{io::Read, path::Path};
use tauri::{AppHandle, Manager};
use uuid::Uuid;
use zeroize::Zeroizing;

const WRITABLE_KINDS: [&str; 2] = ["page", "row"];
const NOT_A_PAGE: &str = "Not a notebook page";

pub(super) fn whole(
    folder: &Path,
    key: &Key,
    id: Uuid,
    content: Content,
) -> Result<Zeroizing<Vec<u8>>, String> {
    let (item, mut stream) = reader(folder, key, id)?;

    if content == Content::File || !item.holds(content) {
        return Err(UNREADABLE.into());
    }

    let mut data = Zeroizing::new(Vec::with_capacity(item.size as usize));

    stream.read_to_end(&mut data).map_err(|_| UNREADABLE)?;

    Ok(data)
}

async fn read_whole(id: Uuid, content: Content) -> Result<Zeroizing<Vec<u8>>, String> {
    let (folder, key) = inbox::folder_and_key()?;

    tauri::async_runtime::spawn_blocking(move || whole(&folder, &key, id, content))
        .await
        .map_err(|_| UNAVAILABLE)?
}

pub(super) fn text_of(data: &[u8]) -> Result<String, String> {
    std::str::from_utf8(data)
        .map(str::to_owned)
        .map_err(|_| UNREADABLE.into())
}

fn is_notebook_page(store: &Store, space: Uuid, doc: Uuid) -> Result<bool, kladde_store::Error> {
    let page = store
        .revision(doc)?
        .is_some_and(|(owner, kind, _)| owner == space && WRITABLE_KINDS.contains(&kind.as_str()));

    Ok(page && store.root_kind(space)?.as_deref() == Some(NOTEBOOK))
}

fn import_attachment(app: &AppHandle, id: Uuid, space: Uuid, doc: Uuid) -> Result<Saved, String> {
    let (folder, key) = inbox::folder_and_key()?;
    let vault = app.state::<Vault>();

    if !vault.access(app, |store| is_notebook_page(store, space, doc))? {
        return Err(NOT_A_PAGE.into());
    }

    let (item, mut stream) = reader(&folder, &key, id)?;

    if !item.holds(Content::File) {
        return Err(UNREADABLE.into());
    }

    store_parts(app, &vault, space, doc, &mut stream)
}

#[tauri::command]
pub async fn shared_text(id: Uuid) -> Result<String, String> {
    text_of(&read_whole(id, Content::Text).await?)
}

#[tauri::command]
pub async fn shared_clip(id: Uuid, plain: bool) -> Result<Inbound, String> {
    let data = read_whole(id, Content::Clip).await?;
    let message = Message::parse(&data).map_err(|_| UNREADABLE)?;

    if plain {
        return plain_inbound(&message).map_err(|_| UNREADABLE.into());
    }

    inbound(message).await.map_err(|error| refusal_text(&error))
}

#[tauri::command]
pub async fn share_import_attachment(
    app: AppHandle,
    id: Uuid,
    space: Uuid,
    doc: Uuid,
) -> Result<Saved, String> {
    tauri::async_runtime::spawn_blocking(move || import_attachment(&app, id, space, doc))
        .await
        .map_err(|_| UNAVAILABLE)?
}
