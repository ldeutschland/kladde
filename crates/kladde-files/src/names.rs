use std::{ops::RangeInclusive, path::Path};

const FALLBACK: &str = "Kladde";
const NAME_LIMIT: usize = 180;
const EXTENSION_LIMIT: usize = 16;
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
const LAUNCHABLE: &[&str] = &[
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

fn visible(c: char) -> char {
    if c.is_control()
        || matches!(c, '/' | '\\' | ':')
        || INVISIBLE.iter().any(|range| range.contains(&c))
    {
        '_'
    } else {
        c
    }
}

fn dot_or_space(c: char) -> bool {
    c == '.' || c.is_whitespace()
}

fn cut(name: &str, limit: usize) -> &str {
    &name[..name.floor_char_boundary(limit)]
}

fn shortened(name: &str) -> String {
    if name.len() <= NAME_LIMIT {
        return name.into();
    }

    let extension = Path::new(name)
        .extension()
        .and_then(|extension| extension.to_str())
        .filter(|extension| extension.len() <= EXTENSION_LIMIT);

    match extension {
        Some(extension) => {
            let stem = cut(name, NAME_LIMIT - extension.len() - 1);

            format!("{}.{extension}", stem.trim_end_matches(dot_or_space))
        }
        None => cut(name, NAME_LIMIT).trim_end_matches(dot_or_space).into(),
    }
}

fn defused(name: &str) -> String {
    let launchable = Path::new(name)
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| LAUNCHABLE.contains(&extension.to_ascii_lowercase().as_str()));
    if launchable {
        format!("{name}.txt")
    } else {
        name.into()
    }
}

pub fn clean_name(name: &str) -> String {
    let cleaned: String = name.chars().map(visible).collect();
    let trimmed = cleaned.trim_matches(dot_or_space);

    if trimmed.is_empty() {
        FALLBACK.into()
    } else {
        defused(&shortened(trimmed))
    }
}

pub fn numbered(name: &str, number: u32) -> String {
    if number == 0 {
        return name.into();
    }

    let path = Path::new(name);

    match (path.file_stem(), path.extension()) {
        (Some(stem), Some(extension)) => format!(
            "{} ({number}).{}",
            stem.to_string_lossy(),
            extension.to_string_lossy()
        ),
        _ => format!("{name} ({number})"),
    }
}
