#![no_main]
use http::{HeaderMap, HeaderName, HeaderValue, StatusCode};
use kladde_protocol::{
    MAX_ENCODED_ATTACHMENT,
    account::PROOF_HEADER,
    compat::{
        FEATURES_HEADER, FORMAT_HEADER, Feature, PROTOCOL, PROTOCOL_HEADER, Peer, RELAY_REQUIRES,
        Refusal, features_value,
    },
};

use kladde_server::fuzzing as relay;
use libfuzzer_sys::fuzz_target;
use std::ops::RangeInclusive;

const AUTHORIZATION: &str = "authorization";
const CONTENT_LENGTH: &str = "content-length";
const FORWARDED_FOR: &str = "x-forwarded-for";
const PEER_HEADERS: [&str; 3] = [PROTOCOL_HEADER, FEATURES_HEADER, FORMAT_HEADER];
const MAX_HEADER_LINES: usize = 100;
const BEARER: &str = "Bearer ";
const TOKEN_DIGITS: usize = 64;
const PROOF_BYTES: usize = 64;
const NETWORK_SUFFIX: &str = "/64";
const MAX_CLIENT: usize = "ffff:ffff:ffff:ffff::/64".len();
const USERNAME_BYTES: RangeInclusive<usize> = 3..=64;
const USERNAME_SYMBOLS: &[u8] = b"._-";
const SIZE_REFUSALS: [StatusCode; 3] = [
    StatusCode::LENGTH_REQUIRED,
    StatusCode::PAYLOAD_TOO_LARGE,
    StatusCode::BAD_REQUEST,
];

fn accepted<T>(result: Result<T, StatusCode>, refusals: &[StatusCode]) -> Option<T> {
    match result {
        Ok(value) => Some(value),
        Err(status) => {
            assert!(refusals.contains(&status), "{status}");

            None
        }
    }
}

fn header_line(line: &str) -> Option<(HeaderName, HeaderValue)> {
    let (name, value) = line.split_once(':')?;
    let value = value.strip_prefix(' ').unwrap_or(value);

    Some((
        HeaderName::from_bytes(name.as_bytes()).ok()?,
        HeaderValue::from_str(value).ok()?,
    ))
}

fn value(text: &str) -> HeaderValue {
    HeaderValue::from_str(text).expect("a re-serialized value must be a valid header")
}

fn single(name: &'static str, text: &str) -> HeaderMap {
    [(HeaderName::from_static(name), value(text))]
        .into_iter()
        .collect()
}

fn combined(headers: &HeaderMap, name: &'static str) -> HeaderMap {
    let lines: Vec<&[u8]> = headers
        .get_all(name)
        .iter()
        .map(HeaderValue::as_bytes)
        .collect();
    let joined = HeaderValue::from_bytes(&lines.join(b", ".as_slice()))
        .expect("joined header lines must stay valid");

    [(HeaderName::from_static(name), joined)]
        .into_iter()
        .collect()
}

fn first_text<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers.get(name)?.to_str().ok()
}

fn lower_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn check_token(headers: &HeaderMap) {
    let Some(hash) = accepted(relay::token_hash(headers), &[StatusCode::UNAUTHORIZED]) else {
        return;
    };

    let bearer = first_text(headers, AUTHORIZATION)
        .and_then(|value| value.strip_prefix(BEARER))
        .expect("an accepted token must come from the first authorization header");

    assert_eq!(bearer.len(), TOKEN_DIGITS, "{bearer:?}");
    assert!(bearer.bytes().all(|b| b.is_ascii_hexdigit()), "{bearer:?}");
    assert_eq!(
        relay::token_hash(&single(AUTHORIZATION, &format!("{BEARER}{bearer}"))),
        Ok(hash)
    );
}

fn check_text(headers: &HeaderMap, name: &'static str) {
    let lines: Vec<&[u8]> = headers
        .get_all(name)
        .iter()
        .map(HeaderValue::as_bytes)
        .collect();
    let readable = headers
        .get_all(name)
        .iter()
        .all(|line| line.to_str().is_ok());

    match relay::text(headers, name) {
        Ok(None) => assert!(lines.is_empty()),
        Ok(Some(found)) => assert_eq!(lines, [found.as_bytes()]),
        Err(refusal) => {
            assert_eq!(refusal, Refusal::Invalid);
            assert!(lines.len() > 1 || !readable, "{lines:?}");
        }
    }
}

