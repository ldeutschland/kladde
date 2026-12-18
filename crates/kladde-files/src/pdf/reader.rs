use super::{
    Unreadable,
    object::{Dict, Object, Ref},
    streams::{DECODE_BUDGET, decoded},
    syntax::{Cursor, indirect},
    xref::{self, Slot, Xref},
};

use std::collections::{BTreeMap, BTreeSet};

pub const MAX_PAGES: usize = 5000;
const MAX_TREE_DEPTH: usize = 64;
const MAX_NESTING: usize = 8;
const MAX_PACKED: usize = 1_000_000;
const INHERITED: [&[u8]; 4] = [b"Resources", b"MediaBox", b"CropBox", b"Rotate"];
const QUARTER: i64 = 90;
const TURN: i64 = 360;

struct Packed {
    data: Vec<u8>,
    offsets: Vec<(u32, usize)>,
    first_offsets: BTreeMap<u32, usize>,
}

impl Packed {
    fn new(data: Vec<u8>, offsets: Vec<(u32, usize)>) -> Self {
        let mut first_offsets = BTreeMap::new();

        for &(num, offset) in &offsets {
            first_offsets.entry(num).or_insert(offset);
        }

        Self {
            data,
            offsets,
            first_offsets,
        }
    }

    fn offset_of(&self, index: usize, num: u32) -> Option<usize> {
        match self.offsets.get(index) {
            Some(&(found, offset)) if found == num => Some(offset),
            _ => self.first_offsets.get(&num).copied(),
        }
    }
}

pub struct Page {
    pub reference: Ref,
    pub dict: Dict,
    pub inherited: Dict,
    pub rotate: i64,
}

pub struct Reader<'a> {
    bytes: &'a [u8],
    pub xref: Xref,
    packed: BTreeMap<u32, Packed>,
    nesting: usize,
    budget: usize,
}

impl<'a> Reader<'a> {
    pub fn open(bytes: &'a [u8]) -> Result<Self, Unreadable> {
        let mut budget = DECODE_BUDGET;
        let xref = xref::read(bytes, &mut budget)?;

        if xref.trailer.has(b"Encrypt") {
            return Err(Unreadable);
        }

        Ok(Self {
            bytes,
            xref,
            packed: BTreeMap::new(),
            nesting: 0,
            budget,
        })
    }

    pub fn size(&self) -> u32 {
        let listed = self.xref.slots.keys().next_back().map_or(0, |num| num + 1);
        let declared = self
            .xref
            .trailer
            .integer(b"Size")
            .and_then(|size| u32::try_from(size).ok())
            .unwrap_or(0);

        listed.max(declared)
    }

    pub fn get(&mut self, wanted: Ref) -> Result<Object, Unreadable> {
        if self.nesting >= MAX_NESTING {
            return Err(Unreadable);
        }

        self.nesting += 1;
        let found = self.lookup(wanted);

        self.nesting -= 1;

        found
    }

    fn lookup(&mut self, wanted: Ref) -> Result<Object, Unreadable> {
        match self.xref.slots.get(&wanted.num).copied() {
            Some(Slot::At(offset, generation)) if generation == wanted.generation => {
                self.at(offset, wanted)
            }
            Some(Slot::Packed(stream, index)) if wanted.generation == 0 => {
                self.unpacked(stream, index, wanted.num)
            }
            _ => Ok(Object::Null),
        }
    }

    pub fn resolve(&mut self, object: &Object) -> Result<Object, Unreadable> {
        match object {
            Object::Ref(found) => self.get(*found),
            other => Ok(other.clone()),
        }
    }

    fn at(&mut self, offset: usize, wanted: Ref) -> Result<Object, Unreadable> {
        let bytes = self.bytes;
        let (found, object) = indirect(bytes, offset, &mut |dict| self.length(dict))?;

        if found != wanted {
            return Err(Unreadable);
        }

        Ok(object)
    }

    fn length(&mut self, dict: &Dict) -> Option<usize> {
        let value = match dict.get(b"Length")? {
            Object::Ref(found) => self.get(*found).ok()?,
            other => other.clone(),
        };

        usize::try_from(value.integer()?).ok()
    }

    fn unpacked(&mut self, stream: u32, index: usize, num: u32) -> Result<Object, Unreadable> {
        if !self.packed.contains_key(&stream) {
            let loaded = self.load_packed(stream)?;

            self.packed.insert(stream, loaded);
        }

        let packed = self.packed.get(&stream).ok_or(Unreadable)?;
        let offset = packed.offset_of(index, num).ok_or(Unreadable)?;

        Cursor::at(&packed.data, offset).object(0)
    }

