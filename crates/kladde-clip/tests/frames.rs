use kladde_clip::read_frame;
use std::io::{Cursor, ErrorKind};

const LIMIT: usize = 64;
const PREFIX_BYTES: u64 = 4;

fn prefix(size: u32) -> Vec<u8> {
    size.to_ne_bytes().to_vec()
}

fn framed(body: &[u8]) -> Vec<u8> {
    let mut bytes = prefix(u32::try_from(body.len()).unwrap());

    bytes.extend_from_slice(body);

    bytes
}

#[test]
fn frames_are_read_one_after_another_until_the_stream_ends() {
    let mut stream = framed(br#"{"version":1}"#);

    stream.extend(framed(b"[]"));
    let mut input = Cursor::new(stream);

    assert_eq!(
        read_frame(&mut input, LIMIT).unwrap(),
        Some(br#"{"version":1}"#.to_vec())
    );
    assert_eq!(read_frame(&mut input, LIMIT).unwrap(), Some(b"[]".to_vec()));
    assert_eq!(read_frame(&mut input, LIMIT).unwrap(), None);
}

#[test]
fn an_empty_stream_ends_cleanly() {
    assert_eq!(
        read_frame(&mut Cursor::new(Vec::new()), LIMIT).unwrap(),
        None
    );
}

#[test]
fn a_frame_exactly_at_the_limit_is_read() {
    let body = vec![b'x'; LIMIT];

    assert_eq!(
        read_frame(&mut Cursor::new(framed(&body)), LIMIT).unwrap(),
        Some(body)
    );
}

#[test]
fn a_body_cut_short_is_an_error() {
    let mut stream = prefix(10);

    stream.extend_from_slice(b"abc");
    let error = read_frame(&mut Cursor::new(stream), LIMIT).unwrap_err();

    assert_eq!(error.kind(), ErrorKind::UnexpectedEof);
}

#[test]
fn empty_and_oversized_frames_are_refused_before_their_body_is_read() {
    let oversized = u32::try_from(LIMIT + 1).unwrap();

    for size in [0, oversized, u32::MAX] {
        let mut stream = prefix(size);

        stream.extend(vec![b'x'; LIMIT + 1]);
        let mut input = Cursor::new(stream);
        let error = read_frame(&mut input, LIMIT).unwrap_err();

        assert_eq!(error.kind(), ErrorKind::InvalidData, "{size}");
        assert_eq!(input.position(), PREFIX_BYTES, "{size}");
    }
}

#[test]
fn a_length_prefix_cut_short_is_an_error_not_a_clean_end() {
    for cut in 1..PREFIX_BYTES {
        let stream = prefix(8)[..usize::try_from(cut).unwrap()].to_vec();
        let error = read_frame(&mut Cursor::new(stream), LIMIT).unwrap_err();

        assert_eq!(error.kind(), ErrorKind::UnexpectedEof, "{cut}");
    }
}
