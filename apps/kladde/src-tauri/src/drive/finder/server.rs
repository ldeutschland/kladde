use super::{
    changes::{self, Edit, INVALID, NOT_FOUND, NewFile, UNAVAILABLE},
    native, with_running,
};

use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    io::ErrorKind,
    os::{
        fd::AsRawFd,
        unix::fs::{FileTypeExt, PermissionsExt},
    },
    path::Path,
    time::Duration,
};

use tauri::AppHandle;
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{UnixListener, UnixStream},
};

use uuid::Uuid;

const MAX_REQUEST_BYTES: u64 = 64 * 1024;
const MAX_SOCKET_PATH_BYTES: usize = 100;
const REQUEST_LIMIT: Duration = Duration::from_secs(10);
const ACCEPT_PAUSE: Duration = Duration::from_millis(200);
const SOCKET_MODE: u32 = 0o600;
const EXPIRED: &str = "expired";
const SOCKET_FAILED: &str = "Finder connection unavailable";

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "camelCase", deny_unknown_fields)]
enum Ask {
    Item {
        id: Uuid,
    },
    Children {
        parent: Option<Uuid>,
        after: Option<Uuid>,
    },
    Everything {
        after: Option<Uuid>,
    },
    Trash {
        after: Option<Uuid>,
    },
    Anchor,
    Changes {
        anchor: String,
    },
    Fetch {
        id: Uuid,
    },
    CreateFolder {
        parent: Option<Uuid>,
        name: String,
    },
    CreateFile {
        parent: Option<Uuid>,
        name: String,
        file: Uuid,
        modified: i64,
        merge: bool,
    },
    Update {
        id: Uuid,
        name: Option<String>,
        moved: bool,
        parent: Option<Uuid>,
        file: Option<Uuid>,
        modified: i64,
        used: bool,
        #[serde(default)]
        trashed: bool,
        #[serde(default)]
        base: Option<Uuid>,
    },
    Delete {
        id: Uuid,
    },
}

fn failure(error: &str) -> Value {
    json!({ "ok": false, "error": error })
}

fn answered<T: serde::Serialize>(key: &str, outcome: Result<T, String>) -> Value {
    match outcome {
        Ok(value) => json!({ "ok": true, key: value }),
        Err(error) => failure(&error),
    }
}

fn listed(ask: &Ask) -> Option<Value> {
    with_running(|running| {
        let journal = &running.journal;

        match ask {
            Ask::Item { id } => {
                answered("item", journal.item(*id).cloned().ok_or(NOT_FOUND.into()))
            }
            Ask::Children { parent, after } => {
                answered("page", Ok(journal.children(*parent, *after)))
            }
            Ask::Everything { after } => answered("page", Ok(journal.everything(*after))),
            Ask::Trash { after } => answered("page", Ok(journal.trash(*after))),
            Ask::Anchor => answered("anchor", Ok(journal.anchor())),
            Ask::Changes { anchor } => answered(
                "changes",
                journal.changes(anchor).map_err(|_| EXPIRED.to_string()),
            ),
            _ => failure(INVALID),
        }
    })
}

fn fetched(outcome: Result<(Uuid, super::journal::Item), String>) -> Value {
    match outcome {
        Ok((file, item)) => json!({ "ok": true, "file": file, "item": item }),
        Err(error) => failure(&error),
    }
}

async fn handled(app: &AppHandle, ask: Ask) -> Value {
    match ask {
        Ask::Fetch { id } => fetched(changes::fetch(app, id).await),
        Ask::CreateFolder { parent, name } => {
            answered("item", changes::create_folder(app, parent, &name).await)
        }
        Ask::CreateFile {
            parent,
            name,
            file,
            modified,
            merge,
        } => {
            let new = NewFile {
                parent,
                name,
                file,
                modified,
                merge,
            };

            answered("item", changes::create_file(app, new).await)
        }
        Ask::Update {
            id,
            name,
            moved,
            parent,
            file,
            modified,
            used,
            trashed,
            base,
        } => {
            let edit = Edit {
                id,
                name,
                moved,
                parent,
                file,
                modified,
                used,
                trashed,
                base,
            };

            answered("item", changes::update(app, edit).await)
        }
        Ask::Delete { id } => answered("done", changes::delete(app, id).await.map(|()| true)),
        reading => listed(&reading).unwrap_or_else(|| failure(UNAVAILABLE)),
    }
}

async fn request_line(stream: &mut UnixStream) -> Option<String> {
    let mut line = String::new();
    let mut limited = BufReader::new(stream).take(MAX_REQUEST_BYTES);
    let read = tokio::time::timeout(REQUEST_LIMIT, limited.read_line(&mut line)).await;

    matches!(read, Ok(Ok(count)) if count > 0 && line.ends_with('\n')).then_some(line)
}

async fn answer(app: AppHandle, mut stream: UnixStream) {
    let Some(line) = request_line(&mut stream).await else {
        return;
    };

    let reply = match serde_json::from_str::<Ask>(&line) {
        Ok(ask) => handled(&app, ask).await,
        Err(_) => failure(INVALID),
    };

    let _ = stream.write_all(format!("{reply}\n").as_bytes()).await;
    let _ = stream.shutdown().await;
}

pub async fn serve(app: AppHandle, listener: UnixListener) {
    loop {
        let Ok((stream, _)) = listener.accept().await else {
            tokio::time::sleep(ACCEPT_PAUSE).await;
            continue;
        };

        if native::peer_trusted(stream.as_raw_fd()) {
            tauri::async_runtime::spawn(answer(app.clone(), stream));
        }
    }
}

fn clear_stale(path: &Path) -> Result<(), String> {
    match std::fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_socket() => {
            std::fs::remove_file(path).map_err(|_| SOCKET_FAILED.into())
        }
        Ok(_) => Err(SOCKET_FAILED.into()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(_) => Err(SOCKET_FAILED.into()),
    }
}

pub fn listen(path: &Path) -> Result<UnixListener, String> {
    if path.as_os_str().len() > MAX_SOCKET_PATH_BYTES {
        return Err(SOCKET_FAILED.into());
    }

    clear_stale(path)?;
    let listener = UnixListener::bind(path).map_err(|_| SOCKET_FAILED)?;
    let private = std::fs::Permissions::from_mode(SOCKET_MODE);

    std::fs::set_permissions(path, private).map_err(|_| SOCKET_FAILED)?;

    Ok(listener)
}

#[cfg(test)]
mod tests;
