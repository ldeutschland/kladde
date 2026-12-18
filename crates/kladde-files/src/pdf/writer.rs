use super::{
    Unreadable,
    object::{Dict, Object, Ref},
    syntax::{is_delimiter, is_white},
    xref::MAX_OBJECTS,
};

const TRAILER_KEYS: [&[u8]; 3] = [b"Root", b"Info", b"ID"];
const HEX: &[u8; 16] = b"0123456789ABCDEF";
const ROW_BYTES: usize = 7;

fn hex_byte(out: &mut Vec<u8>, byte: u8) {
    out.push(HEX[usize::from(byte >> 4)]);
    out.push(HEX[usize::from(byte & 0x0f)]);
}

fn plain_in_name(byte: u8) -> bool {
    (0x21..=0x7e).contains(&byte) && byte != b'#' && !is_delimiter(byte) && !is_white(byte)
}

fn name(out: &mut Vec<u8>, name: &[u8]) {
    out.push(b'/');

    for &byte in name {
        if plain_in_name(byte) {
            out.push(byte);
        } else {
            out.push(b'#');
            hex_byte(out, byte);
        }
    }
}

fn text(out: &mut Vec<u8>, bytes: &[u8]) {
    out.push(b'<');

    for &byte in bytes {
        hex_byte(out, byte);
    }

    out.push(b'>');
}

fn dict(out: &mut Vec<u8>, dict: &Dict) {
    out.extend_from_slice(b"<<");

    for (key, value) in &dict.0 {
        name(out, key);
        out.push(b' ');
        object(out, value);
        out.push(b' ');
    }

    out.extend_from_slice(b">>");
}

fn array(out: &mut Vec<u8>, items: &[Object]) {
    out.push(b'[');

    for (at, item) in items.iter().enumerate() {
        if at > 0 {
            out.push(b' ');
        }

        object(out, item);
    }

    out.push(b']');
}

fn stream(out: &mut Vec<u8>, head: &Dict, data: &[u8]) {
    let mut head = head.clone();
    let length = i64::try_from(data.len()).unwrap_or(i64::MAX);

    head.set(b"Length", Object::number(length));
    dict(out, &head);
    out.extend_from_slice(b"\nstream\n");
    out.extend_from_slice(data);
    out.extend_from_slice(b"\nendstream");
}

pub fn object(out: &mut Vec<u8>, value: &Object) {
    match value {
        Object::Null => out.extend_from_slice(b"null"),
        Object::Bool(true) => out.extend_from_slice(b"true"),
        Object::Bool(false) => out.extend_from_slice(b"false"),
        Object::Number(raw) => out.extend_from_slice(raw),
        Object::Text(bytes) => text(out, bytes),
        Object::Name(found) => name(out, found),
        Object::Array(items) => array(out, items),
        Object::Dict(found) => dict(out, found),
        Object::Ref(found) => out.extend_from_slice(reference(*found).as_bytes()),
        Object::Stream(head, data) => stream(out, head, data),
    }
}

fn reference(found: Ref) -> String {
    format!("{} {} R", found.num, found.generation)
}

pub struct Update {
    written: Vec<(Ref, Vec<u8>)>,
    next: u32,
}

impl Update {
    pub fn new(next: u32) -> Self {
        Self {
            written: Vec::new(),
            next,
        }
    }

    pub fn allocate(&mut self) -> Result<Ref, Unreadable> {
        if self.next >= MAX_OBJECTS {
            return Err(Unreadable);
        }

        let found = Ref {
            num: self.next,
            generation: 0,
        };

        self.next += 1;

        Ok(found)
    }

    pub fn put(&mut self, at: Ref, value: &Object) {
        let mut body = Vec::new();

        object(&mut body, value);
        self.written.retain(|(written, _)| *written != at);
        self.written.push((at, body));
    }

    pub fn is_empty(&self) -> bool {
        self.written.is_empty()
    }

    pub fn finish(
        mut self,
        base: &[u8],
        previous: usize,
        trailer: &Dict,
        streamed: bool,
    ) -> Result<Vec<u8>, Unreadable> {
        let mut tail = Vec::new();

        if !base.ends_with(b"\n") && !base.ends_with(b"\r") {
            tail.push(b'\n');
        }

        let listing = if streamed {
            Some(self.allocate()?)
        } else {
            None
        };

        let mut offsets = self.bodies(base.len(), &mut tail);
        let table = base.len() + tail.len();
        let head = self.trailer(trailer, previous);

        match listing {
            Some(at) => {
                offsets.push((at, table));
                reference_stream(&mut tail, at, &offsets, head);
            }
            None => {
                cross_reference(&mut tail, &offsets);
                tail.extend_from_slice(b"trailer\n");
                dict(&mut tail, &head);
            }
        }

        tail.extend_from_slice(format!("\nstartxref\n{table}\n%%EOF\n").as_bytes());

        Ok(tail)
    }

    fn bodies(&mut self, start: usize, tail: &mut Vec<u8>) -> Vec<(Ref, usize)> {
        let mut offsets = Vec::new();

        self.written.sort_by_key(|(at, _)| at.num);

        for (at, body) in &self.written {
            offsets.push((*at, start + tail.len()));
            tail.extend_from_slice(format!("{} {} obj\n", at.num, at.generation).as_bytes());
            tail.extend_from_slice(body);
            tail.extend_from_slice(b"\nendobj\n");
        }

        offsets
    }

    fn trailer(&self, original: &Dict, previous: usize) -> Dict {
        let mut fresh = Dict::default();
        let declared = original.integer(b"Size").unwrap_or(0);

        fresh.set(b"Size", Object::number(declared.max(i64::from(self.next))));

        for key in TRAILER_KEYS {
            if let Some(value) = original.get(key) {
                fresh.set(key, value.clone());
            }
        }

        fresh.set(
            b"Prev",
            Object::number(i64::try_from(previous).unwrap_or(i64::MAX)),
        );

        fresh
    }
}

fn reference_stream(out: &mut Vec<u8>, at: Ref, offsets: &[(Ref, usize)], mut head: Dict) {
    let mut rows = Vec::with_capacity(offsets.len() * ROW_BYTES);
    let mut index = Vec::new();

    for run in offsets.chunk_by(|a, b| a.0.num + 1 == b.0.num) {
        index.push(Object::number(i64::from(run[0].0.num)));
        index.push(Object::number(i64::try_from(run.len()).unwrap_or(i64::MAX)));

        for (found, offset) in run {
            rows.push(1);
            rows.extend_from_slice(&u32::try_from(*offset).unwrap_or(u32::MAX).to_be_bytes());
            rows.extend_from_slice(&found.generation.to_be_bytes());
        }
    }

    head.set(b"Type", Object::Name(b"XRef".to_vec()));
    head.set(b"Index", Object::Array(index));
    head.set(
        b"W",
        Object::Array(vec![
            Object::number(1),
            Object::number(4),
            Object::number(2),
        ]),
    );
    out.extend_from_slice(format!("{} {} obj\n", at.num, at.generation).as_bytes());
    stream(out, &head, &rows);
    out.extend_from_slice(b"\nendobj");
}

fn cross_reference(out: &mut Vec<u8>, offsets: &[(Ref, usize)]) {
    out.extend_from_slice(b"xref\n");

    for run in offsets.chunk_by(|a, b| a.0.num + 1 == b.0.num) {
        out.extend_from_slice(format!("{} {}\n", run[0].0.num, run.len()).as_bytes());

        for (at, offset) in run {
            out.extend_from_slice(format!("{offset:010} {:05} n\r\n", at.generation).as_bytes());
        }
    }
}
