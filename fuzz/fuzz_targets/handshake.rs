#![no_main]
use kladde_protocol::compat::{
    Feature, Hello, PROTOCOL, Peer, RELAY_REQUIRES, Range, Side, features_value, negotiate,
    parse_features, parse_format,
};

use libfuzzer_sys::fuzz_target;

const MAX_HEADER: usize = 512;
const PARTS: usize = 5;

fn check_range(text: &str) -> Option<Range> {
    let range = Range::parse(text).ok()?;

    assert!(range.min >= 1 && range.min <= range.max);
    assert_eq!(Range::parse(&range.value()).ok(), Some(range));

    Some(range)
}

fn check_format(text: &str) {
    if let Ok(format) = parse_format(text) {
        assert!(format >= 1);
        assert_eq!(parse_format(&format.to_string()).ok(), Some(format));
    }
}

fn check_features(text: &str) {
    let Ok(features) = parse_features(text) else {
        return;
    };

    let listed: Vec<Feature> = features.iter().copied().collect();

    assert!(text.len() <= MAX_HEADER);
    assert_eq!(
        parse_features(&features_value(&listed)).ok(),
        Some(features)
    );
}

fn check_negotiation(app: Range, relay: Range) {
    match negotiate(app, relay) {
        Ok(version) => {
            assert!((app.min..=app.max).contains(&version));
            assert!((relay.min..=relay.max).contains(&version));
        }
        Err(Side::App) => assert!(app.max < relay.min),
        Err(Side::Server) => assert!(relay.max < app.min),
    }
}

fn check_peer(protocol: Option<&str>, features: Option<&str>, format: Option<&str>) {
    let Ok(peer) = Peer::admit(protocol, features, format) else {
        return;
    };

    assert!(RELAY_REQUIRES.iter().all(|feature| peer.has(*feature)));
    assert!(peer.format >= 1);
}

fn check_hello(json: &str) {
    let Ok(hello) = serde_json::from_str::<Hello>(json) else {
        return;
    };

    hello.behind();

    if let Ok(offered) = hello.offered() {
        assert!(
            offered
                .iter()
                .all(|feature| hello.features.iter().any(|name| name == feature.name()))
        );
        assert!(hello.protocol.min >= 1 && hello.protocol.min <= hello.protocol.max);
    }
}

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };

    let parts: Vec<&str> = text.splitn(PARTS, '\n').collect();
    let part = |index: usize| parts.get(index).copied();
    let ranges: Vec<Range> = [part(0), part(3)]
        .into_iter()
        .flatten()
        .filter_map(check_range)
        .collect();

    part(2).into_iter().for_each(check_format);
    part(1).into_iter().for_each(check_features);
    check_peer(part(0), part(1), part(2));
    part(4).into_iter().for_each(check_hello);

    for app in &ranges {
        check_negotiation(*app, PROTOCOL);
        ranges
            .iter()
            .for_each(|relay| check_negotiation(*app, *relay));
    }
});
