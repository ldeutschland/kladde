use super::copy_name;

const CLEANED_NAME_BYTES: usize = 180;
const HIDDEN_TYPE: &str = ".html";
const CUT_OFF_BYTES: usize = 300;

#[test]
fn a_long_name_cut_short_still_ends_in_its_checked_type() {
    let kept = format!(
        "{}{HIDDEN_TYPE}",
        "x".repeat(CLEANED_NAME_BYTES - HIDDEN_TYPE.len())
    );
    let name = format!("{kept}{}.docx", "y".repeat(CUT_OFF_BYTES));

    assert_eq!(copy_name(&name), Some(format!("{kept}.docx")));
}

#[test]
fn a_copy_gets_a_clean_stem_and_the_lowercase_checked_type() {
    assert_eq!(copy_name("Bericht.DOCX").as_deref(), Some("Bericht.docx"));
    assert_eq!(
        copy_name("../../Bericht.docx").as_deref(),
        Some("_.._Bericht.docx")
    );
    assert_eq!(
        copy_name("Rechnung\u{202E}xcod.pages").as_deref(),
        Some("Rechnung_xcod.pages")
    );

    for name in [
        ".docx",
        "Bericht",
        "Bericht.",
        "Bericht.html",
        "Bericht.docx.sh",
    ] {
        assert_eq!(copy_name(name), None, "{name}");
    }
}
