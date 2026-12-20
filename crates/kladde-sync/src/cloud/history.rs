use super::Scope;
use super::account_zone::certificate;
use super::db::{CloudDb, Record, Value};
use super::files::take;
use super::names::{
    self, AUTHOR, BASE, DIGEST, ENVELOPE, ENVELOPE_FILE, HEAD, SEQ, UPDATE, asset, digest,
    expect_kind, invalid, optional_bytes, seq_and_base,
};

use super::shared::Shared;
use crate::Error;
use kladde_crypto as c;
use kladde_protocol::{self as p, Envelope, Server, compat};
use std::ops::RangeInclusive;
use uuid::Uuid;

const REBASES: usize = 4;

const PAGE_ITEMS: i64 = 8;

const PAGE_BYTES: usize = 8 * 1024 * 1024;

const ITEM_KEYS: [&str; 4] = [AUTHOR, DIGEST, ENVELOPE, ENVELOPE_FILE];

const INLINE_KEYS: [&str; 3] = [AUTHOR, DIGEST, ENVELOPE];

const PREFETCHED_NAMES: usize = 200;

const ASSETS_AT_ONCE: usize = 16;

#[derive(Clone, Copy)]
struct Span {
    head: i64,
    base: i64,
}

pub struct Reading {
    doc: Uuid,
    cursor: i64,
    span: Span,
    rebases: usize,
    early: Option<Early>,
}

struct Early {
    window: RangeInclusive<i64>,
    records: Vec<Option<Record>>,
}

impl Drop for Early {
    fn drop(&mut self) {
        drop_assets(self.records.drain(..).flatten());
    }
}

impl Reading {
    pub fn awaits_window(&self) -> bool {
        self.early.is_none() && self.cursor < self.span.head
    }

    pub fn awaits_assets(&self) -> bool {
        self.early.as_ref().is_some_and(|early| {
            early
                .records
                .iter()
                .any(|record| stored_apart(record.as_ref()))
        })
    }
}

pub enum Planned {
    Read(Reading),
    Refused,
}

pub struct Page {
    pub replies: Vec<Server>,
    pub done: bool,
}

enum Window {
    Read,
    Gap,
    Outdated,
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

pub async fn plan<D: CloudDb>(
    shared: &Shared<D>,
    scope: &Scope,
    wanted: &[(Uuid, i64)],
) -> Result<Vec<Planned>, Error> {
    let docs: Vec<Uuid> = wanted.iter().map(|(doc, _)| *doc).collect();
    let spans = spans(shared, scope, &docs).await?;
    let mut planned = Vec::with_capacity(wanted.len());

    for (&(doc, last_seq), span) in wanted.iter().zip(spans) {
        if last_seq < 0 || last_seq > span.head {
            planned.push(Planned::Refused);

            break;
        }

        planned.push(Planned::Read(Reading {
            doc,
            cursor: last_seq.max(span.base - 1),
            span,
            rebases: REBASES,
            early: None,
        }));
    }

    Ok(planned)
}

pub async fn page<D: CloudDb>(
    shared: &Shared<D>,
    scope: &Scope,
    reading: &mut Reading,
) -> Result<Page, Error> {
    let mut replies = Vec::new();

    match read_window(shared, scope, reading, &mut replies).await? {
        Window::Outdated => {
            return Ok(Page {
                replies,
                done: true,
            });
        }
        Window::Gap => rebase(shared, scope, reading).await?,
        Window::Read => {}
    }

    let done = reading.cursor >= reading.span.head;

    if done {
        replies.push(Server::Head {
            doc: reading.doc,
            seq: reading.span.head,
        });
    }

    Ok(Page { replies, done })
}

async fn rebase<D: CloudDb>(
    shared: &Shared<D>,
    scope: &Scope,
    reading: &mut Reading,
) -> Result<(), Error> {
    if reading.rebases == 0 {
        return Err(Error::Network);
    }

    let span = spans(shared, scope, &[reading.doc]).await?[0];
    let start = span.base - 1;

    if start <= reading.cursor || start > span.head {
        return Err(Error::Network);
    }

    reading.rebases -= 1;
    reading.span = span;
    reading.cursor = start;

    Ok(())
}

fn window_of(reading: &Reading) -> RangeInclusive<i64> {
    let end = reading
        .span
        .head
        .min(reading.cursor.saturating_add(PAGE_ITEMS));

    reading.cursor + 1..=end
}

fn window_names(doc: Uuid, window: &RangeInclusive<i64>) -> Vec<String> {
    window.clone().map(|seq| names::update(doc, seq)).collect()
}

pub async fn prefetch<'a, D: CloudDb>(
    shared: &Shared<D>,
    scope: &Scope,
    readings: impl Iterator<Item = &'a mut Reading>,
) -> Result<(), Error> {
    let mut chosen = Vec::new();
    let mut wanted = Vec::new();

    for reading in readings.filter(|reading| reading.awaits_window()) {
        let window = window_of(reading);
        let names = window_names(reading.doc, &window);

        if !wanted.is_empty() && wanted.len() + names.len() > PREFETCHED_NAMES {
            break;
        }

        wanted.extend(names);
        chosen.push((reading, window));
    }

    if chosen.len() < 2 {
        return Ok(());
    }

    let mut found = shared
        .fetch(&scope.zone(), &wanted, Some(&INLINE_KEYS))
        .await?
        .into_iter();

    for (reading, window) in chosen {
        let records = found.by_ref().take(window.clone().count()).collect();

        reading.early = Some(Early { window, records });
    }

    Ok(())
}

