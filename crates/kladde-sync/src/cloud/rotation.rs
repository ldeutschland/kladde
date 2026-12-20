use super::Scope;
use super::db::{CloudDb, Failure, Record};
use super::names::{self, AUTHOR, BASE, COUNT, DIGEST, Name, SEQ, digest, int, seq_and_base};
use super::shared::Shared;
use crate::Error;
use kladde_protocol::{self as p, account::ChainHead};
use std::collections::BTreeMap;
use uuid::Uuid;

const SCAN_KEYS: [&str; 3] = [SEQ, BASE, DIGEST];

const UPDATE_KEYS: [&str; 3] = [AUTHOR, COUNT, DIGEST];

struct Claim {
    doc: Uuid,
    device: Uuid,
    counter: u64,
    seq: i64,
    hash: [u8; 32],
}

fn claim_of(record: &Record, doc: Uuid, device: Uuid, counter: u64) -> Option<Claim> {
    Some(Claim {
        doc,
        device,
        counter,
        seq: int(record, SEQ).ok()?,
        hash: digest(record).ok()?,
    })
}

fn visible_claims(records: &[Record]) -> Vec<Claim> {
    let mut spans = BTreeMap::new();
    let mut claims = Vec::new();

    for record in records {
        match Name::parse(&record.name) {
            Name::Head(doc) => {
                if let Ok(span) = seq_and_base(record) {
                    spans.insert(doc, span);
                }
            }
            Name::Counter(doc, device, counter) => {
                claims.extend(claim_of(record, doc, device, counter));
            }
            _ => {}
        }
    }

    claims.retain(|claim| {
        spans
            .get(&claim.doc)
            .is_some_and(|(head, base)| (*base..=*head).contains(&claim.seq))
    });

    claims
}

fn stored_as_claimed(update: &Record, claim: &Claim) -> bool {
    let author = names::uuid(update, AUTHOR).ok();
    let counter = int(update, COUNT)
        .ok()
        .and_then(|count| u64::try_from(count).ok());

    author == Some(claim.device)
        && counter == Some(claim.counter)
        && digest(update).ok() == Some(claim.hash)
}

pub async fn chain_heads<D: CloudDb>(shared: &Shared<D>, scope: &Scope) -> Result<Vec<u8>, Error> {
    let records = match shared
        .collect_changes(&scope.zone(), None, &SCAN_KEYS)
        .await
    {
        Ok(collected) => collected.changed,
        Err(Failure::ZoneMissing) => Vec::new(),
        Err(failure) => return Err(shared.lost(failure)),
    };

    let claims = visible_claims(&records);
    let wanted: Vec<String> = claims
        .iter()
        .map(|claim| names::update(claim.doc, claim.seq))
        .collect();
    let updates = shared
        .fetch(&scope.zone(), &wanted, Some(&UPDATE_KEYS))
        .await?;
    let mut latest: BTreeMap<(Uuid, Uuid), (u64, [u8; 32])> = BTreeMap::new();

    for (claim, update) in claims.iter().zip(updates) {
        if !update.is_some_and(|update| stored_as_claimed(&update, claim)) {
            continue;
        }

        let kept = latest
            .entry((claim.doc, claim.device))
            .or_insert((claim.counter, claim.hash));

        if claim.counter > kept.0 {
            *kept = (claim.counter, claim.hash);
        }
    }

    let heads: Vec<ChainHead> = latest
        .into_iter()
        .map(|((doc, device), (counter, hash))| (doc, device, counter, hash))
        .collect();

    Ok(p::encode(&heads)?)
}
