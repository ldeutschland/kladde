use super::{
    Unreadable,
    object::{Dict, Object},
    streams::decoded,
    syntax::{Cursor, indirect},
};

use std::collections::BTreeMap;

pub const MAX_OBJECTS: u32 = 8_000_000;
const MAX_SECTIONS: usize = 64;
const TAIL_SEARCH: usize = 4096;
const MAX_FIELD_BYTES: usize = 8;
const ENTRY_COST: usize = 64;
const START_KEYWORD: &[u8] = b"startxref";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    At(usize, u16),
    Packed(u32, usize),
    Free,
}

pub struct Xref {
    pub slots: BTreeMap<u32, Slot>,
    pub trailer: Dict,
    pub start: usize,
    pub streamed: bool,
}

fn last_position(bytes: &[u8], word: &[u8]) -> Option<usize> {
    bytes.windows(word.len()).rposition(|window| window == word)
}

fn start_offset(bytes: &[u8]) -> Result<usize, Unreadable> {
    let from = bytes.len().saturating_sub(TAIL_SEARCH);
    let found = last_position(&bytes[from..], START_KEYWORD).ok_or(Unreadable)?;
    let offset = Cursor::at(bytes, from + found + START_KEYWORD.len()).number::<usize>()?;

    (offset < bytes.len()).then_some(offset).ok_or(Unreadable)
}

fn offset_in(dict: &Dict, key: &[u8], length: usize) -> Result<Option<usize>, Unreadable> {
    let Some(value) = dict.get(key) else {
        return Ok(None);
    };

    let offset = value
        .integer()
        .and_then(|offset| usize::try_from(offset).ok())
        .filter(|offset| *offset < length)
        .ok_or(Unreadable)?;

    Ok(Some(offset))
}

pub fn read(bytes: &[u8], budget: &mut usize) -> Result<Xref, Unreadable> {
    let start = start_offset(bytes)?;
    let mut slots = BTreeMap::new();
    let mut seen = Vec::new();
    let mut trailer = None;
    let mut next = Some(start);

    while let Some(at) = next {
        if seen.contains(&at) || seen.len() >= MAX_SECTIONS {
            return Err(Unreadable);
        }

        seen.push(at);
        let dict = section(bytes, at, &mut slots, budget)?;

        next = offset_in(&dict, b"Prev", bytes.len())?;
        trailer.get_or_insert(dict);
    }

    Ok(Xref {
        slots,
        trailer: trailer.ok_or(Unreadable)?,
        start,
        streamed: !Cursor::at(bytes, start).keyword(b"xref"),
    })
}

fn keep(slots: &mut BTreeMap<u32, Slot>, entries: Vec<(u32, Slot)>) {
    for (num, slot) in entries {
        slots.entry(num).or_insert(slot);
    }
}

fn section(
    bytes: &[u8],
    at: usize,
    slots: &mut BTreeMap<u32, Slot>,
    budget: &mut usize,
) -> Result<Dict, Unreadable> {
    let mut cursor = Cursor::at(bytes, at);

    if !cursor.keyword(b"xref") {
        let (entries, dict) = stream_section(bytes, at, budget)?;

        keep(slots, entries);

        return Ok(dict);
    }

    let (entries, dict) = table(&mut cursor, budget)?;

    if let Some(hybrid) = offset_in(&dict, b"XRefStm", bytes.len())? {
        keep(slots, stream_section(bytes, hybrid, budget)?.0);
    }

    keep(slots, entries);

    Ok(dict)
}

fn charge(budget: &mut usize, entries: u32) -> Result<(), Unreadable> {
    let cost = usize::try_from(entries)
        .ok()
        .and_then(|entries| entries.checked_mul(ENTRY_COST))
        .ok_or(Unreadable)?;

    *budget = budget.checked_sub(cost).ok_or(Unreadable)?;

    Ok(())
}

fn table(cursor: &mut Cursor, budget: &mut usize) -> Result<(Vec<(u32, Slot)>, Dict), Unreadable> {
    let mut entries = Vec::new();

    loop {
        if cursor.keyword(b"trailer") {
            let dict = cursor.object(0)?.dict().cloned().ok_or(Unreadable)?;

            return Ok((entries, dict));
        }

        let first: u32 = cursor.number()?;
        let count: u32 = cursor.number()?;

        if first.checked_add(count).is_none_or(|end| end > MAX_OBJECTS) {
            return Err(Unreadable);
        }

        charge(budget, count)?;

        for num in first..first + count {
            entries.push((num, table_entry(cursor)?));
        }
    }
}

