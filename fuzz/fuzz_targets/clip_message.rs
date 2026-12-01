#![no_main]
use arbitrary::Arbitrary;
use kladde_clip::{Kind, MAX_MESSAGE, Message, public_address, read_frame, source_address};
use libfuzzer_sys::fuzz_target;
use std::{
    alloc::{GlobalAlloc, Layout, System},
    io::{self, Cursor, Read},
    slice,
    sync::atomic::{AtomicUsize, Ordering},
};

const HEADER: usize = 4;
const DEFAULT_FIELDS: &str = r#","title":"","note":"","html":"","target":"","images":[]"#;

static LARGEST: AtomicUsize = AtomicUsize::new(0);

struct Tracking;

#[global_allocator]
static ALLOCATOR: Tracking = Tracking;

fn note(size: usize) {
    LARGEST.fetch_max(size, Ordering::Relaxed);
}

unsafe impl GlobalAlloc for Tracking {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        note(layout.size());

        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        note(layout.size());

        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        note(size);

        unsafe { System.realloc(ptr, layout, size) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[derive(Arbitrary, Debug)]
struct Input<'a> {
    limit: u16,
    chunks: Vec<u8>,
    stream: &'a [u8],
}

struct Chunked<'a> {
    rest: &'a [u8],
    chunks: slice::Iter<'a, u8>,
}

impl Read for Chunked<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self.chunks.next() {
            Some(0) => Err(io::ErrorKind::Interrupted.into()),
            Some(&size) => (&mut self.rest).take(u64::from(size)).read(buf),
            None => self.rest.read(buf),
        }
    }
}

#[derive(Debug, PartialEq)]
struct Frames {
    frames: Vec<Vec<u8>>,
    end: Option<io::ErrorKind>,
}

fn tracked_read(input: &mut impl Read, limit: usize) -> io::Result<Option<Vec<u8>>> {
    LARGEST.store(0, Ordering::Relaxed);
    let read = read_frame(input, limit);
    let largest = LARGEST.load(Ordering::Relaxed);

    assert!(
        largest <= limit,
        "allocated {largest} bytes for a limit of {limit}"
    );

    read
}

fn read_all(input: &mut impl Read, limit: usize) -> Frames {
    let mut frames = Vec::new();

    loop {
        match tracked_read(input, limit) {
            Ok(Some(frame)) => frames.push(frame),
            Ok(None) => return Frames { frames, end: None },
            Err(error) => {
                return Frames {
                    frames,
                    end: Some(error.kind()),
                };
            }
        }
    }
}

fn after_frames<'a>(stream: &'a [u8], frames: &[Vec<u8>]) -> &'a [u8] {
    frames.iter().fold(stream, |rest, frame| {
        let header = u32::try_from(frame.len())
            .expect("a frame length fits its header")
            .to_ne_bytes();
        let body = rest
            .strip_prefix(header.as_slice())
            .expect("a frame starts with its length");

        body.strip_prefix(frame.as_slice())
            .expect("a frame holds the bytes after its length")
    })
}

fn expected_end(rest: &[u8], limit: usize) -> Option<io::ErrorKind> {
    if rest.is_empty() {
        return None;
    }

    let Some((header, body)) = rest.split_first_chunk::<HEADER>() else {
        return Some(io::ErrorKind::UnexpectedEof);
    };

    let size = u32::from_ne_bytes(*header) as usize;

    if size == 0 || size > limit {
        return Some(io::ErrorKind::InvalidData);
    }

    assert!(body.len() < size, "a complete frame was left unread");

    Some(io::ErrorKind::UnexpectedEof)
}

fn check_stream(stream: &[u8], chunks: &[u8], limit: usize) -> Vec<Vec<u8>> {
    let whole = read_all(&mut Cursor::new(stream), limit);
    let mut chunked = Chunked {
        rest: stream,
        chunks: chunks.iter(),
    };

    assert_eq!(read_all(&mut chunked, limit), whole);
    assert_eq!(
        whole.end,
        expected_end(after_frames(stream, &whole.frames), limit)
    );

    whole.frames
}

fn fetches_target(message: &Message) -> bool {
    match message.kind {
        Kind::Link => true,
        Kind::Image => message.images.is_empty(),
        _ => false,
    }
}

fn check_message(bytes: &[u8]) {
    let Ok(message) = Message::parse(bytes) else {
        return;
    };

    assert!(source_address(&message.url).is_ok(), "{:?}", message.url);

    if fetches_target(&message) {
        assert!(
            public_address(&message.target).is_ok(),
            "{:?}",
            message.target
        );
    }

    let json = serde_json::to_vec(&message).expect("an accepted message must serialize");

    assert!(
        json.len() <= bytes.len() + DEFAULT_FIELDS.len(),
        "storing a message may only add the fields its sender left out"
    );
    assert_eq!(Message::parse(&json), Ok(message));
}

fuzz_target!(|input: Input| {
    check_message(input.stream);
    check_stream(input.stream, &input.chunks, usize::from(input.limit));

    for frame in check_stream(input.stream, &input.chunks, MAX_MESSAGE) {
        check_message(&frame);
    }
});
