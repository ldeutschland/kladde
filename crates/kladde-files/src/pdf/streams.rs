use super::{
    Unreadable,
    object::{Dict, Object},
};

use std::io::Read;

const MAX_DECODED: usize = 64 * 1024 * 1024;
pub const DECODE_BUDGET: usize = 128 * 1024 * 1024;
const MAX_COLORS: i64 = 4;
const PNG_PREDICTORS: i64 = 10;

fn flated(dict: &Dict) -> Result<bool, Unreadable> {
    match dict.get(b"Filter") {
        None => Ok(false),
        Some(filter) if filter.is_name(b"FlateDecode") => Ok(true),
        Some(Object::Array(filters)) => match filters.as_slice() {
            [] => Ok(false),
            [only] if only.is_name(b"FlateDecode") => Ok(true),
            _ => Err(Unreadable),
        },
        Some(_) => Err(Unreadable),
    }
}

fn inflated(data: &[u8], allowed: usize) -> Result<Vec<u8>, Unreadable> {
    let mut out = Vec::new();
    let limit = u64::try_from(allowed + 1).map_err(|_| Unreadable)?;

    flate2::read::ZlibDecoder::new(data)
        .take(limit)
        .read_to_end(&mut out)
        .map_err(|_| Unreadable)?;

    if out.len() > allowed {
        return Err(Unreadable);
    }

    Ok(out)
}

fn parms(dict: &Dict) -> Option<&Dict> {
    match dict.get(b"DecodeParms")? {
        Object::Array(items) => items.first()?.dict(),
        other => other.dict(),
    }
}

pub fn decoded(dict: &Dict, data: &[u8], budget: &mut usize) -> Result<Vec<u8>, Unreadable> {
    let allowed = MAX_DECODED.min(*budget);
    let plain = if flated(dict)? {
        inflated(data, allowed)?
    } else {
        data.to_vec()
    };

    *budget = budget.checked_sub(plain.len()).ok_or(Unreadable)?;

    let Some(parms) = parms(dict) else {
        return Ok(plain);
    };

    predicted(parms, plain)
}

fn predicted(parms: &Dict, data: Vec<u8>) -> Result<Vec<u8>, Unreadable> {
    let predictor = parms.integer(b"Predictor").unwrap_or(1);

    if predictor == 1 {
        return Ok(data);
    }

    let colors = parms.integer(b"Colors").unwrap_or(1);
    let bits = parms.integer(b"BitsPerComponent").unwrap_or(8);
    let columns = parms.integer(b"Columns").unwrap_or(1);

    if predictor < PNG_PREDICTORS || bits != 8 || !(1..=MAX_COLORS).contains(&colors) {
        return Err(Unreadable);
    }

    let pixel = usize::try_from(colors).map_err(|_| Unreadable)?;
    let width = usize::try_from(columns)
        .ok()
        .and_then(|columns| columns.checked_mul(pixel))
        .filter(|width| (1..=MAX_DECODED).contains(width))
        .ok_or(Unreadable)?;

    unpredicted(&data, width, pixel)
}

fn unpredicted(data: &[u8], width: usize, pixel: usize) -> Result<Vec<u8>, Unreadable> {
    let mut out = Vec::with_capacity(data.len());
    let mut above = vec![0_u8; width];

    for row in data.chunks(width + 1) {
        let (&kind, line) = row.split_first().ok_or(Unreadable)?;

        if line.len() != width {
            return Err(Unreadable);
        }

        let current = filtered_row(kind, line, &above, pixel)?;

        out.extend_from_slice(&current);
        above = current;
    }

    Ok(out)
}

fn filtered_row(kind: u8, line: &[u8], above: &[u8], pixel: usize) -> Result<Vec<u8>, Unreadable> {
    let mut row = line.to_vec();

    for at in 0..row.len() {
        let left = at.checked_sub(pixel).map_or(0, |back| row[back]);
        let corner = at.checked_sub(pixel).map_or(0, |back| above[back]);
        let guess = match kind {
            0 => 0,
            1 => left,
            2 => above[at],
            3 => ((u16::from(left) + u16::from(above[at])) / 2).to_le_bytes()[0],
            4 => paeth(left, above[at], corner),
            _ => return Err(Unreadable),
        };

        row[at] = row[at].wrapping_add(guess);
    }

    Ok(row)
}

fn paeth(left: u8, up: u8, corner: u8) -> u8 {
    let base = i16::from(left) + i16::from(up) - i16::from(corner);
    let to_left = (base - i16::from(left)).abs();
    let to_up = (base - i16::from(up)).abs();
    let to_corner = (base - i16::from(corner)).abs();

    if to_left <= to_up && to_left <= to_corner {
        left
    } else if to_up <= to_corner {
        up
    } else {
        corner
    }
}
