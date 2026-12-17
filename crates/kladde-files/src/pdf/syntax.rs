use super::{
    Unreadable,
    object::{Dict, Object, Ref},
};

use std::collections::HashMap;

const MAX_DEPTH: usize = 32;
const MAX_ITEMS: usize = 1 << 20;
const MAX_ENTRIES: usize = 4096;
const MAX_TEXT: usize = 1 << 20;

pub struct Cursor<'a> {
    bytes: &'a [u8],
    pub pos: usize,
}

pub fn is_white(byte: u8) -> bool {
    matches!(byte, 0 | b'\t' | b'\n' | 0x0c | b'\r' | b' ')
}

pub fn is_delimiter(byte: u8) -> bool {
    matches!(
        byte,
        b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'{' | b'}' | b'/' | b'%'
    )
}

fn is_regular(byte: u8) -> bool {
    !is_white(byte) && !is_delimiter(byte)
}

pub fn unsigned<T: std::str::FromStr>(token: &[u8]) -> Option<T> {
    if token.is_empty() || !token.iter().all(u8::is_ascii_digit) {
        return None;
    }

    std::str::from_utf8(token).ok()?.parse().ok()
}

fn is_number(token: &[u8]) -> bool {
    let digits = token
        .strip_prefix(b"+")
        .or_else(|| token.strip_prefix(b"-"))
        .unwrap_or(token);
    let dots = digits.iter().filter(|byte| **byte == b'.').count();

    dots <= 1
        && digits.iter().any(u8::is_ascii_digit)
        && digits
            .iter()
            .all(|byte| byte.is_ascii_digit() || *byte == b'.')
}

fn hex_value(byte: u8) -> Option<u8> {
    char::from(byte)
        .to_digit(16)
        .and_then(|value| u8::try_from(value).ok())
}

