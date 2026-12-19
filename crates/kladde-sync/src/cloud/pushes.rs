use super::Scope;
use super::account_zone::delete_quietly;
use super::db::{CloudDb, Failure, Modify, Record, Value};
use super::files::{Outgoing, outgoing};
use super::names::{
    self, AUTHOR, BASE, COUNT, COUNTER, DIGEST, ENVELOPE, ENVELOPE_FILE, HEAD, SEQ, SNAPSHOT,
    UPDATE, digest, int, invalid, optional_uuid, seq_and_base, text_of,
};

use super::shared::Shared;
use crate::Error;
use kladde_crypto as c;
use kladde_protocol::{self as p, Envelope, Header, Kind, Server};
use uuid::Uuid;

const CAS_ATTEMPTS: usize = 8;

const NAME_WINDOW: i64 = 200;

const MAX_SPAN: i64 = 100_000;

pub const INLINE_LIMIT: usize = 16 * 1024;

pub struct Push {
    pub envelope: Envelope,
    pub snapshot: Option<(Option<Uuid>, i64)>,
}

struct Seen {
    head: Option<Record>,
    tombstoned: bool,
    earlier: Option<Record>,
}

#[derive(Clone, Copy)]
struct Position {
    seq: i64,
    base: i64,
    snapshot: Option<Uuid>,
}

enum Stored {
    Done,
    Lost,
    Full,
}

fn kind_fits(push: &Push) -> bool {
    let kind = push.envelope.header.kind;

    match push.snapshot {
        None => kind == Kind::Update,
        Some(_) => matches!(kind, Kind::Snapshot | Kind::Checkpoint),
    }
}

fn accept(scope: &Scope, push: &Push) -> Result<(), Error> {
    push.envelope.validate()?;
    let header = &push.envelope.header;

    if header.space != scope.space
        || header.device != scope.device
        || header.counter > i64::MAX as u64
        || !kind_fits(push)
    {
        return Err(Error::Denied);
    }

    Ok(())
}

pub async fn push<D: CloudDb>(
    shared: &Shared<D>,
    scope: &Scope,
    push: Push,
) -> Result<Server, Error> {
    accept(scope, &push)?;
    let wire = p::encode(&push.envelope)?;
    let digest = c::digest(&wire);

    shared.ensure_space_zone(&scope.zone(), scope.space).await?;

    for _ in 0..CAS_ATTEMPTS {
        if let Some(reply) = attempt(shared, scope, &push, &wire, digest).await? {
            return Ok(reply);
        }
    }

    Err(Error::Busy)
}

async fn look<D: CloudDb>(
    shared: &Shared<D>,
    scope: &Scope,
    header: &Header,
) -> Result<Seen, Error> {
    let wanted = [
        names::head(header.doc),
        names::tombstone(header.doc),
        names::counter(header.doc, header.device, header.counter),
    ];
    let keys = Some(&[SEQ, BASE, SNAPSHOT, DIGEST][..]);
    let mut found = shared
        .fetch(&scope.zone(), &wanted, keys)
        .await?
        .into_iter();

    Ok(Seen {
        head: found.next().flatten(),
        tombstoned: found.next().flatten().is_some(),
        earlier: found.next().flatten(),
    })
}

fn position(head: Option<&Record>) -> Result<Position, Error> {
    let Some(head) = head else {
        return Ok(Position {
            seq: 0,
            base: 0,
            snapshot: None,
        });
    };

    names::expect_kind(head, HEAD)?;
    let (seq, base) = seq_and_base(head)?;

    Ok(Position {
        seq,
        base,
        snapshot: optional_uuid(head, SNAPSHOT)?,
    })
}

fn repeated(doc: Uuid, earlier: &Record, wanted: [u8; 32]) -> Result<Server, Error> {
    if digest(earlier)? != wanted {
        return Ok(Server::Conflict);
    }

    Ok(Server::Ack {
        doc,
        seq: int(earlier, SEQ)?,
    })
}

fn continues(push: &Push, at: Position) -> bool {
    match push.snapshot {
        Some((parent, covers)) => parent == at.snapshot && covers == at.seq,
        None => Some(push.envelope.header.snapshot) == at.snapshot,
    }
}

async fn attempt<D: CloudDb>(
    shared: &Shared<D>,
    scope: &Scope,
    push: &Push,
    wire: &[u8],
    wanted: [u8; 32],
) -> Result<Option<Server>, Error> {
    let header = &push.envelope.header;
    let seen = look(shared, scope, header).await?;

    if seen.tombstoned {
        return Err(Error::Denied);
    }

    if let Some(earlier) = &seen.earlier {
        return repeated(header.doc, earlier, wanted).map(Some);
    }

    let at = position(seen.head.as_ref())?;

    if !continues(push, at) {
        return Ok(Some(Server::Conflict));
    }

    let seq = at.seq.checked_add(1).ok_or_else(invalid)?;
    let tag = seen.head.and_then(|head| head.tag);

    match store(shared, scope, header, (seq, at.base), tag, wire, wanted).await? {
        Stored::Done => {
            trim_after_checkpoint(shared, scope, header, at.base, seq).await;

            Ok(Some(Server::Ack {
                doc: header.doc,
                seq,
            }))
        }
        Stored::Lost => Ok(None),
        Stored::Full => Ok(Some(Server::Full)),
    }
}

