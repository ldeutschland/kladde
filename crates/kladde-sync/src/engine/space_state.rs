use super::UNKNOWN_SEQ;
use super::relay_features::Relay;
use super::relay_requests::{call, require_success, send_request};
use crate::{Error, account::Access, json_limited};
use kladde_protocol::{
    account::{BLOB_PAGE, BlobPage, SpaceState},
    compat::Feature,
};

use reqwest::{Method, StatusCode};
use std::collections::BTreeSet;
use uuid::Uuid;

const MAX_DOCS: usize = 500_000;

const MAX_BLOB_PAGES: usize = 4096;

#[derive(serde::Deserialize)]
#[serde(untagged)]
enum BlobListing {
    Whole(Vec<Uuid>),
    Page(BlobPage<Uuid>),
}

const STATE_LIMIT: usize = 48_000_000;

pub async fn remote_state(client: &reqwest::Client, access: &Access) -> Result<SpaceState, Error> {
    remote_changes(client, access, 0, &Relay::default()).await
}

pub(super) async fn remote_changes(
    client: &reqwest::Client,
    access: &Access,
    after: i64,
    relay: &Relay,
) -> Result<SpaceState, Error> {
    if relay.lacks(Feature::State) {
        return legacy_state(client, access).await;
    }

    let path = format!("v1/spaces/{}/state?after={after}", access.space);
    let response = send_request(client, access, Method::GET, &path).await?;

    if response.status() == StatusCode::NOT_FOUND {
        return legacy_state(client, access).await;
    }

    let state: SpaceState = json_limited(require_success(response)?, STATE_LIMIT).await?;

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

async fn blob_listing(
    client: &reqwest::Client,
    access: &Access,
    after: Option<Uuid>,
) -> Result<Option<BlobListing>, Error> {
    let from = after.map_or(String::new(), |id| format!("&after={id}"));
    let path = format!("v1/spaces/{}/blobs?limit={BLOB_PAGE}{from}", access.space);
    let response = send_request(client, access, Method::GET, &path).await?;

    if response.status() == StatusCode::NOT_FOUND {
        return Ok(None);
    }

    Ok(Some(
        json_limited(require_success(response)?, STATE_LIMIT).await?,
    ))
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
    client: &reqwest::Client,
    access: &Access,
    wanted: &BTreeSet<Uuid>,
) -> Result<Option<BTreeSet<Uuid>>, Error> {
    let mut found = BTreeSet::new();
    let mut after = None;

    for _ in 0..MAX_BLOB_PAGES {
        let Some(listing) = blob_listing(client, access, after).await? else {
            return Ok(None);
        };

        let page = match listing {
            BlobListing::Page(page) => page,
            BlobListing::Whole(blobs) => BlobPage { blobs, next: None },
        };

        after = next_page(after, &page)?;
        found.extend(page.blobs.into_iter().filter(|id| wanted.contains(id)));

        if after.is_none() {
            return Ok(Some(found));
        }
    }

    Err(Error::Denied)
}

async fn legacy_state(client: &reqwest::Client, access: &Access) -> Result<SpaceState, Error> {
    let path = format!("v1/spaces/{}/docs", access.space);
    let ids: Vec<Uuid> =
        json_limited(call(client, access, Method::GET, &path).await?, STATE_LIMIT).await?;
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
