use crate::{MAX_IMAGE_BYTES, MAX_PAGE_BYTES, address};
use serde::{Deserialize, Serialize};
use std::io::{self, Read};

pub const MAX_MESSAGE: usize = 48 * 1024 * 1024;
pub const MAX_IMAGE: usize = MAX_IMAGE_BYTES;
pub const MAX_HTML: usize = MAX_PAGE_BYTES;
pub const MAX_TITLE: usize = 1000;
pub const MAX_NOTE: usize = 4000;
pub const MAX_IMAGES: usize = 20;
const VERSION: u8 = 1;

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Article,
    Page,
    Selection,
    Image,
    Link,
    Screenshot,
}

#[derive(Serialize, Deserialize, PartialEq, Eq, Debug)]
#[serde(deny_unknown_fields)]
pub struct Picture {
    pub url: String,
    pub data: String,
}

#[derive(Serialize, Deserialize, PartialEq, Eq, Debug)]
#[serde(deny_unknown_fields)]
pub struct Message {
    pub version: u8,
    pub kind: Kind,
    pub url: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub html: String,
    #[serde(default)]
    pub target: String,
    #[serde(default)]
    pub images: Vec<Picture>,
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
#[error("Invalid clip")]
pub struct InvalidMessage;

fn short_text(text: &str, limit: usize) -> bool {
    text.chars().count() <= limit
}

fn plain_address(text: &str) -> bool {
    text.len() <= address::MAX_ADDRESS && !text.chars().any(char::is_control)
}

impl Picture {
    fn fits(&self) -> bool {
        plain_address(&self.url)
            && !self.data.is_empty()
            && self.data.len() <= MAX_IMAGE.div_ceil(3) * 4
    }
}

impl Message {
    pub fn parse(bytes: &[u8]) -> Result<Self, InvalidMessage> {
        let message: Self = serde_json::from_slice(bytes).map_err(|_| InvalidMessage)?;

        message.validate()?;

        Ok(message)
    }

    pub fn validate(&self) -> Result<(), InvalidMessage> {
        let valid = self.version == VERSION
            && address::source(&self.url).is_ok()
            && short_text(&self.title, MAX_TITLE)
            && short_text(&self.note, MAX_NOTE)
            && self.html.len() <= MAX_HTML
            && self.has_html() != self.html.is_empty()
            && self.images.len() <= self.image_limit()
            && self.images.iter().all(Picture::fits)
            && self.target_fits();
        if valid { Ok(()) } else { Err(InvalidMessage) }
    }

    fn has_html(&self) -> bool {
        matches!(self.kind, Kind::Article | Kind::Page | Kind::Selection)
    }

    fn image_limit(&self) -> usize {
        match self.kind {
            Kind::Image | Kind::Screenshot => 1,
            Kind::Link => 0,
            _ => MAX_IMAGES,
        }
    }

    fn target_fits(&self) -> bool {
        let public = || address::parse(&self.target).is_ok();

        match self.kind {
            Kind::Link => public(),
            Kind::Image if self.images.len() == 1 => plain_address(&self.target),
            Kind::Image => public(),
            Kind::Screenshot => self.target.is_empty() && self.images.len() == 1,
            _ => self.target.is_empty(),
        }
    }
}

pub fn read_frame(input: &mut impl Read, limit: usize) -> io::Result<Option<Vec<u8>>> {
    let mut size = [0u8; 4];
    let (first, rest) = size.split_at_mut(1);

    match input.read_exact(first) {
        Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        other => other?,
    }

    input.read_exact(rest)?;
    let size = u32::from_ne_bytes(size) as usize;

    if size == 0 || size > limit {
        return Err(io::ErrorKind::InvalidData.into());
    }

    let mut frame = vec![0u8; size];

    input.read_exact(&mut frame)?;

    Ok(Some(frame))
}
