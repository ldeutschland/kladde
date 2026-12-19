use super::names::invalid;
use crate::Error;
use std::path::{Path, PathBuf};
use uuid::Uuid;

pub struct Outgoing(PathBuf);

impl Outgoing {
    pub fn path(&self) -> PathBuf {
        self.0.clone()
    }
}

impl Drop for Outgoing {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

#[cfg(unix)]
fn private_folder(folder: &Path) -> Result<(), Error> {
    use std::os::unix::fs::DirBuilderExt;

    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(folder)
        .map_err(|_| Error::Storage)
}

#[cfg(not(unix))]
fn private_folder(folder: &Path) -> Result<(), Error> {
    std::fs::create_dir_all(folder).map_err(|_| Error::Storage)
}

pub async fn outgoing(folder: &Path, bytes: &[u8]) -> Result<Outgoing, Error> {
    private_folder(folder)?;
    let path = folder.join(Uuid::new_v4().to_string());
    let file = Outgoing(path.clone());

    tokio::fs::write(&path, bytes)
        .await
        .map_err(|_| Error::Storage)?;

    Ok(file)
}

pub async fn take(path: &Path, limit: usize) -> Result<Vec<u8>, Error> {
    let read = read_limited(path, limit).await;
    let _ = tokio::fs::remove_file(path).await;

    read
}

async fn read_limited(path: &Path, limit: usize) -> Result<Vec<u8>, Error> {
    let size = tokio::fs::metadata(path)
        .await
        .map_err(|_| Error::Network)?
        .len();

    if size > limit as u64 {
        return Err(invalid());
    }

    tokio::fs::read(path).await.map_err(|_| Error::Network)
}
