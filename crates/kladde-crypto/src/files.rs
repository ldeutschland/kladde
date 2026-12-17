use crate::{Invalid, Key, random};
use chacha20poly1305::{
    XChaCha20Poly1305,
    aead::stream::{DecryptorBE32, EncryptorBE32, NewStream, StreamBE32, StreamPrimitive},
};

use serde::{
    Deserialize, Deserializer, Serialize,
    de::{Error, SeqAccess, Visitor},
};

use std::ops::RangeInclusive;
use zeroize::Zeroizing;

pub const CHUNK: usize = 65536;
pub const LAYOUT_HEAD: usize = 32;
const MAX_CHUNKS: usize = kladde_protocol::MAX_ATTACHMENT_BYTES.div_ceil(CHUNK);
const TAG: usize = 16;
const SEALED_CHUNK: usize = CHUNK + TAG;
const LENGTH_PREFIX: usize = 3;
const STORED_CHUNK: usize = LENGTH_PREFIX + SEALED_CHUNK;
const LAST_CHUNKS: [(usize, RangeInclusive<usize>); 3] = [
    (1, TAG..=0x7f),
    (2, 0x80..=0x3fff),
    (LENGTH_PREFIX, 0x4000..=SEALED_CHUNK),
];

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct File {
    version: u8,
    nonce: [u8; 19],
    #[serde(deserialize_with = "read_chunks")]
    chunks: Vec<Vec<u8>>,
}

fn read_chunks<'de, D: Deserializer<'de>>(decoder: D) -> Result<Vec<Vec<u8>>, D::Error> {
    struct FileChunks;

    impl<'de> Visitor<'de> for FileChunks {
        type Value = Vec<Vec<u8>>;

        fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
            formatter.write_str("a bounded sequence of encrypted file chunks")
        }

        fn visit_seq<S: SeqAccess<'de>>(self, mut seq: S) -> Result<Self::Value, S::Error> {
            if seq.size_hint().is_some_and(|n| n > MAX_CHUNKS) {
                return Err(S::Error::custom("Too many file chunks"));
            }

            let mut chunks = Vec::new();

            while let Some(bytes) = seq.next_element::<serde_bytes::ByteBuf>()? {
                if chunks.len() == MAX_CHUNKS || !(16..=CHUNK + 16).contains(&bytes.len()) {
                    return Err(S::Error::custom("Invalid file chunk"));
                }

                chunks.push(bytes.into_vec());
            }

            Ok(chunks)
        }
    }

    decoder.deserialize_seq(FileChunks)
}

pub fn encrypt(key: &Key, data: &[u8]) -> Result<File, Invalid> {
    if data.len() > kladde_protocol::MAX_ATTACHMENT_BYTES {
        return Err(Invalid);
    }

    let nonce = random();
    let mut stream = EncryptorBE32::<XChaCha20Poly1305>::new(key.as_ref().into(), (&nonce).into());
    let mut chunks = Vec::new();
    let mut rest = data;

    while rest.len() > CHUNK {
        chunks.push(stream.encrypt_next(&rest[..CHUNK]).map_err(|_| Invalid)?);

        rest = &rest[CHUNK..]
    }

    chunks.push(stream.encrypt_last(rest).map_err(|_| Invalid)?);

    Ok(File {
        version: 1,
        nonce,
        chunks,
    })
}

pub fn decrypt(key: &Key, file: &File) -> Result<Zeroizing<Vec<u8>>, Invalid> {
    if file.version != 1 || file.chunks.len() > MAX_CHUNKS {
        return Err(Invalid);
    }

    let (last, rest) = file.chunks.split_last().ok_or(Invalid)?;
    let mut out = Zeroizing::new(Vec::with_capacity(file.chunks.len() * CHUNK));
    let mut stream =
        DecryptorBE32::<XChaCha20Poly1305>::new(key.as_ref().into(), (&file.nonce).into());
    for c in rest {
        if c.len() != CHUNK + 16 {
            return Err(Invalid);
        }

        out.extend_from_slice(&Zeroizing::new(
            stream.decrypt_next(c.as_slice()).map_err(|_| Invalid)?,
        ))
    }

    if last.len() > CHUNK + 16 {
        return Err(Invalid);
    }

    out.extend_from_slice(&Zeroizing::new(
        stream.decrypt_last(last.as_slice()).map_err(|_| Invalid)?,
    ));

    Ok(out)
}

pub struct Layout {
    nonce: [u8; 19],
    chunks: usize,
    first: usize,
}

pub struct Span {
    pub offset: u64,
    pub length: usize,
}

fn taken<'a, T: Deserialize<'a>>(bytes: &'a [u8]) -> Result<(T, &'a [u8]), Invalid> {
    postcard::take_from_bytes(bytes).map_err(|_| Invalid)
}

fn last_sealed(stored: usize) -> Option<usize> {
    LAST_CHUNKS.iter().find_map(|(prefix, lengths)| {
        let sealed = stored.checked_sub(*prefix)?;

        lengths.contains(&sealed).then_some(sealed)
    })
}

impl Layout {
    pub fn of(head: &[u8]) -> Result<Self, Invalid> {
        let (version, rest) = taken::<u8>(head)?;
        let (nonce, rest) = taken::<[u8; 19]>(rest)?;
        let (chunks, rest) = taken::<u32>(rest)?;
        let chunks = usize::try_from(chunks).map_err(|_| Invalid)?;

        if version != 1 || chunks == 0 || chunks > MAX_CHUNKS {
            return Err(Invalid);
        }

        Ok(Self {
            nonce,
            chunks,
            first: head.len() - rest.len(),
        })
    }

    pub fn chunks(&self) -> usize {
        self.chunks
    }

    pub fn span(&self, index: usize) -> Option<Span> {
        (index < self.chunks).then(|| Span {
            offset: (self.first + index * STORED_CHUNK) as u64,
            length: STORED_CHUNK,
        })
    }

    pub fn plain_length(&self, stored: u64) -> Option<usize> {
        let before = self.first + (self.chunks - 1) * STORED_CHUNK;
        let last = usize::try_from(stored).ok()?.checked_sub(before)?;

        Some((self.chunks - 1) * CHUNK + last_sealed(last)? - TAG)
    }

    pub fn opened(
        &self,
        key: &Key,
        index: usize,
        stored: &[u8],
    ) -> Result<Zeroizing<Vec<u8>>, Invalid> {
        let last = index + 1 == self.chunks;
        let (length, rest) = taken::<u32>(stored)?;
        let length = usize::try_from(length).map_err(|_| Invalid)?;
        let whole = if last {
            rest.len() == length
        } else {
            length == SEALED_CHUNK
        };

        let sealed = rest.get(..length).filter(|_| whole && index < self.chunks);
        let position = u32::try_from(index).map_err(|_| Invalid)?;
        let stream =
            StreamBE32::<XChaCha20Poly1305>::new(key.as_ref().into(), (&self.nonce).into());

        stream
            .decrypt(position, last, sealed.ok_or(Invalid)?)
            .map(Zeroizing::new)
            .map_err(|_| Invalid)
    }
}
