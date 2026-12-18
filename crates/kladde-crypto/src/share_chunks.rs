use crate::{Invalid, Key, random};
use chacha20poly1305::{
    ChaCha20Poly1305, KeyInit,
    aead::{Aead, Payload},
};

use std::io::{self, Read};
use uuid::Uuid;
use zeroize::Zeroizing;

pub const SHARE_MAGIC: [u8; 4] = *b"KLSD";
pub const SHARE_VERSION: u8 = 1;
pub const SHARE_CHUNK: usize = 1 << 20;
pub const MAX_SHARE_HEADER: usize = 4096;
pub const MAX_SHARE_BYTES: u64 = 2 << 30;

const CONTEXT: &[u8] = b"kladde-share-drive-v1";
const NONCE: usize = 12;
const TAG: usize = 16;
const LAST: u8 = 1;
const MORE: u8 = 0;

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum ShareError {
    #[error("Not a shared Drive file")]
    Format,
    #[error("Shared Drive file is damaged")]
    Damaged,
    #[error("Shared Drive file is too large")]
    TooLarge,
}

fn additional(id: &Uuid, index: u32, last: bool) -> Vec<u8> {
    [
        CONTEXT,
        id.as_bytes(),
        &index.to_be_bytes(),
        &[u8::from(last)],
    ]
    .concat()
}

fn cipher(key: &Key) -> ChaCha20Poly1305 {
    ChaCha20Poly1305::new(key.as_ref().into())
}

pub struct ShareReader<R> {
    source: R,
    cipher: ChaCha20Poly1305,
    id: Uuid,
    index: u32,
    total: u64,
    expected: Option<u64>,
    done: bool,
    plain: Zeroizing<Vec<u8>>,
    at: usize,
}

impl<R: Read> ShareReader<R> {
    pub fn open(
        mut source: R,
        key: &Key,
        id: Uuid,
    ) -> Result<(Zeroizing<Vec<u8>>, Self), ShareError> {
        let mut head = [0; 5];

        source
            .read_exact(&mut head)
            .map_err(|_| ShareError::Format)?;

        if head[..4] != SHARE_MAGIC || head[4] != SHARE_VERSION {
            return Err(ShareError::Format);
        }

        let mut reader = Self {
            source,
            cipher: cipher(key),
            id,
            index: 0,
            total: 0,
            expected: None,
            done: false,
            plain: Zeroizing::new(Vec::new()),
            at: 0,
        };

        let (header, last) = reader.record(MAX_SHARE_HEADER)?;

        if last || header.is_empty() {
            return Err(ShareError::Damaged);
        }

        Ok((header, reader))
    }

    pub fn expect_size(&mut self, size: u64) {
        self.expected = Some(size);
    }

    fn limit(&self) -> u64 {
        self.expected
            .unwrap_or(MAX_SHARE_BYTES)
            .min(MAX_SHARE_BYTES)
    }

    fn fill(&mut self, bytes: &mut [u8]) -> Result<(), ShareError> {
        self.source
            .read_exact(bytes)
            .map_err(|_| ShareError::Damaged)
    }

    fn record(&mut self, limit: usize) -> Result<(Zeroizing<Vec<u8>>, bool), ShareError> {
        let mut length = [0; 4];
        let mut flag = [0; 1];
        let mut nonce = [0; NONCE];

        self.fill(&mut length)?;
        self.fill(&mut flag)?;
        self.fill(&mut nonce)?;
        let length = u32::from_be_bytes(length) as usize;

        if !(TAG + 1..=limit + TAG).contains(&length) || flag[0] > LAST {
            return Err(ShareError::Damaged);
        }

        let mut sealed = Zeroizing::new(vec![0; length]);

        self.fill(&mut sealed)?;
        let last = flag[0] == LAST;
        let aad = additional(&self.id, self.index, last);
        let plain = self
            .cipher
            .decrypt(
                (&nonce).into(),
                Payload {
                    msg: &sealed,
                    aad: &aad,
                },
            )
            .map_err(|_| ShareError::Damaged)?;

        self.index = self.index.checked_add(1).ok_or(ShareError::TooLarge)?;

        Ok((Zeroizing::new(plain), last))
    }

    fn ended(&mut self) -> Result<(), ShareError> {
        let mut extra = [0; 1];

        if !matches!(self.source.read(&mut extra), Ok(0)) {
            return Err(ShareError::Damaged);
        }

        if self.expected.is_some_and(|size| size != self.total) {
            return Err(ShareError::Damaged);
        }

        self.done = true;

        Ok(())
    }

    fn next_chunk(&mut self) -> Result<(), ShareError> {
        let (plain, last) = self.record(SHARE_CHUNK)?;

        self.total += plain.len() as u64;

        if self.total > self.limit() {
            return Err(ShareError::TooLarge);
        }

        if last {
            self.ended()?;
        }

        self.plain = plain;
        self.at = 0;

        Ok(())
    }
}

impl<R: Read> Read for ShareReader<R> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        while self.at == self.plain.len() {
            if self.done {
                return Ok(0);
            }

            self.next_chunk().map_err(io::Error::other)?;
        }

        let count = out.len().min(self.plain.len() - self.at);

        out[..count].copy_from_slice(&self.plain[self.at..self.at + count]);
        self.at += count;

        Ok(count)
    }
}

fn seal_record(
    cipher: &ChaCha20Poly1305,
    id: &Uuid,
    index: u32,
    last: bool,
    plain: &[u8],
) -> Result<Vec<u8>, Invalid> {
    let nonce: [u8; NONCE] = random();
    let aad = additional(id, index, last);
    let sealed = cipher
        .encrypt(
            (&nonce).into(),
            Payload {
                msg: plain,
                aad: &aad,
            },
        )
        .map_err(|_| Invalid)?;
    let length = u32::try_from(sealed.len()).map_err(|_| Invalid)?;

    Ok([
        &length.to_be_bytes()[..],
        &[if last { LAST } else { MORE }],
        &nonce,
        &sealed,
    ]
    .concat())
}

pub fn seal_share(
    key: &Key,
    id: Uuid,
    header: &[u8],
    data: &[u8],
    chunk: usize,
) -> Result<Vec<u8>, Invalid> {
    let valid = !header.is_empty()
        && header.len() <= MAX_SHARE_HEADER
        && !data.is_empty()
        && (data.len() as u64) <= MAX_SHARE_BYTES
        && (1..=SHARE_CHUNK).contains(&chunk);

    if !valid {
        return Err(Invalid);
    }

    let cipher = cipher(key);
    let mut out = [&SHARE_MAGIC[..], &[SHARE_VERSION]].concat();

    out.extend(seal_record(&cipher, &id, 0, false, header)?);
    let pieces: Vec<&[u8]> = data.chunks(chunk).collect();

    for (offset, piece) in pieces.iter().enumerate() {
        let index = u32::try_from(offset + 1).map_err(|_| Invalid)?;

        out.extend(seal_record(
            &cipher,
            &id,
            index,
            offset + 1 == pieces.len(),
            piece,
        )?);
    }

    Ok(out)
}
