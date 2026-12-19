use super::Scope;
use super::account_zone::certificate;
use super::db::{CloudDb, Record};
use super::files::take;
use super::names::{
    self, AUTHOR, BASE, DIGEST, ENVELOPE, ENVELOPE_FILE, HEAD, SEQ, UPDATE, asset, digest,
    expect_kind, invalid, optional_bytes, seq_and_base,
};

use super::shared::Shared;
use crate::Error;
use kladde_crypto as c;
use kladde_protocol::{self as p, Envelope, Server, compat};
use uuid::Uuid;

const REBASES: usize = 4;

const WINDOW: i64 = 200;

const ITEM_KEYS: [&str; 4] = [AUTHOR, DIGEST, ENVELOPE, ENVELOPE_FILE];

#[derive(Clone, Copy)]
struct Span {
    head: i64,
    base: i64,
}

pub enum Served {
    Replies(Vec<Server>),
    Refused,
}

async fn spans<D: CloudDb>(
    shared: &Shared<D>,
    scope: &Scope,
    docs: &[Uuid],
) -> Result<Vec<Span>, Error> {
    let heads: Vec<String> = docs.iter().map(|doc| names::head(*doc)).collect();
    let found = shared
        .fetch(&scope.zone(), &heads, Some(&[SEQ, BASE]))
        .await?;

    found.iter().map(|head| span_of(head.as_ref())).collect()
}

fn span_of(head: Option<&Record>) -> Result<Span, Error> {
    let Some(head) = head else {
        return Ok(Span { head: 0, base: 0 });
    };

    expect_kind(head, HEAD)?;
    let (head, base) = seq_and_base(head)?;

    Ok(Span { head, base })
}

pub async fn serve<D: CloudDb>(
    shared: &Shared<D>,
    scope: &Scope,
    wanted: &[(Uuid, i64)],
) -> Result<Vec<Served>, Error> {
    let docs: Vec<Uuid> = wanted.iter().map(|(doc, _)| *doc).collect();
    let spans = spans(shared, scope, &docs).await?;
    let mut served = Vec::with_capacity(wanted.len());

    for (&(doc, last_seq), span) in wanted.iter().zip(spans) {
        if last_seq < 0 || last_seq > span.head {
            served.push(Served::Refused);

            return Ok(served);
        }

        served.push(Served::Replies(
            history(shared, scope, doc, last_seq, span).await?,
        ));
    }

    Ok(served)
}

async fn history<D: CloudDb>(
    shared: &Shared<D>,
    scope: &Scope,
    doc: Uuid,
    last_seq: i64,
    mut span: Span,
) -> Result<Vec<Server>, Error> {
    let mut cursor = last_seq.max(span.base - 1);
    let mut replies = Vec::new();

    for _ in 0..REBASES {
        let (items, complete) = items_from(shared, scope, doc, cursor, span.head).await?;

        for (seq, envelope, certificate) in items {
            if envelope.header.version > compat::FORMAT {
                replies.push(Server::Outdated { doc });

                return Ok(replies);
            }

            cursor = seq;
            replies.push(Server::Item {
                seq,
                envelope,
                certificate,
            });
        }

        if complete {
            replies.push(Server::Head {
                doc,
                seq: span.head,
            });

            return Ok(replies);
        }

        (span, cursor) = rebase(shared, scope, doc, cursor).await?;
    }

    Err(Error::Network)
}

async fn rebase<D: CloudDb>(
    shared: &Shared<D>,
    scope: &Scope,
    doc: Uuid,
    cursor: i64,
) -> Result<(Span, i64), Error> {
    let span = spans(shared, scope, &[doc]).await?[0];
    let start = span.base - 1;

    if start <= cursor || start > span.head {
        return Err(Error::Network);
    }

    Ok((span, start))
}

type Item = (i64, Envelope, p::Certificate);

async fn items_from<D: CloudDb>(
    shared: &Shared<D>,
    scope: &Scope,
    doc: Uuid,
    cursor: i64,
    head: i64,
) -> Result<(Vec<Item>, bool), Error> {
    let mut items = Vec::new();
    let mut next = cursor;

    while next < head {
        let end = head.min(next.saturating_add(WINDOW));

        if !window_items(shared, scope, doc, next + 1..=end, &mut items).await? {
            return Ok((items, false));
        }

        next = end;
    }

    Ok((items, true))
}

async fn window_items<D: CloudDb>(
    shared: &Shared<D>,
    scope: &Scope,
    doc: Uuid,
    seqs: std::ops::RangeInclusive<i64>,
    items: &mut Vec<Item>,
) -> Result<bool, Error> {
    let names: Vec<String> = seqs.clone().map(|seq| names::update(doc, seq)).collect();
    let found = shared
        .fetch(&scope.zone(), &names, Some(&ITEM_KEYS))
        .await?;
    let mut found = seqs.zip(found);

    while let Some((seq, record)) = found.next() {
        let Some(record) = record else {
            drop_assets(found.filter_map(|(_, rest)| rest));

            return Ok(false);
        };

        items.push(item(shared, seq, &record).await?);
    }

    Ok(true)
}

pub fn drop_assets(records: impl Iterator<Item = Record>) {
    for record in records {
        for value in record.fields.values() {
            if let super::db::Value::Asset(path) = value {
                let _ = std::fs::remove_file(path);
            }
        }
    }
}

async fn item<D: CloudDb>(shared: &Shared<D>, seq: i64, record: &Record) -> Result<Item, Error> {
    expect_kind(record, UPDATE)?;
    let wire = envelope_bytes(record).await?;

    if c::digest(&wire) != digest(record)? {
        return Err(invalid());
    }

    let envelope: Envelope = p::decode(&wire)?;
    let author = names::uuid(record, AUTHOR)?;

    if envelope.header.device != author {
        return Err(invalid());
    }

    Ok((seq, envelope, certificate(shared, author).await?))
}

async fn envelope_bytes(record: &Record) -> Result<Vec<u8>, Error> {
    if let Some(inline) = optional_bytes(record, ENVELOPE, p::MAX_WIRE)? {
        return Ok(inline.to_vec());
    }

    let path = asset(record, ENVELOPE_FILE)?.ok_or_else(invalid)?;

    take(path, p::MAX_WIRE).await
}
