#![no_main]
use kladde_store::fuzzing::{excerpt, readable};
use libfuzzer_sys::fuzz_target;

const CUT_BEFORE: &str = "… ";
const CUT_AFTER: &str = " …";

fuzz_target!(|data: &[u8]| {
    let Some((&options, rest)) = data.split_first() else {
        return;
    };

    let markdown = String::from_utf8_lossy(rest);
    let text = readable(&markdown);

    assert!(text.len() <= markdown.len());
    assert!(
        text.lines()
            .all(|line| !line.trim().is_empty() && line.trim() == line)
    );

    let lead = usize::from(options & 0x3f) * 4;
    let (cut_before, cut_after) = (options & 0x40 != 0, options & 0x80 != 0);
    let shown = excerpt(&text, lead, cut_before, cut_after);

    assert!(!cut_before || shown.starts_with(CUT_BEFORE));
    assert!(!cut_after || shown.ends_with(CUT_AFTER));
});
