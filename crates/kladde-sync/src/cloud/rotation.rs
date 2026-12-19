use super::Scope;
use super::db::{CloudDb, Failure};
use super::names::{DIGEST, Name, digest};
use super::shared::Shared;
use crate::Error;
use kladde_protocol::{self as p, account::ChainHead};
use std::collections::BTreeMap;
use uuid::Uuid;

pub async fn chain_heads<D: CloudDb>(shared: &Shared<D>, scope: &Scope) -> Result<Vec<u8>, Error> {
    let records = match shared.collect_changes(&scope.zone(), None, &[DIGEST]).await {
        Ok(collected) => collected.changed,
        Err(Failure::ZoneMissing) => Vec::new(),
        Err(failure) => return Err(shared.lost(failure)),
    };

    let mut latest: BTreeMap<(Uuid, Uuid), (u64, [u8; 32])> = BTreeMap::new();

    for record in &records {
        let Name::Counter(doc, device, counter) = Name::parse(&record.name) else {
            continue;
        };

        let hash = digest(record)?;
        let kept = latest.entry((doc, device)).or_insert((counter, hash));

        if counter > kept.0 {
            *kept = (counter, hash);
        }
    }

    let heads: Vec<ChainHead> = latest
        .into_iter()
        .map(|((doc, device), (counter, hash))| (doc, device, counter, hash))
        .collect();

    Ok(p::encode(&heads)?)
}
