#![no_main]
use kladde_files::names::{clean_name, numbered};
use libfuzzer_sys::fuzz_target;
use std::{
    ops::RangeInclusive,
    path::{Component, Path},
};

const MAX_NAME_BYTES: usize = 190;
const MAX_NUMBER: u32 = 999;
const SEPARATORS: [char; 3] = ['/', '\\', ':'];
const INVISIBLE: [RangeInclusive<char>; 9] = [
    '\u{AD}'..='\u{AD}',
    '\u{61C}'..='\u{61C}',
    '\u{180E}'..='\u{180E}',
    '\u{200B}'..='\u{200F}',
    '\u{2028}'..='\u{202E}',
    '\u{2060}'..='\u{206F}',
    '\u{FEFF}'..='\u{FEFF}',
    '\u{FFF9}'..='\u{FFFB}',
    '\u{E0000}'..='\u{E007F}',
];
const LAUNCHABLE: [&str; 16] = [
    "applescript",
    "bash",
    "command",
    "csh",
    "fileloc",
    "inetloc",
    "jar",
    "ksh",
    "pkg",
    "py",
    "scpt",
    "sh",
    "terminal",
    "tool",
    "webloc",
    "zsh",
];

fn unsafe_char(c: char) -> bool {
    c.is_control() || SEPARATORS.contains(&c) || INVISIBLE.iter().any(|range| range.contains(&c))
}

fn launchable(name: &str) -> bool {
    let shown = name.trim_end_matches(|c: char| c == '.' || c.is_whitespace());
    let extension = Path::new(shown)
        .extension()
        .and_then(|extension| extension.to_str());

    extension.is_some_and(|extension| LAUNCHABLE.contains(&extension.to_ascii_lowercase().as_str()))
}

fn single_component(name: &str) -> bool {
    let mut components = Path::new(name).components();
    let first = components.next();

    matches!(first, Some(Component::Normal(part)) if part == name) && components.next().is_none()
}

fn check(name: &str) {
    assert!(!name.is_empty() && name.len() <= MAX_NAME_BYTES, "{name:?}");
    assert!(!name.starts_with('.') && single_component(name), "{name:?}");
    assert!(!name.chars().any(unsafe_char), "{name:?}");
    assert!(!launchable(name), "{name:?}");
}

fuzz_target!(|data: &[u8]| {
    let Some((&number, rest)) = data.split_first() else {
        return;
    };

    let cleaned = clean_name(&String::from_utf8_lossy(rest));

    check(&cleaned);

    for number in [1, 1 + u32::from(number) * 4 % MAX_NUMBER, MAX_NUMBER] {
        check(&numbered(&cleaned, number));
    }
});
