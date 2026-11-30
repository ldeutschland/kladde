#![no_main]
use http::Uri;
use kladde_clip::{public_address, source_address};
use libfuzzer_sys::fuzz_target;
use std::net::{Ipv4Addr, Ipv6Addr};
use url::{Host, Url};

const MAX_ADDRESS: usize = 2048;
const BLOCKED_SUFFIXES: [&str; 4] = [".localhost", ".local", ".internal", ".home.arpa"];
const LOCAL_V4: [([u8; 4], u32); 14] = [
    ([0, 0, 0, 0], 8),
    ([10, 0, 0, 0], 8),
    ([100, 64, 0, 0], 10),
    ([127, 0, 0, 0], 8),
    ([169, 254, 0, 0], 16),
    ([172, 16, 0, 0], 12),
    ([192, 0, 0, 0], 24),
    ([192, 0, 2, 0], 24),
    ([192, 168, 0, 0], 16),
    ([198, 18, 0, 0], 15),
    ([198, 51, 100, 0], 24),
    ([203, 0, 113, 0], 24),
    ([224, 0, 0, 0], 4),
    ([240, 0, 0, 0], 4),
];
const GLOBAL_V6: ([u16; 8], u32) = ([0x2000, 0, 0, 0, 0, 0, 0, 0], 3);
const LOCAL_V6: [([u16; 8], u32); 3] = [
    ([0x2001, 0, 0, 0, 0, 0, 0, 0], 23),
    ([0x2001, 0x0db8, 0, 0, 0, 0, 0, 0], 32),
    ([0x3fff, 0, 0, 0, 0, 0, 0, 0], 20),
];
const MAPPED: ([u16; 8], u32) = ([0, 0, 0, 0, 0, 0xffff, 0, 0], 96);
const COMPATIBLE: ([u16; 8], u32) = ([0; 8], 96);
const NAT64: ([u16; 8], u32) = ([0x64, 0xff9b, 0, 0, 0, 0, 0, 0], 96);
const SIX_TO_FOUR: ([u16; 8], u32) = ([0x2002, 0, 0, 0, 0, 0, 0, 0], 16);
const SIX_TO_FOUR_SHIFT: u32 = 80;

fn within_v4(ip: Ipv4Addr, (base, prefix): ([u8; 4], u32)) -> bool {
    let mask = u32::MAX.checked_shl(32 - prefix).unwrap_or(0);

    u32::from(ip) & mask == u32::from(Ipv4Addr::from(base)) & mask
}

fn within_v6(ip: Ipv6Addr, (base, prefix): ([u16; 8], u32)) -> bool {
    let mask = u128::MAX.checked_shl(128 - prefix).unwrap_or(0);

    u128::from(ip) & mask == u128::from(Ipv6Addr::from(base)) & mask
}

fn reachable_v4(ip: Ipv4Addr) -> bool {
    !LOCAL_V4.iter().any(|&block| within_v4(ip, block))
}

fn embedded_v4(ip: Ipv6Addr) -> Option<Ipv4Addr> {
    let bits = u128::from(ip);
    let tail = Ipv4Addr::from(bits as u32);
    let special = ip.is_loopback() || ip.is_unspecified();

    if within_v6(ip, MAPPED) || within_v6(ip, NAT64) || (within_v6(ip, COMPATIBLE) && !special) {
        return Some(tail);
    }

    within_v6(ip, SIX_TO_FOUR).then(|| Ipv4Addr::from((bits >> SIX_TO_FOUR_SHIFT) as u32))
}

fn reachable_v6(ip: Ipv6Addr) -> bool {
    if let Some(v4) = embedded_v4(ip) {
        return reachable_v4(v4);
    }

    within_v6(ip, GLOBAL_V6) && !LOCAL_V6.iter().any(|&block| within_v6(ip, block))
}

fn numeric(label: &str) -> bool {
    let decimal = !label.is_empty() && label.bytes().all(|b| b.is_ascii_digit());
    let hexadecimal = label
        .strip_prefix("0x")
        .is_some_and(|digits| digits.bytes().all(|b| b.is_ascii_hexdigit()));

    decimal || hexadecimal
}

fn reachable_name(domain: &str) -> bool {
    let name = domain.trim_end_matches('.');
    let labels: Vec<&str> = name.split('.').collect();

    labels.len() > 1
        && name != "localhost"
        && !labels.iter().any(|label| label.is_empty())
        && !labels.last().copied().is_some_and(numeric)
        && !BLOCKED_SUFFIXES.iter().any(|suffix| name.ends_with(suffix))
}

fn reachable(url: &Url) -> bool {
    match url.host() {
        Some(Host::Domain(domain)) => reachable_name(domain),
        Some(Host::Ipv4(ip)) => reachable_v4(ip),
        Some(Host::Ipv6(ip)) => reachable_v6(ip),
        None => false,
    }
}

fn connected_host(address: &str) -> Option<String> {
    let uri: Uri = address.parse().ok()?;

    assert_eq!(uri.scheme_str(), Some("https"));
    assert_eq!(uri.port_u16(), None);
    let host = uri.host().expect("a request target must name a host");

    Some(
        host.trim_start_matches('[')
            .trim_end_matches(']')
            .to_owned(),
    )
}

fn check_connection(address: &str, url: &Url) {
    let Some(host) = connected_host(address) else {
        return;
    };

    assert_eq!(
        Some(host.as_str()),
        url.host_str()
            .map(|h| h.trim_start_matches('[').trim_end_matches(']'))
    );

    if let Ok(ip) = host.parse::<Ipv4Addr>() {
        assert!(reachable_v4(ip), "{address}");
    }

    if let Ok(ip) = host.parse::<Ipv6Addr>() {
        assert!(reachable_v6(ip), "{address}");
    }
}

fn check_public(input: &str) {
    let Ok(address) = public_address(input) else {
        return;
    };

    let url = Url::parse(&address).expect("an accepted address must parse again");
    let plain = url.username().is_empty() && url.password().is_none() && url.port().is_none();

    assert!(url.scheme() == "https" && plain, "{address}");
    assert!(address.len() <= MAX_ADDRESS);
    assert!(reachable(&url), "{address}");
    assert_eq!(public_address(&address).ok().as_ref(), Some(&address));
    assert_eq!(source_address(&address).ok().as_ref(), Some(&address));
    check_connection(&address, &url);
}

fn check_source(input: &str) {
    let Ok(address) = source_address(input) else {
        return;
    };

    let url = Url::parse(&address).expect("an accepted source must parse again");
    let web = matches!(url.scheme(), "https" | "http");

    assert!(web && url.username().is_empty() && url.password().is_none());
    assert!(url.host().is_some() && address.len() <= MAX_ADDRESS);
    assert_eq!(source_address(&address).ok().as_ref(), Some(&address));
}

fuzz_target!(|data: &[u8]| {
    let Ok(input) = std::str::from_utf8(data) else {
        return;
    };

    check_public(input);
    check_source(input);
});