impl<'a> Cursor<'a> {
    pub fn at(bytes: &'a [u8], pos: usize) -> Self {
        Self {
            bytes,
            pos: pos.min(bytes.len()),
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn next(&mut self) -> Option<u8> {
        let byte = self.peek()?;

        self.pos += 1;

        Some(byte)
    }

    pub fn skip_space(&mut self) {
        while let Some(byte) = self.peek() {
            if byte == b'%' {
                self.skip_comment();
            } else if is_white(byte) {
                self.pos += 1;
            } else {
                return;
            }
        }
    }

    fn skip_comment(&mut self) {
        while self
            .peek()
            .is_some_and(|byte| byte != b'\n' && byte != b'\r')
        {
            self.pos += 1;
        }
    }

    pub fn token(&mut self) -> &'a [u8] {
        let start = self.pos;

        while self.peek().is_some_and(is_regular) {
            self.pos += 1;
        }

        self.bytes.get(start..self.pos).unwrap_or_default()
    }

    pub fn keyword(&mut self, word: &[u8]) -> bool {
        self.skip_space();
        let end = self.pos + word.len();
        let fits = self.bytes.get(self.pos..end) == Some(word)
            && self.bytes.get(end).is_none_or(|byte| !is_regular(*byte));

        if fits {
            self.pos = end;
        }

        fits
    }

    pub fn number<T: std::str::FromStr>(&mut self) -> Result<T, Unreadable> {
        self.skip_space();

        unsigned(self.token()).ok_or(Unreadable)
    }

    pub fn header(&mut self) -> Option<Ref> {
        let num = self.number().ok()?;
        let generation = self.number().ok()?;

        self.keyword(b"obj").then_some(Ref { num, generation })
    }

    pub fn object(&mut self, depth: usize) -> Result<Object, Unreadable> {
        if depth > MAX_DEPTH {
            return Err(Unreadable);
        }

        self.skip_space();

        match self.peek().ok_or(Unreadable)? {
            b'/' => {
                self.pos += 1;

                Ok(Object::Name(self.name()?))
            }
            b'(' => {
                self.pos += 1;

                Ok(Object::Text(self.literal()?))
            }
            b'<' if self.bytes.get(self.pos + 1) == Some(&b'<') => {
                self.pos += 2;

                Ok(Object::Dict(self.dict(depth)?))
            }
            b'<' => {
                self.pos += 1;

                Ok(Object::Text(self.hex()?))
            }
            b'[' => {
                self.pos += 1;

                self.array(depth)
            }
            _ => self.word(),
        }
    }

    fn word(&mut self) -> Result<Object, Unreadable> {
        let token = self.token();

        match token {
            b"true" => Ok(Object::Bool(true)),
            b"false" => Ok(Object::Bool(false)),
            b"null" => Ok(Object::Null),
            _ if is_number(token) => Ok(self.number_or_ref(token)),
            _ => Err(Unreadable),
        }
    }

    fn number_or_ref(&mut self, first: &[u8]) -> Object {
        let back = self.pos;

        if let Some(found) = self.reference_after(first) {
            return Object::Ref(found);
        }

        self.pos = back;

        Object::Number(first.to_vec())
    }

    fn reference_after(&mut self, first: &[u8]) -> Option<Ref> {
        let num = unsigned(first)?;

        self.skip_space();
        let generation = unsigned(self.token())?;

        self.keyword(b"R").then_some(Ref { num, generation })
    }

    fn name(&mut self) -> Result<Vec<u8>, Unreadable> {
        let raw = self.token();
        let mut name = Vec::with_capacity(raw.len());
        let mut at = 0;

        while let Some(&byte) = raw.get(at) {
            if byte != b'#' {
                name.push(byte);
                at += 1;
                continue;
            }

            let high = raw.get(at + 1).copied().and_then(hex_value);
            let low = raw.get(at + 2).copied().and_then(hex_value);

            name.push(high.zip(low).map(|(h, l)| h << 4 | l).ok_or(Unreadable)?);
            at += 3;
        }

        Ok(name)
    }

    fn literal(&mut self) -> Result<Vec<u8>, Unreadable> {
        let mut text = Vec::new();
        let mut open = 1_usize;

        while text.len() <= MAX_TEXT {
            match self.next().ok_or(Unreadable)? {
                b'\\' => self.escape(&mut text)?,
                b'(' => {
                    open += 1;
                    text.push(b'(');
                }
                b')' if open == 1 => return Ok(text),
                b')' => {
                    open -= 1;
                    text.push(b')');
                }
                b'\r' => {
                    self.skip_line_feed();
                    text.push(b'\n');
                }
                byte => text.push(byte),
            }
        }

        Err(Unreadable)
    }

    fn skip_line_feed(&mut self) {
        if self.peek() == Some(b'\n') {
            self.pos += 1;
        }
    }

    fn escape(&mut self, text: &mut Vec<u8>) -> Result<(), Unreadable> {
        match self.next().ok_or(Unreadable)? {
            b'n' => text.push(b'\n'),
            b'r' => text.push(b'\r'),
            b't' => text.push(b'\t'),
            b'b' => text.push(8),
            b'f' => text.push(12),
            digit @ b'0'..=b'7' => text.push(self.octal(digit)),
            b'\r' => self.skip_line_feed(),
            b'\n' => {}
            other => text.push(other),
        }

        Ok(())
    }

    fn octal(&mut self, first: u8) -> u8 {
        let mut value = u32::from(first - b'0');

        for _ in 0..2 {
            let Some(digit @ b'0'..=b'7') = self.peek() else {
                break;
            };

            value = value * 8 + u32::from(digit - b'0');
            self.pos += 1;
        }

        value.to_le_bytes()[0]
    }

    fn hex(&mut self) -> Result<Vec<u8>, Unreadable> {
        let mut digits = Vec::new();

        loop {
            match self.next().ok_or(Unreadable)? {
                b'>' => break,
                byte if is_white(byte) => {}
                byte => digits.push(hex_value(byte).ok_or(Unreadable)?),
            }

            if digits.len() > MAX_TEXT * 2 {
                return Err(Unreadable);
            }
        }

        Ok(digits
            .chunks(2)
            .map(|pair| pair[0] << 4 | pair.get(1).copied().unwrap_or(0))
            .collect())
    }

    fn array(&mut self, depth: usize) -> Result<Object, Unreadable> {
        let mut items = Vec::new();

        loop {
            self.skip_space();

            if self.peek() == Some(b']') {
                self.pos += 1;

                return Ok(Object::Array(items));
            }

            if items.len() >= MAX_ITEMS {
                return Err(Unreadable);
            }

            items.push(self.object(depth + 1)?);
        }
    }

    fn dict(&mut self, depth: usize) -> Result<Dict, Unreadable> {
        let mut dict = Dict::default();
        let mut positions = HashMap::new();

        loop {
            self.skip_space();

            if self.bytes.get(self.pos..self.pos + 2) == Some(b">>") {
                self.pos += 2;

                return Ok(dict);
            }

            if self.next() != Some(b'/') || dict.0.len() >= MAX_ENTRIES {
                return Err(Unreadable);
            }

            let key = self.name()?;
            let value = self.object(depth + 1)?;

            put_entry(&mut dict, &mut positions, key, value);
        }
    }

    pub fn stream_start(&mut self) -> Option<usize> {
        match self.next()? {
            b'\n' => Some(self.pos),
            b'\r' => {
                self.skip_line_feed();

                Some(self.pos)
            }
            _ => None,
        }
    }
}

fn put_entry(
    dict: &mut Dict,
    positions: &mut HashMap<Vec<u8>, usize>,
    key: Vec<u8>,
    value: Object,
) {
    if let Some(&at) = positions.get(&key) {
        dict.0[at].1 = value;

        return;
    }

    positions.insert(key.clone(), dict.0.len());
    dict.0.push((key, value));
}

pub fn indirect(
    bytes: &[u8],
    at: usize,
    length_of: &mut dyn FnMut(&Dict) -> Option<usize>,
) -> Result<(Ref, Object), Unreadable> {
    let mut cursor = Cursor::at(bytes, at);
    let found = cursor.header().ok_or(Unreadable)?;
    let object = cursor.object(0)?;
    let Object::Dict(dict) = object else {
        return Ok((found, object));
    };

    if !cursor.keyword(b"stream") {
        return Ok((found, Object::Dict(dict)));
    }

    let start = cursor.stream_start().ok_or(Unreadable)?;
    let length = length_of(&dict).ok_or(Unreadable)?;
    let end = start
        .checked_add(length)
        .filter(|end| *end <= bytes.len())
        .ok_or(Unreadable)?;

    if !Cursor::at(bytes, end).keyword(b"endstream") {
        return Err(Unreadable);
    }

    Ok((found, Object::Stream(dict, bytes[start..end].to_vec())))
}
