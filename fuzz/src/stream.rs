use arbitrary::Arbitrary;

const MAX_EDITS: usize = 8;

#[derive(Arbitrary, Debug)]
pub enum Edit {
    Drop(usize),
    Swap(usize, usize),
    Repeat(usize),
    Truncate(usize, u16),
    Flip(usize, usize, u8),
    Push(Vec<u8>),
}

impl Edit {
    pub fn apply_all(edits: &[Edit], chunks: &mut Vec<Vec<u8>>) {
        for edit in edits.iter().take(MAX_EDITS) {
            edit.apply(chunks);
        }
    }

    fn apply(&self, chunks: &mut Vec<Vec<u8>>) {
        if let Edit::Push(bytes) = self {
            return chunks.push(bytes.clone());
        }

        let count = chunks.len();

        if count == 0 {
            return;
        }

        match *self {
            Edit::Drop(index) => drop(chunks.remove(index % count)),
            Edit::Swap(first, second) => chunks.swap(first % count, second % count),
            Edit::Repeat(index) => chunks.insert(index % count, chunks[index % count].clone()),
            Edit::Truncate(index, by) => shorten(&mut chunks[index % count], by),
            Edit::Flip(index, at, mask) => flip(&mut chunks[index % count], at, mask),
            Edit::Push(_) => {}
        }
    }
}

fn shorten(chunk: &mut Vec<u8>, by: u16) {
    chunk.truncate(chunk.len().saturating_sub(usize::from(by)));
}

fn flip(chunk: &mut [u8], at: usize, mask: u8) {
    if chunk.is_empty() {
        return;
    }

    let position = at % chunk.len();

    chunk[position] ^= mask.max(1);
}
