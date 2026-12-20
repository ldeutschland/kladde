use super::UNKNOWN_SEQ;
use super::relay_features::Relay;
use crate::{Error, account::Access, remote::Remote};
use kladde_protocol::{
    account::{BLOB_PAGE, BlobPage, SpaceState},
    compat::Feature,
};

use std::collections::BTreeSet;
use uuid::Uuid;

const MAX_DOCS: usize = 500_000;

const MAX_BLOB_PAGES: usize = 4096;

pub async fn remote_state(remote: &impl Remote, access: &Access) -> Result<SpaceState, Error> {
    remote_changes(remote, access, 0, &Relay::default()).await
}

pub(super) async fn remote_changes(
    remote: &impl Remote,
    access: &Access,
    after: i64,
    relay: &Relay,
) -> Result<SpaceState, Error> {
    if relay.lacks(Feature::State) {
        return legacy_state(remote, access).await;
    }

    let Some(state) = remote.space_state(access, after).await? else {
        return legacy_state(remote, access).await;
    };

    if [
        state.docs.len(),
        state.deleted.len(),
        state.tombstones.len(),
        state.signers.len(),
    ]
    .iter()
    .any(|count| *count > MAX_DOCS)
    {
        return Err(Error::Denied);
    }

    Ok(state)
}

fn next_page(after: Option<Uuid>, page: &BlobPage<Uuid>) -> Result<Option<Uuid>, Error> {
    if page.blobs.len() > BLOB_PAGE as usize {
        return Err(Error::Denied);
    }

    match page.next {
        Some(next) if after.is_some_and(|after| next <= after) => Err(Error::Denied),
        next => Ok(next),
    }
}

pub async fn remote_blobs(
    remote: &impl Remote,
    access: &Access,
    wanted: &BTreeSet<Uuid>,
) -> Result<Option<BTreeSet<Uuid>>, Error> {
    let mut found = BTreeSet::new();
    let mut after = None;

    for _ in 0..MAX_BLOB_PAGES {
        let Some(page) = remote.blob_page(access, after).await? else {
            return Ok(None);
        };

        after = next_page(after, &page)?;
        found.extend(page.blobs.into_iter().filter(|id| wanted.contains(id)));

        if after.is_none() {
            return Ok(Some(found));
        }
    }

    Err(Error::Denied)
}

async fn legacy_state(remote: &impl Remote, access: &Access) -> Result<SpaceState, Error> {
    let ids = remote.doc_ids(access).await?;

    if ids.len() > MAX_DOCS {
        return Err(Error::Denied);
    }

    Ok(SpaceState {
        docs: ids.into_iter().map(|id| (id, UNKNOWN_SEQ)).collect(),
        deleted: Vec::new(),
        tombstones: Vec::new(),
        signers: Vec::new(),
        checkpoints: false,
        mark: None,
    })
}