fn stored_apart(record: Option<&Record>) -> bool {
    record.is_some_and(|record| {
        !record.fields.contains_key(ENVELOPE) && !record.fields.contains_key(ENVELOPE_FILE)
    })
}

type Slot = (usize, usize);

fn apart_slots(readings: &[&mut Reading]) -> Vec<(Slot, String)> {
    let early = readings
        .iter()
        .enumerate()
        .filter_map(|(reading, owner)| Some((reading, owner.early.as_ref()?)));

    early
        .flat_map(|(reading, early)| {
            early
                .records
                .iter()
                .enumerate()
                .filter_map(move |(at, record)| {
                    let record = record.as_ref().filter(|found| stored_apart(Some(found)))?;

                    Some(((reading, at), record.name.clone()))
                })
        })
        .take(ASSETS_AT_ONCE)
        .collect()
}

fn record_at<'r>(
    readings: &'r mut [&mut Reading],
    (reading, at): Slot,
) -> Option<&'r mut Option<Record>> {
    readings[reading].early.as_mut()?.records.get_mut(at)
}

pub async fn complete_assets<'a, D: CloudDb>(
    shared: &Shared<D>,
    scope: &Scope,
    readings: impl Iterator<Item = &'a mut Reading>,
) -> Result<(), Error> {
    let mut readings: Vec<&mut Reading> = readings.collect();
    let slots = apart_slots(&readings);

    if slots.is_empty() {
        return Ok(());
    }

    let names: Vec<String> = slots.iter().map(|(_, name)| name.clone()).collect();
    let fetched = shared
        .fetch(&scope.zone(), &names, Some(&ITEM_KEYS))
        .await?;

    for ((slot, _), record) in slots.into_iter().zip(fetched) {
        if let Some(kept) = record_at(&mut readings, slot) {
            *kept = record;
        }
    }

    Ok(())
}

async fn completed<D: CloudDb>(
    shared: &Shared<D>,
    scope: &Scope,
    mut records: Vec<Option<Record>>,
) -> Result<Vec<Option<Record>>, Error> {
    let apart: Vec<usize> = (0..records.len())
        .filter(|at| stored_apart(records[*at].as_ref()))
        .collect();

    if apart.is_empty() {
        return Ok(records);
    }

    let names: Vec<String> = apart
        .iter()
        .filter_map(|at| records[*at].as_ref().map(|record| record.name.clone()))
        .collect();
    let fetched = shared
        .fetch(&scope.zone(), &names, Some(&ITEM_KEYS))
        .await?;

    for (at, record) in apart.into_iter().zip(fetched) {
        records[at] = record;
    }

    Ok(records)
}

async fn window_records<D: CloudDb>(
    shared: &Shared<D>,
    scope: &Scope,
    reading: &mut Reading,
    window: &RangeInclusive<i64>,
) -> Result<Vec<Option<Record>>, Error> {
    match reading.early.take().filter(|early| early.window == *window) {
        Some(mut early) => completed(shared, scope, std::mem::take(&mut early.records)).await,
        None => {
            let names = window_names(reading.doc, window);

            shared.fetch(&scope.zone(), &names, Some(&ITEM_KEYS)).await
        }
    }
}

async fn read_window<D: CloudDb>(
    shared: &Shared<D>,
    scope: &Scope,
    reading: &mut Reading,
    replies: &mut Vec<Server>,
) -> Result<Window, Error> {
    let seqs = window_of(reading);
    let found = window_records(shared, scope, reading, &seqs).await?;
    let mut found = seqs.zip(found);
    let mut bytes = 0;

    while let Some((seq, record)) = found.next() {
        let Some(record) = record else {
            drop_assets(found.filter_map(|(_, rest)| rest));

            return Ok(Window::Gap);
        };

        let read = item(shared, &record).await;

        drop_assets(std::iter::once(record));
        let (envelope, certificate, size) = match read {
            Ok(read) => read,
            Err(error) => {
                drop_assets(found.filter_map(|(_, rest)| rest));

                return Err(error);
            }
        };

        if envelope.header.version > compat::FORMAT {
            drop_assets(found.filter_map(|(_, rest)| rest));
            replies.push(Server::Outdated { doc: reading.doc });

            return Ok(Window::Outdated);
        }

        reading.cursor = seq;
        bytes += size;
        replies.push(Server::Item {
            seq,
            envelope,
            certificate,
        });

        if bytes >= PAGE_BYTES {
            drop_assets(found.filter_map(|(_, rest)| rest));

            break;
        }
    }

    Ok(Window::Read)
}

pub fn drop_assets(records: impl Iterator<Item = Record>) {
    for record in records {
        for value in record.fields.values() {
            if let Value::Asset(path) = value {
                let _ = std::fs::remove_file(path);
            }
        }
    }
}

async fn item<D: CloudDb>(
    shared: &Shared<D>,
    record: &Record,
) -> Result<(Envelope, p::Certificate, usize), Error> {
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

    Ok((envelope, certificate(shared, author).await?, wire.len()))
}

async fn envelope_bytes(record: &Record) -> Result<Vec<u8>, Error> {
    if let Some(inline) = optional_bytes(record, ENVELOPE, p::MAX_WIRE)? {
        return Ok(inline.to_vec());
    }

    let path = asset(record, ENVELOPE_FILE)?.ok_or_else(invalid)?;

    take(path, p::MAX_WIRE).await
}
