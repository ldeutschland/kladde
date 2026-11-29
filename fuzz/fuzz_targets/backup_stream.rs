#![no_main]
use arbitrary::Arbitrary;
use kladde_crypto::backup::{NONCE, Opener, Sealer};
use kladde_fuzz::{fixture::KEYS, stream::Edit};
use libfuzzer_sys::fuzz_target;
use uuid::Uuid;

const MAX_CHUNKS: usize = 8;

#[derive(Arbitrary, Debug)]
struct Input {
    space: [u8; 16],
    nonce: [u8; NONCE],
    context: Vec<u8>,
    chunks: Vec<Vec<u8>>,
    edits: Vec<Edit>,
    other_space: [u8; 16],
    other_context: Vec<u8>,
}

struct Stream<'a> {
    space: Uuid,
    nonce: &'a [u8; NONCE],
    context: &'a [u8],
}

impl Stream<'_> {
    fn seal(&self, chunks: &[Vec<u8>]) -> Vec<Vec<u8>> {
        let (last, rest) = chunks.split_last().expect("a stream has a last chunk");
        let mut sealer = Sealer::new(
            &KEYS.workspace,
            self.space,
            self.nonce,
            self.context.to_vec(),
        )
        .expect("the sealer must start");
        let mut sealed: Vec<Vec<u8>> = rest
            .iter()
            .map(|chunk| sealer.next(chunk).expect("a chunk must seal"))
            .collect();

        sealed.push(sealer.last(last).expect("the last chunk must seal"));

        sealed
    }

    fn open(&self, sealed: &[Vec<u8>]) -> Option<Vec<Vec<u8>>> {
        let (last, rest) = sealed.split_last()?;
        let opener = Opener::new(
            &KEYS.workspace,
            self.space,
            self.nonce,
            self.context.to_vec(),
        );
        let mut opener = opener.ok()?;
        let mut plain = Vec::with_capacity(sealed.len());

        for chunk in rest {
            plain.push(opener.next(chunk).ok()?.to_vec());
        }

        plain.push(opener.last(last).ok()?.to_vec());

        Some(plain)
    }
}

fuzz_target!(|input: Input| {
    if input.chunks.is_empty() || input.chunks.len() > MAX_CHUNKS {
        return;
    }

    let stream = Stream {
        space: Uuid::from_bytes(input.space),
        nonce: &input.nonce,
        context: &input.context,
    };

    let sealed = stream.seal(&input.chunks);

    assert_eq!(stream.open(&sealed).as_ref(), Some(&input.chunks));
    let mut edited = sealed.clone();

    Edit::apply_all(&input.edits, &mut edited);

    if edited != sealed {
        assert_eq!(stream.open(&edited), None);
    }

    if input.other_space != input.space {
        let moved = Stream {
            space: Uuid::from_bytes(input.other_space),
            ..stream
        };

        assert_eq!(moved.open(&sealed), None);
    }

    if input.other_context != input.context {
        let relabelled = Stream {
            context: &input.other_context,
            ..stream
        };

        assert_eq!(relabelled.open(&sealed), None);
    }
});
