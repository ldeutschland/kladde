use axum::body::Body;
use futures_util::StreamExt;
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    io,
    path::{Path, PathBuf},
};

use tokio::{fs, io::AsyncWriteExt};
use uuid::Uuid;

const UNFINISHED: &str = ".writing";

pub struct Staged {
    path: PathBuf,
    pub size: usize,
    pub digest: [u8; 32],
}

const DIGEST_CHUNK: usize = 64 * 1024;

fn file_digest(path: &Path) -> io::Result<Option<(u64, [u8; 32])>> {
    use std::io::Read;

    let mut file = match std::fs::File::open(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        file => file?,
    };

    let mut hasher = Sha256::new();
    let mut chunk = vec![0u8; DIGEST_CHUNK];
    let mut size = 0u64;

    loop {
        let read = file.read(&mut chunk)?;

        if read == 0 {
            return Ok(Some((size, hasher.finalize().into())));
        }

        hasher.update(&chunk[..read]);
        size += read as u64;
    }
}

impl Drop for Staged {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

pub trait BlobStorage {
    async fn stage(&self, account: Uuid, body: Body, limit: usize) -> io::Result<Staged>;

    async fn keep(&self, staged: &Staged, account: Uuid, id: Uuid) -> io::Result<()>;

    async fn open(&self, account: Uuid, id: Uuid) -> io::Result<(fs::File, u64)>;

    async fn exists(&self, account: Uuid, id: Uuid) -> io::Result<bool>;

    async fn size(&self, account: Uuid, id: Uuid) -> io::Result<Option<u64>>;

    async fn digest(&self, account: Uuid, id: Uuid) -> io::Result<Option<(u64, [u8; 32])>>;

    async fn present(&self, account: Uuid, ids: Vec<Uuid>) -> io::Result<HashSet<Uuid>>;

    async fn erase_file(&self, account: Uuid, id: Uuid) -> io::Result<()>;

    async fn erase_account(&self, account: Uuid) -> io::Result<()>;

    async fn accounts(&self) -> io::Result<Vec<Uuid>>;

    async fn erase_unfinished(&self) -> io::Result<()>;