fn peer_headers(peer: &Peer) -> HeaderMap {
    let features: Vec<Feature> = peer.features.iter().copied().collect();

    [
        (PROTOCOL_HEADER, PROTOCOL.value()),
        (FEATURES_HEADER, features_value(&features)),
        (FORMAT_HEADER, peer.format.to_string()),
    ]
    .into_iter()
    .map(|(name, text)| (HeaderName::from_static(name), value(&text)))
    .collect()
}

fn check_peer(headers: &HeaderMap) {
    let repeated = PEER_HEADERS
        .iter()
        .any(|name| headers.get_all(*name).iter().count() > 1);

    for name in PEER_HEADERS {
        check_text(headers, name);
    }

    match relay::peer_of(headers) {
        Ok(peer) => {
            assert!(!repeated && peer.format >= 1, "{peer:?}");
            assert!(RELAY_REQUIRES.iter().all(|f| peer.has(*f)), "{peer:?}");
            assert_eq!(relay::peer_of(&peer_headers(&peer)), Ok(peer));
        }
        Err(refusal) => assert!(!repeated || refusal == Refusal::Invalid, "{refusal:?}"),
    }
}

fn check_client(headers: &HeaderMap) {
    let Some(client) = relay::forwarded_client(headers) else {
        return;
    };

    let address = client.strip_suffix(NETWORK_SUFFIX).unwrap_or(&client);
    let joined = relay::forwarded_client(&combined(headers, FORWARDED_FOR));

    assert!(client.len() <= MAX_CLIENT, "{client}");
    assert_eq!(
        relay::forwarded_client(&single(FORWARDED_FOR, address)).as_ref(),
        Some(&client)
    );
    assert!(
        joined.as_ref().is_none_or(|joined| *joined == client),
        "the lines name {client} but their combination names {joined:?}"
    );
}

fn check_size(headers: &HeaderMap) {
    let Some(size) = accepted(relay::declared_size(headers), &SIZE_REFUSALS) else {
        return;
    };

    assert!((1..=MAX_ENCODED_ATTACHMENT).contains(&size), "{size}");
    assert_eq!(
        relay::declared_size(&single(CONTENT_LENGTH, &size.to_string())),
        Ok(size)
    );
}

fn check_proof(headers: &HeaderMap) {
    let Some(proof) = accepted(relay::proof_of(headers), &[StatusCode::UNAUTHORIZED]) else {
        return;
    };

    let encoded = lower_hex(&proof);

    assert_eq!(proof.len(), PROOF_BYTES);
    assert_eq!(
        first_text(headers, PROOF_HEADER).map(str::to_ascii_lowercase),
        Some(encoded.clone())
    );
    assert_eq!(relay::proof_of(&single(PROOF_HEADER, &encoded)), Ok(proof));
}

fn check_username(name: &str) {
    if accepted(relay::check_username(name), &[StatusCode::BAD_REQUEST]).is_none() {
        return;
    }

    assert!(USERNAME_BYTES.contains(&name.len()), "{name:?}");
    assert!(
        name.bytes()
            .all(|b| b.is_ascii_alphanumeric() || USERNAME_SYMBOLS.contains(&b)),
        "{name:?}"
    );
}

fn check_ticket(ticket: &str) {
    let Some((id, key)) = accepted(relay::ticket_parts(ticket), &[StatusCode::UNAUTHORIZED]) else {
        return;
    };

    let reserialized = format!("{id}:{key}");

    assert!(
        ticket.ends_with(key) && key.len() < ticket.len(),
        "{ticket:?}"
    );
    assert_eq!(relay::ticket_parts(&reserialized), Ok((id, key)));
}

fuzz_target!(|data: &[u8]| {
    let text = String::from_utf8_lossy(data);
    let headers: HeaderMap = text
        .lines()
        .filter_map(header_line)
        .take(MAX_HEADER_LINES)
        .collect();

    for line in text.lines() {
        check_username(line);
        check_ticket(line);
    }

    check_token(&headers);
    check_peer(&headers);
    check_client(&headers);
    check_size(&headers);
    check_proof(&headers);
});
