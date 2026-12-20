use serde::{Deserialize, Serialize};
use uuid::Uuid;

const MAX_TITLE_CHARS: usize = 200;
const MAX_INDEX: u16 = 255;
const MAX_TEXT_BYTES: u64 = 512 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Content {
    File,
    Text,
    Clip,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum Place {
    QuickNotes { space: Option<Uuid> },
    WebClips { space: Option<Uuid> },
    Notebook { space: Uuid },
    Page { space: Uuid, id: Uuid },
    Database { space: Uuid, id: Uuid },
    Folder { space: Uuid, id: Uuid },
    DriveInbox,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Routing {
    pub content: Content,
    pub batch: Uuid,
    pub index: u16,
    pub title: String,
    pub place: Place,
}

impl Content {
    fn holds(self, size: u64) -> bool {
        match self {
            Self::File => true,
            Self::Text => size <= MAX_TEXT_BYTES,
            Self::Clip => size <= kladde_clip::MAX_MESSAGE as u64,
        }
    }
}

impl Place {
    fn takes(self, content: Content) -> bool {
        match self {
            Self::Folder { .. } | Self::DriveInbox => content == Content::File,
            Self::WebClips { .. } => content == Content::Clip,
            _ => true,
        }
    }
}

fn plain_title(title: &str) -> bool {
    title.chars().count() <= MAX_TITLE_CHARS && !title.chars().any(char::is_control)
}

impl Routing {
    pub fn fits(&self, size: u64) -> bool {
        self.index <= MAX_INDEX
            && plain_title(&self.title)
            && self.content.holds(size)
            && self.place.takes(self.content)
    }
}