fn head_record(header: &Header, seq: i64, base: i64, tag: Option<Vec<u8>>) -> Record {
    let base = match header.kind {
        Kind::Checkpoint => seq,
        _ => base,
    };

    let mut record = Record::new(names::head(header.doc), HEAD)
        .with(SEQ, Value::Int(seq))
        .with(BASE, Value::Int(base))
        .with(SNAPSHOT, text_of(header.snapshot));

    record.tag = tag;

    record
}

async fn update_record(
    shared: &Shared<impl CloudDb>,
    header: &Header,
    seq: i64,
    wire: &[u8],
    wanted: [u8; 32],
) -> Result<(Record, Option<Outgoing>), Error> {
    let record = Record::new(names::update(header.doc, seq), UPDATE)
        .with(AUTHOR, text_of(header.device))
        .with(COUNT, Value::Int(header.counter as i64))
        .with(DIGEST, Value::Bytes(wanted.to_vec()));

    if wire.len() <= INLINE_LIMIT {
        return Ok((record.with(ENVELOPE, Value::Bytes(wire.to_vec())), None));
    }

    let file = outgoing(&shared.folder, wire).await?;

    Ok((
        record.with(ENVELOPE_FILE, Value::Asset(file.path())),
        Some(file),
    ))
}

fn counter_record(header: &Header, seq: i64, wanted: [u8; 32]) -> Record {
    Record::new(
        names::counter(header.doc, header.device, header.counter),
        COUNTER,
    )
    .with(SEQ, Value::Int(seq))
    .with(DIGEST, Value::Bytes(wanted.to_vec()))
}

async fn store<D: CloudDb>(
    shared: &Shared<D>,
    scope: &Scope,
    header: &Header,
    (seq, base): (i64, i64),
    tag: Option<Vec<u8>>,
    wire: &[u8],
    wanted: [u8; 32],
) -> Result<Stored, Error> {
    let (update, _file) = update_record(shared, header, seq, wire, wanted).await?;
    let modify = Modify {
        zone: scope.zone(),
        save: vec![
            head_record(header, seq, base, tag),
            update,
            counter_record(header, seq, wanted),
        ],
        atomic: true,
        ..Modify::default()
    };

    match shared.modify(modify).await {
        Ok(()) => Ok(Stored::Done),
        Err(failure) => stored_after(shared, failure),
    }
}

fn stored_after<D: CloudDb>(shared: &Shared<D>, failure: Failure) -> Result<Stored, Error> {
    let full = failure.of_single() == Some(&Failure::Full)
        || matches!(&failure, Failure::Partial(all) if all.values().any(|f| *f == Failure::Full));

    if full {
        return Ok(Stored::Full);
    }

    if failure.only_lost_races() {
        return Ok(Stored::Lost);
    }

    Err(shared.lost(failure))
}

pub async fn update_names<D: CloudDb>(
    shared: &Shared<D>,
    zone: &str,
    doc: Uuid,
    seqs: std::ops::Range<i64>,
) -> Result<Vec<String>, Error> {
    if seqs.end.saturating_sub(seqs.start) > MAX_SPAN {
        return Err(invalid());
    }

    let mut doomed = Vec::new();
    let mut start = seqs.start;

    while start < seqs.end {
        let end = seqs.end.min(start.saturating_add(NAME_WINDOW));

        doomed.extend(window_names(shared, zone, doc, start..end).await?);
        start = end;
    }

    Ok(doomed)
}

async fn window_names<D: CloudDb>(
    shared: &Shared<D>,
    zone: &str,
    doc: Uuid,
    seqs: std::ops::Range<i64>,
) -> Result<Vec<String>, Error> {
    let updates: Vec<String> = seqs.map(|seq| names::update(doc, seq)).collect();
    let found = shared.fetch(zone, &updates, Some(&[AUTHOR, COUNT])).await?;
    let mut doomed = Vec::with_capacity(updates.len() * 2);

    for (name, record) in updates.into_iter().zip(found) {
        let Some(record) = record else {
            continue;
        };

        let author = names::uuid(&record, AUTHOR)?;
        let count = u64::try_from(int(&record, COUNT)?).map_err(|_| invalid())?;

        doomed.push(name);
        doomed.push(names::counter(doc, author, count));
    }

    Ok(doomed)
}

async fn trim_after_checkpoint<D: CloudDb>(
    shared: &Shared<D>,
    scope: &Scope,
    header: &Header,
    old_base: i64,
    seq: i64,
) {
    if header.kind != Kind::Checkpoint {
        return;
    }

    let zone = scope.zone();
    let first = old_base.max(1);

    if let Ok(doomed) = update_names(shared, &zone, header.doc, first..seq).await {
        let _ = delete_quietly(shared, &zone, doomed).await;
    }
}
