use crate::{
    Error, Note, Store, history,
    notes::{MAX_LINKS, check_note},
    roots::is_root,
};

use uuid::Uuid;
use yrs::{Any, Doc, Map, MapRef, Out, ReadTxn, StateVector, Transact, Update, types::ToJson};

const LINK_PREFIX: &str = "kladde:";
const UUID_TEXT: usize = 36;

pub struct Incoming {
    doc: Doc,
    merged: Vec<u8>,
    stored: Option<(Uuid, String)>,
    latest: Option<Note>,
}

impl Default for Incoming {
    fn default() -> Self {
        Self {
            doc: Doc::new(),
            merged: Vec::new(),
            stored: None,
            latest: None,
        }
    }
}

impl Incoming {
    fn continuing(stored: &Note) -> Result<Self, Error> {
        let doc = Doc::new();

        apply(&doc, &stored.data)?;

        Ok(Self {
            doc,
            merged: stored.data.clone(),
            stored: Some((stored.space, stored.kind.clone())),
            latest: None,
        })
    }

    pub fn is_empty(&self) -> bool {
        self.latest.is_none()
    }

    pub fn add(&mut self, mut note: Note) -> Result<(), Error> {
        check_note(&note)?;

        if self.foreign(&note) {
            return Err(Error::Invalid);
        }

        let data = std::mem::take(&mut note.data);

        match apply(&self.doc, &data).and_then(|()| self.storable(&note)) {
            Ok(merged) => {
                self.merged = merged;
                self.latest = Some(note);

                Ok(())
            }
            Err(error) => {
                self.doc = restored(&self.merged)?;

                Err(error)
            }
        }
    }

    fn foreign(&self, note: &Note) -> bool {
        let stored_elsewhere = self
            .stored
            .as_ref()
            .is_some_and(|(space, kind)| *space != note.space || *kind != note.kind);

        stored_elsewhere
            || self
                .latest
                .as_ref()
                .is_some_and(|known| !same_document(known, note))
    }

    fn storable(&self, note: &Note) -> Result<Vec<u8>, Error> {
        let mut merged = note.clone();
        let meta = self.doc.get_or_insert_map("meta");
        let properties = self.doc.get_or_insert_map("properties");

        derive(&self.doc, &meta, &properties, &mut merged);
        merged.data = full_state(&self.doc);
        check_note(&merged)?;

        Ok(merged.data)
    }

    pub fn root(&self) -> Option<(String, String)> {
        let latest = self.latest.as_ref().filter(|note| is_root(&note.kind))?;
        let meta = self.doc.get_or_insert_map("meta");
        let merged = text_entry(&meta, &self.doc.transact(), "title");

        Some((
            latest.kind.clone(),
            merged.unwrap_or_else(|| latest.title.clone()),
        ))
    }
}

pub fn wire_form(mut note: Note) -> Note {
    note.props = "{}".into();
    note.links.clear();

    if text_of(&note.data).is_some_and(|text| text == note.body) {
        note.body.clear();
    }

    note
}

impl Store {
    pub fn incoming(&self, id: Uuid) -> Result<Incoming, Error> {
        match self.get(id)? {
            Some(stored) => Incoming::continuing(&stored),
            None => Ok(Incoming::default()),
        }
    }

    pub fn merge_all(
        &mut self,
        incoming: Incoming,
        checkpoint: &str,
        state: &[u8],
    ) -> Result<bool, Error> {
        let note = incoming.latest.ok_or(Error::Invalid)?;
        let old = self.get(note.id)?;

        if old
            .as_ref()
            .is_some_and(|known| !same_document(known, &note))
        {
            return Err(Error::Invalid);
        }

        let doc = Doc::new();

        if let Some(known) = &old {
            apply(&doc, &known.data)?;
        }

        let before = doc.transact().snapshot();

        apply(&doc, &incoming.merged)?;
        let grew = doc.transact().snapshot() != before;
        let note = self.shaped(&doc, note, old.as_ref().map_or(0, |known| known.rev))?;

        if let Some(known) = old.as_ref().filter(|_| grew)
            && self.is_restored(known.id)?
        {
            return self.reassert(&doc, note, known, (checkpoint, state));
        }

        if !grew && old.as_ref().is_some_and(|known| same_listing(known, &note)) {
            self.set_state(checkpoint, state)?;

            return Ok(false);
        }

        self.save_with(&[note], true, Some((checkpoint, state)))?;

        Ok(true)
    }

