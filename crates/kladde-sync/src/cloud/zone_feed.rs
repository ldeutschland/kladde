use super::db::CloudDb;
use super::names::{ACCOUNT_ZONE, named_id};
use super::shared::Shared;
use crate::Error;
use std::collections::BTreeSet;
use uuid::Uuid;

const MAX_ZONES: usize = 100_000;

const MAX_TOKEN_BYTES: usize = 64 * 1024;

const DOCUMENTS: &str = "s.";

const PARTS: &str = "p.";

#[derive(Debug, Default, PartialEq, Eq)]
pub struct ChangedSpaces {
    pub documents: BTreeSet<Uuid>,
    pub parts: BTreeSet<Uuid>,
    pub account: bool,
    pub token: Vec<u8>,
}

impl ChangedSpaces {
    pub fn any(&self) -> bool {
        self.account || !self.documents.is_empty() || !self.parts.is_empty()
    }

    fn note(&mut self, zone: &str) {
        if zone == ACCOUNT_ZONE {
            self.account = true;
        } else if let Some(space) = named_id(zone, DOCUMENTS) {
            self.documents.insert(space);
        } else if let Some(space) = named_id(zone, PARTS) {
            self.parts.insert(space);
        }
    }
}

pub async fn changed_spaces<D: CloudDb>(
    shared: &Shared<D>,
    token: Option<&[u8]>,
) -> Result<ChangedSpaces, Error> {
    shared.check_ready()?;
    let changes = shared
        .db
        .zone_changes(token)
        .await
        .map_err(|failure| shared.lost(failure))?;

    if changes.changed.len() + changes.deleted.len() > MAX_ZONES
        || changes.token.is_empty()
        || changes.token.len() > MAX_TOKEN_BYTES
    {
        return Err(Error::Denied);
    }

    let mut spaces = ChangedSpaces {
        token: changes.token,
        ..ChangedSpaces::default()
    };

    for zone in changes.changed.iter().chain(&changes.deleted) {
        spaces.note(zone);
    }

    Ok(spaces)
}