fn table_entry(cursor: &mut Cursor) -> Result<Slot, Unreadable> {
    let offset: usize = cursor.number()?;
    let generation: u16 = cursor.number()?;

    cursor.skip_space();

    match cursor.token() {
        b"n" => Ok(Slot::At(offset, generation)),
        b"f" => Ok(Slot::Free),
        _ => Err(Unreadable),
    }
}

fn direct_length(dict: &Dict) -> Option<usize> {
    usize::try_from(dict.get(b"Length")?.integer()?).ok()
}

fn stream_section(
    bytes: &[u8],
    at: usize,
    budget: &mut usize,
) -> Result<(Vec<(u32, Slot)>, Dict), Unreadable> {
    let (_, object) = indirect(bytes, at, &mut direct_length)?;
    let Object::Stream(dict, data) = object else {
        return Err(Unreadable);
    };

    if !dict.is_type(b"XRef") {
        return Err(Unreadable);
    }

    let plain = decoded(&dict, &data, budget)?;
    let entries = stream_entries(&dict, &plain, budget)?;

    Ok((entries, dict))
}

fn widths(dict: &Dict) -> Result<[usize; 3], Unreadable> {
    let items = dict.get(b"W").and_then(Object::items).ok_or(Unreadable)?;
    let mut found = [0_usize; 3];

    if items.len() != 3 {
        return Err(Unreadable);
    }

    for (slot, item) in found.iter_mut().zip(items) {
        *slot = item
            .integer()
            .and_then(|width| usize::try_from(width).ok())
            .filter(|width| *width <= MAX_FIELD_BYTES)
            .ok_or(Unreadable)?;
    }

    Ok(found)
}

fn ranges(dict: &Dict) -> Result<Vec<(u32, u32)>, Unreadable> {
    let Some(index) = dict.get(b"Index") else {
        let size = dict.integer(b"Size").ok_or(Unreadable)?;

        return Ok(vec![(0, u32::try_from(size).map_err(|_| Unreadable)?)]);
    };

    let numbers = index.items().ok_or(Unreadable)?;

    numbers
        .chunks(2)
        .map(|pair| match pair {
            [first, count] => Ok((counted(first)?, counted(count)?)),
            _ => Err(Unreadable),
        })
        .collect()
}

fn counted(value: &Object) -> Result<u32, Unreadable> {
    value
        .integer()
        .and_then(|value| u32::try_from(value).ok())
        .filter(|value| *value <= MAX_OBJECTS)
        .ok_or(Unreadable)
}

fn field(row: &[u8], start: usize, width: usize) -> u64 {
    row[start..start + width]
        .iter()
        .fold(0, |value, byte| value << 8 | u64::from(*byte))
}

fn stream_entries(
    dict: &Dict,
    plain: &[u8],
    budget: &mut usize,
) -> Result<Vec<(u32, Slot)>, Unreadable> {
    let [kind, second, third] = widths(dict)?;
    let row = kind + second + third;

    if second == 0 {
        return Err(Unreadable);
    }

    let mut rows = plain.chunks_exact(row);
    let mut entries = Vec::new();

    for (first, count) in ranges(dict)? {
        if first.checked_add(count).is_none_or(|end| end > MAX_OBJECTS) {
            return Err(Unreadable);
        }

        charge(budget, count)?;

        for num in first..first + count {
            let line = rows.next().ok_or(Unreadable)?;
            let fields = (
                field(line, 0, kind),
                field(line, kind, second),
                field(line, kind + second, third),
            );

            entries.push((num, stream_slot(kind == 0, fields)?));
        }
    }

    Ok(entries)
}

fn stream_slot(implied: bool, (kind, second, third): (u64, u64, u64)) -> Result<Slot, Unreadable> {
    let kind = if implied { 1 } else { kind };

    match kind {
        0 => Ok(Slot::Free),
        1 => Ok(Slot::At(
            usize::try_from(second).map_err(|_| Unreadable)?,
            u16::try_from(third).map_err(|_| Unreadable)?,
        )),
        2 => Ok(Slot::Packed(
            u32::try_from(second).map_err(|_| Unreadable)?,
            usize::try_from(third).map_err(|_| Unreadable)?,
        )),
        _ => Ok(Slot::Free),
    }
}