    fn shaped(&self, doc: &Doc, mut note: Note, rev: i64) -> Result<Note, Error> {
        let meta = doc.get_or_insert_map("meta");
        let properties = doc.get_or_insert_map("properties");

        derive(doc, &meta, &properties, &mut note);

        if let Some((parent, archived)) = self.placed(&note)? {
            note.parent = parent;
            note.archived = archived;
        }

        note.rev = rev;
        note.data = full_state(doc);

        Ok(note)
    }

    fn reassert(
        &mut self,
        doc: &Doc,
        merged: Note,
        known: &Note,
        checkpoint: (&str, &[u8]),
    ) -> Result<bool, Error> {
        if !self.undo_restored(doc, known.id)? {
            self.save_with(&[merged], true, Some(checkpoint))?;

            return Ok(true);
        }

        let reverted = self.shaped(doc, merged.clone(), merged.rev + 1)?;

        self.0.execute_batch("SAVEPOINT reassert")?;
        let result = self.keep_reverted(merged, reverted, checkpoint);

        if result.is_err() {
            self.0.execute_batch("ROLLBACK TO reassert")?;
        }

        self.0.execute_batch("RELEASE reassert")?;

        result.map(|()| true)
    }

    fn undo_restored(&self, doc: &Doc, id: Uuid) -> Result<bool, Error> {
        let Some(undo) = self.restored_undo(id)? else {
            return Ok(false);
        };

        let before = doc.transact().snapshot();

        apply(doc, &undo)?;

        Ok(doc.transact().snapshot() != before)
    }

    fn keep_reverted(
        &mut self,
        mut merged: Note,
        reverted: Note,
        checkpoint: (&str, &[u8]),
    ) -> Result<(), Error> {
        self.save_with(std::slice::from_ref(&merged), true, Some(checkpoint))?;
        self.save_with(&[reverted], false, None)?;
        merged.rev += 1;

        history::keep_before_restore(&self.0, &merged)
    }
}

fn same_document(stored: &Note, incoming: &Note) -> bool {
    stored.id == incoming.id && stored.space == incoming.space && stored.kind == incoming.kind
}

fn same_listing(stored: &Note, incoming: &Note) -> bool {
    stored.title == incoming.title
        && stored.body == incoming.body
        && stored.parent == incoming.parent
        && stored.archived == incoming.archived
}

fn apply(doc: &Doc, data: &[u8]) -> Result<(), Error> {
    let update = Update::decode_complete_v1(data).map_err(|_| Error::Invalid)?;

    doc.transact_mut()
        .apply_update(update)
        .map_err(|_| Error::Invalid)
}

pub(crate) fn restored(state: &[u8]) -> Result<Doc, Error> {
    let doc = Doc::new();

    if !state.is_empty() {
        apply(&doc, state)?;
    }

    Ok(doc)
}

pub(crate) fn full_state(doc: &Doc) -> Vec<u8> {
    doc.transact()
        .encode_state_as_update_v1(&StateVector::default())
}

fn text_entry(meta: &MapRef, txn: &impl ReadTxn, key: &str) -> Option<String> {
    match meta.get(txn, key) {
        Some(Out::Any(Any::String(text))) => Some(text.to_string()),
        _ => None,
    }
}

fn text_of(data: &[u8]) -> Option<String> {
    let doc = Doc::new();
    let meta = doc.get_or_insert_map("meta");

    apply(&doc, data).ok()?;

    text_entry(&meta, &doc.transact(), "text")
}

fn derive(doc: &Doc, meta: &MapRef, properties: &MapRef, note: &mut Note) {
    let txn = doc.transact();

    if let Some(title) = text_entry(meta, &txn, "title") {
        note.title = title;
    }

    if let Some(body) = text_entry(meta, &txn, "text") {
        note.body = body;
    }

    note.props.clear();
    properties.to_json(&txn).to_json(&mut note.props);
    note.links = links_in(&note.body);
}

fn links_in(body: &str) -> Vec<Uuid> {
    let mut links: Vec<Uuid> = body
        .match_indices(LINK_PREFIX)
        .filter_map(|(index, _)| {
            let start = index + LINK_PREFIX.len();

            body.get(start..start + UUID_TEXT)?.parse::<Uuid>().ok()
        })
        .filter(|id| id.get_version_num() == 4)
        .collect();
    links.sort_unstable();
    links.dedup();
    links.truncate(MAX_LINKS);

    links
}
