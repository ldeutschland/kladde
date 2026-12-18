use super::{
    Unreadable,
    object::{Dict, Object, Ref},
    reader::{Page, Reader},
    writer::Update,
};

use std::collections::{BTreeMap, BTreeSet};

const MAX_COPIED: usize = 20_000;
const MAX_COPY_DEPTH: usize = 32;
const TURN: i64 = 360;
const QUARTER: i64 = 90;
const REFUSED_TYPES: [&[u8]; 3] = [b"Pages", b"Page", b"Catalog"];
const INHERITED: [&[u8]; 4] = [b"Resources", b"MediaBox", b"CropBox", b"Rotate"];

pub struct PageChange<'a> {
    pub source: usize,
    pub turn: i64,
    pub marked: Option<&'a [u8]>,
}

pub fn appended(original: &[u8], changes: &[PageChange]) -> Result<Vec<u8>, Unreadable> {
    let mut reader = Reader::open(original)?;
    let (tree, pages) = reader.pages()?;

    check_changes(changes, pages.len())?;

    let reordered = changes
        .iter()
        .enumerate()
        .any(|(at, change)| change.source != at);
    let mut update = Update::new(reader.size());

    for change in changes {
        let page = &pages[change.source];
        let dict = changed_page(
            &mut reader,
            &mut update,
            page,
            change,
            reordered.then_some(tree),
        )?;

        if let Some(dict) = dict {
            update.put(page.reference, &Object::Dict(dict));
        }
    }

    if reordered {
        let kids = changes
            .iter()
            .map(|change| Object::Ref(pages[change.source].reference))
            .collect();

        update.put(tree, &Object::Dict(rebuilt_tree(&mut reader, tree, kids)?));
    }

    if update.is_empty() {
        return Ok(Vec::new());
    }

    update.finish(
        original,
        reader.xref.start,
        &reader.xref.trailer,
        reader.xref.streamed,
    )
}

fn check_changes(changes: &[PageChange], count: usize) -> Result<(), Unreadable> {
    let mut seen = BTreeSet::new();
    let valid = !changes.is_empty()
        && changes.len() == count
        && changes.iter().all(|change| {
            change.source < count && seen.insert(change.source) && change.turn % QUARTER == 0
        });

    valid.then_some(()).ok_or(Unreadable)
}

fn changed_page(
    reader: &mut Reader,
    update: &mut Update,
    page: &Page,
    change: &PageChange,
    parent: Option<Ref>,
) -> Result<Option<Dict>, Unreadable> {
    let mut dict = page.dict.clone();
    let mut changed = false;

    if change.turn.rem_euclid(TURN) != 0 {
        dict.set(
            b"Rotate",
            Object::number((page.rotate + change.turn.rem_euclid(TURN)).rem_euclid(TURN)),
        );
        changed = true;
    }

    if let Some(marked) = change.marked {
        let mut annotations = existing_annotations(reader, &page.dict)?;

        annotations.extend(transplanted(update, marked, page.reference)?);
        dict.set(b"Annots", Object::Array(annotations));
        changed = true;
    }

    if let Some(tree) = parent {
        reparent(&mut dict, &page.inherited, tree);
        changed = true;
    }

    Ok(changed.then_some(dict))
}

fn existing_annotations(reader: &mut Reader, page: &Dict) -> Result<Vec<Object>, Unreadable> {
    let Some(listed) = page.get(b"Annots") else {
        return Ok(Vec::new());
    };

    match reader.resolve(listed)? {
        Object::Array(items) => Ok(items),
        Object::Null => Ok(Vec::new()),
        _ => Err(Unreadable),
    }
}

fn reparent(dict: &mut Dict, inherited: &Dict, tree: Ref) {
    for key in INHERITED {
        if !dict.has(key)
            && let Some(value) = inherited.get(key)
        {
            dict.set(key, value.clone());
        }
    }

    dict.set(b"Parent", Object::Ref(tree));
}

fn rebuilt_tree(reader: &mut Reader, tree: Ref, kids: Vec<Object>) -> Result<Dict, Unreadable> {
    let mut dict = reader.get(tree)?.dict().cloned().ok_or(Unreadable)?;
    let count = i64::try_from(kids.len()).map_err(|_| Unreadable)?;

    dict.set(b"Kids", Object::Array(kids));
    dict.set(b"Count", Object::number(count));

    Ok(dict)
}

fn transplanted(
    update: &mut Update,
    marked: &[u8],
    target: Ref,
) -> Result<Vec<Object>, Unreadable> {
    let mut scratch = Reader::open(marked)?;
    let (_, pages) = scratch.pages()?;
    let [page] = pages.as_slice() else {
        return Err(Unreadable);
    };

    let annotations = existing_annotations(&mut scratch, &page.dict)?;
    let mut copier = Copier {
        scratch,
        mapped: BTreeMap::new(),
        page: page.reference,
        target,
    };

    annotations
        .iter()
        .map(|annotation| copier.copied(update, annotation, 0))
        .collect()
}

struct Copier<'a> {
    scratch: Reader<'a>,
    mapped: BTreeMap<Ref, Ref>,
    page: Ref,
    target: Ref,
}

impl Copier<'_> {
    fn copied(
        &mut self,
        update: &mut Update,
        value: &Object,
        depth: usize,
    ) -> Result<Object, Unreadable> {
        if depth > MAX_COPY_DEPTH {
            return Err(Unreadable);
        }

        match value {
            Object::Ref(found) if *found == self.page => Ok(Object::Ref(self.target)),
            Object::Ref(found) => self.copied_ref(update, *found, depth),
            Object::Array(items) => Ok(Object::Array(
                items
                    .iter()
                    .map(|item| self.copied(update, item, depth + 1))
                    .collect::<Result<_, _>>()?,
            )),
            Object::Dict(found) => Ok(Object::Dict(self.copied_dict(update, found, depth)?)),
            Object::Stream(found, data) => Ok(Object::Stream(
                self.copied_dict(update, found, depth)?,
                data.clone(),
            )),
            other => Ok(other.clone()),
        }
    }

    fn copied_dict(
        &mut self,
        update: &mut Update,
        dict: &Dict,
        depth: usize,
    ) -> Result<Dict, Unreadable> {
        if REFUSED_TYPES.iter().any(|kind| dict.is_type(kind)) {
            return Err(Unreadable);
        }

        let mut copied = Dict::default();

        for (key, value) in &dict.0 {
            copied.set(key, self.copied(update, value, depth + 1)?);
        }

        Ok(copied)
    }

    fn copied_ref(
        &mut self,
        update: &mut Update,
        found: Ref,
        depth: usize,
    ) -> Result<Object, Unreadable> {
        if let Some(known) = self.mapped.get(&found) {
            return Ok(Object::Ref(*known));
        }

        if self.mapped.len() >= MAX_COPIED {
            return Err(Unreadable);
        }

        let fresh = update.allocate()?;

        self.mapped.insert(found, fresh);
        let source = self.scratch.get(found)?;
        let copied = self.copied(update, &source, depth + 1)?;

        update.put(fresh, &copied);

        Ok(Object::Ref(fresh))
    }
}
