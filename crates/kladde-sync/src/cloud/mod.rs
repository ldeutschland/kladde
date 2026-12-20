pub(crate) mod account_zone;
mod blobs;
mod channel;
pub(crate) mod closings;
mod db;
mod deletions;
mod files;
mod history;
pub(crate) mod names;
mod pushes;
mod remote;
pub(crate) mod rotation;
mod shared;
mod state;
mod zone_feed;

#[cfg(any(test, feature = "cloud-fake"))]
pub mod fake;

#[cfg(feature = "fuzzing")]
pub mod fuzzing;

#[cfg(test)]
mod tests;

pub use blobs::{BlobPut, blob_record};
pub use channel::CloudChannel;
pub use db::{Changes, CloudDb, Failure, Modify, Record, Value, Watcher, ZoneChanges};
pub use names::parts_zone;
pub use remote::CloudRemote;
pub use shared::{Memo, error_of};
pub use zone_feed::ChangedSpaces;

use crate::account::Access;
use uuid::Uuid;

pub const BATCH_RECORDS: usize = 200;

#[derive(Clone, Copy, Debug)]
pub struct Scope {
    pub account: Uuid,
    pub space: Uuid,
    pub device: Uuid,
}

impl Scope {
    pub fn of(access: &Access) -> Self {
        Self {
            account: access.account,
            space: access.space,
            device: access.cert.device,
        }
    }

    pub fn zone(&self) -> String {
        names::space_zone(self.space)
    }

    pub fn parts(&self) -> String {
        names::parts_zone(self.space)
    }
}