    async fn shelve_loose_blobs(&self) -> io::Result<()>;
}

pub struct Volume(pub PathBuf);

fn timed_out(error: &(dyn std::error::Error + 'static)) -> bool {
    std::iter::successors(Some(error), |cause| cause.source())
        .filter_map(|cause| cause.downcast_ref::<io::Error>())
        .any(|cause| cause.kind() == io::ErrorKind::TimedOut)
}

fn broken_arrival(error: axum::Error) -> io::Error {
    if timed_out(&error) {
        return io::ErrorKind::TimedOut.into();
    }

    io::ErrorKind::ConnectionAborted.into()
}

fn shelf(id: Uuid) -> String {
    format!("{:02x}", id.as_bytes()[0])
}

fn place_in(directory: &Path, id: Uuid) -> PathBuf {
    directory.join(shelf(id)).join(id.to_string())
}

fn present_in(directory: &Path, ids: Vec<Uuid>) -> io::Result<HashSet<Uuid>> {
    let mut found = HashSet::new();

    for id in ids {
        if place_in(directory, id).try_exists()? {
            found.insert(id);
        }
    }

    Ok(found)
}

async fn loose_blobs(directory: &Path) -> io::Result<Vec<Uuid>> {
    let mut loose = Vec::new();
    let mut entries = fs::read_dir(directory).await?;

    while let Some(entry) = entries.next_entry().await? {
        let named = entry.file_name().to_str().and_then(|n| n.parse().ok());
        let Some(id) = named else {
            continue;
        };

        if entry.file_type().await?.is_file() {
            loose.push(id);
        }
    }

    Ok(loose)
}

impl Volume {
    pub(super) fn directory(&self, account: Uuid) -> PathBuf {
        self.0.join(account.to_string())
    }

    fn place(&self, account: Uuid, id: Uuid) -> PathBuf {
        place_in(&self.directory(account), id)
    }
}

impl BlobStorage for Volume {
    async fn stage(&self, account: Uuid, body: Body, limit: usize) -> io::Result<Staged> {
        let directory = self.directory(account);

        fs::create_dir_all(&directory).await?;
        let mut staged = Staged {
            path: directory.join(format!("{}{UNFINISHED}", Uuid::new_v4())),
            size: 0,
            digest: [0; 32],
        };

        let mut hasher = Sha256::new();

        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&staged.path)
            .await?;
        let mut chunks = body.into_data_stream();

        while let Some(chunk) = chunks.next().await {
            let chunk = chunk.map_err(broken_arrival)?;

            staged.size += chunk.len();

            if staged.size > limit {
                return Err(io::ErrorKind::FileTooLarge.into());
            }

            hasher.update(&chunk);
            file.write_all(&chunk).await?;
        }

        file.sync_all().await?;
        staged.digest = hasher.finalize().into();

        Ok(staged)
    }

    async fn keep(&self, staged: &Staged, account: Uuid, id: Uuid) -> io::Result<()> {
        let place = self.place(account, id);

        if let Some(shelf) = place.parent() {
            fs::create_dir_all(shelf).await?;
        }

        fs::rename(&staged.path, place).await
    }

    async fn open(&self, account: Uuid, id: Uuid) -> io::Result<(fs::File, u64)> {
        let file = fs::File::open(self.place(account, id)).await?;
        let size = file.metadata().await?.len();

        Ok((file, size))
    }

    async fn exists(&self, account: Uuid, id: Uuid) -> io::Result<bool> {
        fs::try_exists(self.place(account, id)).await
    }

    async fn size(&self, account: Uuid, id: Uuid) -> io::Result<Option<u64>> {
        match fs::metadata(self.place(account, id)).await {
            Ok(metadata) => Ok(Some(metadata.len())),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    async fn digest(&self, account: Uuid, id: Uuid) -> io::Result<Option<(u64, [u8; 32])>> {
        let place = self.place(account, id);

        tokio::task::spawn_blocking(move || file_digest(&place))
            .await
            .map_err(io::Error::other)?
    }

    async fn present(&self, account: Uuid, ids: Vec<Uuid>) -> io::Result<HashSet<Uuid>> {
        let directory = self.directory(account);

        tokio::task::spawn_blocking(move || present_in(&directory, ids))
            .await
            .map_err(io::Error::other)?
    }

    async fn erase_file(&self, account: Uuid, id: Uuid) -> io::Result<()> {
        match fs::remove_file(self.place(account, id)).await {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            result => result,
        }
    }

    async fn erase_account(&self, account: Uuid) -> io::Result<()> {
        match fs::remove_dir_all(self.directory(account)).await {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            other => other,
        }
    }

    async fn accounts(&self) -> io::Result<Vec<Uuid>> {
        let mut found = Vec::new();
        let mut entries = fs::read_dir(&self.0).await?;

        while let Some(entry) = entries.next_entry().await? {
            if let Some(account) = entry.file_name().to_str().and_then(|n| n.parse().ok()) {
                found.push(account);
            }
        }

        Ok(found)
    }

    async fn erase_unfinished(&self) -> io::Result<()> {
        for account in self.accounts().await? {
            let mut entries = fs::read_dir(self.directory(account)).await?;

            while let Some(entry) = entries.next_entry().await? {
                if entry.file_name().to_string_lossy().ends_with(UNFINISHED) {
                    fs::remove_file(entry.path()).await?;
                }
            }
        }

        Ok(())
    }

    async fn shelve_loose_blobs(&self) -> io::Result<()> {
        for account in self.accounts().await? {
            let directory = self.directory(account);

            for id in loose_blobs(&directory).await? {
                fs::create_dir_all(directory.join(shelf(id))).await?;
                fs::rename(directory.join(id.to_string()), place_in(&directory, id)).await?;
            }
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn volume() -> (tempfile::TempDir, Volume) {
        let dir = tempfile::tempdir().unwrap();
        let volume = Volume(dir.path().to_path_buf());

        (dir, volume)
    }

    fn names_in(directory: &Path) -> Vec<String> {
        std::fs::read_dir(directory)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect()
    }

    fn files(volume: &Volume, account: Uuid) -> Vec<String> {
        let directory = volume.directory(account);
        let mut names = Vec::new();

        for name in names_in(&directory) {
            if directory.join(&name).is_dir() {
                names.extend(names_in(&directory.join(&name)));
            } else {
                names.push(name);
            }
        }

        names.sort();

        names
    }

    #[tokio::test]
    async fn a_stalled_upload_is_told_apart_from_a_broken_one() {
        let (_dir, volume) = volume();

        for (arrival, reported) in [
            (io::ErrorKind::TimedOut, io::ErrorKind::TimedOut),
            (
                io::ErrorKind::UnexpectedEof,
                io::ErrorKind::ConnectionAborted,
            ),
        ] {
            let broken = futures_util::stream::iter([Err::<Vec<u8>, _>(io::Error::from(arrival))]);
            let staged = volume.stage(Uuid::new_v4(), Body::from_stream(broken), 1);

            assert_eq!(staged.await.err().unwrap().kind(), reported);
        }
    }

    #[tokio::test]
    async fn a_kept_upload_lands_under_its_id_and_reads_back() {
        let (_dir, volume) = volume();
        let (account, id) = (Uuid::new_v4(), Uuid::new_v4());
        let staged = volume
            .stage(account, Body::from(vec![7u8; 100_000]), 100_000)
            .await
            .unwrap();
        assert_eq!(staged.size, 100_000);
        volume.keep(&staged, account, id).await.unwrap();
        drop(staged);
        assert_eq!(files(&volume, account), vec![id.to_string()]);
        let (mut file, size) = volume.open(account, id).await.unwrap();
        let mut read = Vec::new();

        tokio::io::AsyncReadExt::read_to_end(&mut file, &mut read)
            .await
            .unwrap();
        assert_eq!((size, read), (100_000, vec![7u8; 100_000]));
    }

    #[tokio::test]
    async fn an_oversized_or_dropped_upload_leaves_no_file() {
        let (_dir, volume) = volume();
        let account = Uuid::new_v4();
        let refused = volume.stage(account, Body::from(vec![1u8; 33]), 32).await;

        assert_eq!(
            refused.err().map(|e| e.kind()),
            Some(io::ErrorKind::FileTooLarge)
        );
        let abandoned = volume
            .stage(account, Body::from(vec![1u8; 16]), 32)
            .await
            .unwrap();
        assert_eq!(files(&volume, account).len(), 1);
        drop(abandoned);
        assert!(files(&volume, account).is_empty());
    }

    #[tokio::test]
    async fn unfinished_uploads_are_erased_and_stored_blobs_stay() {
        let (_dir, volume) = volume();
        let (account, id) = (Uuid::new_v4(), Uuid::new_v4());
        let directory = volume.0.join(account.to_string());

        std::fs::create_dir_all(directory.join(shelf(id))).unwrap();
        std::fs::write(place_in(&directory, id), b"stored").unwrap();
        std::fs::write(
            directory.join(format!("{}{UNFINISHED}", Uuid::new_v4())),
            b"cut",
        )
        .unwrap();
        volume.erase_unfinished().await.unwrap();
        assert_eq!(files(&volume, account), vec![id.to_string()]);
    }
}
