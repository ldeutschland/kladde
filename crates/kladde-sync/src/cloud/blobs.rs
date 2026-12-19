use super::Scope;
use super::db::{CloudDb, Failure};
use super::names::named_id;
use super::shared::Shared;
use crate::Error;
use kladde_protocol::account::{BLOB_PAGE, BlobPage};
use uuid::Uuid;

const MAX_LISTED: usize = 4_000_000;

pub async fn listing<D: CloudDb>(shared: &Shared<D>, scope: &Scope) -> Result<Vec<Uuid>, Error> {
    let mut blobs = Vec::new();
    let mut token: Option<Vec<u8>> = None;

    loop {
        let page = match shared.changes(&scope.parts(), token.as_deref(), &[]).await {
            Ok(page) => page,
            Err(Failure::ZoneMissing) => return Ok(Vec::new()),
            Err(failure) => return Err(shared.lost(failure)),
        };

        blobs.extend(
            page.changed
                .iter()
                .filter_map(|record| named_id(&record.name, "b.")),
        );
        token = Some(page.token);

        if blobs.len() > MAX_LISTED {
            return Err(Error::Denied);
        }

        if !page.more {
            blobs.sort_unstable();
            blobs.dedup();

            return Ok(blobs);
        }
    }
}

pub async fn blob_page<D: CloudDb>(
    shared: &Shared<D>,
    scope: &Scope,
    after: Option<Uuid>,
) -> Result<Option<BlobPage<Uuid>>, Error> {
    let listed = match (after, shared.listing(scope.space)) {
        (Some(_), Some(cached)) => cached,
        _ => {
            let fresh = listing(shared, scope).await?;

            shared.keep_listing(scope.space, fresh.clone());

            fresh
        }
    };

    let start = after.map_or(0, |after| listed.partition_point(|id| *id <= after));
    let blobs: Vec<Uuid> = listed[start..]
        .iter()
        .take(BLOB_PAGE as usize)
        .copied()
        .collect();
    let more = start + blobs.len() < listed.len();

    Ok(Some(BlobPage {
        next: more.then(|| blobs.last().copied()).flatten(),
        blobs,
    }))
}