    fn load_packed(&mut self, stream: u32) -> Result<Packed, Unreadable> {
        let Some(Slot::At(offset, 0)) = self.xref.slots.get(&stream).copied() else {
            return Err(Unreadable);
        };

        let Object::Stream(dict, data) = self.at(
            offset,
            Ref {
                num: stream,
                generation: 0,
            },
        )?
        else {
            return Err(Unreadable);
        };

        if !dict.is_type(b"ObjStm") {
            return Err(Unreadable);
        }

        let data = decoded(&dict, &data, &mut self.budget)?;
        let offsets = packed_offsets(&dict, &data)?;

        Ok(Packed::new(data, offsets))
    }

    pub fn pages(&mut self) -> Result<(Ref, Vec<Page>), Unreadable> {
        let root = self.xref.trailer.reference(b"Root").ok_or(Unreadable)?;
        let catalog = self.get(root)?;
        let tree = catalog
            .dict()
            .and_then(|dict| dict.reference(b"Pages"))
            .ok_or(Unreadable)?;
        let mut walk = Walk::default();

        self.walk(tree, &Dict::default(), 0, &mut walk)?;

        Ok((tree, walk.pages))
    }

    fn walk(
        &mut self,
        node: Ref,
        above: &Dict,
        depth: usize,
        walk: &mut Walk,
    ) -> Result<(), Unreadable> {
        if depth > MAX_TREE_DEPTH || !walk.visited.insert(node) {
            return Err(Unreadable);
        }

        let dict = self.get(node)?.dict().cloned().ok_or(Unreadable)?;
        let Some(kids) = dict.get(b"Kids").cloned() else {
            return walk.leaf(node, dict, above.clone());
        };

        let inherited = inherit(above, &dict);

        for kid in self.resolve(&kids)?.items().ok_or(Unreadable)? {
            let found = kid.reference().ok_or(Unreadable)?;

            self.walk(found, &inherited, depth + 1, walk)?;
        }

        Ok(())
    }
}

#[derive(Default)]
struct Walk {
    pages: Vec<Page>,
    visited: BTreeSet<Ref>,
}

impl Walk {
    fn leaf(&mut self, reference: Ref, dict: Dict, inherited: Dict) -> Result<(), Unreadable> {
        if self.pages.len() >= MAX_PAGES || !dict.is_type(b"Page") {
            return Err(Unreadable);
        }

        let rotate = rotation_of(&dict, &inherited)?;

        self.pages.push(Page {
            reference,
            dict,
            inherited,
            rotate,
        });

        Ok(())
    }
}

fn inherit(above: &Dict, node: &Dict) -> Dict {
    let mut inherited = above.clone();

    for key in INHERITED {
        if let Some(value) = node.get(key) {
            inherited.set(key, value.clone());
        }
    }

    inherited
}

fn rotation_of(dict: &Dict, inherited: &Dict) -> Result<i64, Unreadable> {
    let raw = dict
        .get(b"Rotate")
        .or_else(|| inherited.get(b"Rotate"))
        .map_or(Some(0), Object::integer)
        .ok_or(Unreadable)?;

    if raw % QUARTER != 0 {
        return Err(Unreadable);
    }

    Ok(raw.rem_euclid(TURN))
}

fn packed_offsets(dict: &Dict, data: &[u8]) -> Result<Vec<(u32, usize)>, Unreadable> {
    let count = dict
        .integer(b"N")
        .and_then(|count| usize::try_from(count).ok())
        .filter(|count| *count <= MAX_PACKED)
        .ok_or(Unreadable)?;
    let first = dict
        .integer(b"First")
        .and_then(|first| usize::try_from(first).ok())
        .filter(|first| *first <= data.len())
        .ok_or(Unreadable)?;
    let mut cursor = Cursor::at(data, 0);
    let mut offsets = Vec::with_capacity(count.min(data.len()));
    let mut earliest_start = first;

    for _ in 0..count {
        let num: u32 = cursor.number()?;
        let offset: usize = cursor.number()?;
        let start = first
            .checked_add(offset)
            .filter(|start| *start >= earliest_start && *start < data.len())
            .ok_or(Unreadable)?;

        earliest_start = start + 1;
        offsets.push((num, start));
    }

    Ok(offsets)
}
