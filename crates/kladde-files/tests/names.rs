use kladde_files::names::{clean_name, numbered};

const FALLBACK: &str = "Kladde";
const NAME_LIMIT: usize = 180;
const TEXT_EXTENSION: &str = ".txt";

#[test]
fn path_separators_and_parent_folders_cannot_leave_the_downloads_folder() {
    assert_eq!(clean_name("../../etc/passwd"), "_.._etc_passwd");
    assert_eq!(
        clean_name("..\\..\\Library\\LaunchAgents\\x.plist"),
        "_.._Library_LaunchAgents_x.plist"
    );
    assert_eq!(clean_name("/etc/hosts"), "_etc_hosts");
    assert_eq!(clean_name("Akte: 2026/03.pdf"), "Akte_ 2026_03.pdf");

    for name in [".", "..", "...", " .. "] {
        assert_eq!(clean_name(name), FALLBACK, "{name:?}");
    }
}

#[test]
fn leading_dots_cannot_hide_the_file() {
    assert_eq!(clean_name(".bashrc"), "bashrc");
    assert_eq!(clean_name("...Notiz.pdf"), "Notiz.pdf");
    assert_eq!(clean_name(" .profile"), "profile");
}

#[test]
fn control_characters_become_underscores() {
    assert_eq!(clean_name("Rech\nnung\u{0}.pdf"), "Rech_nung_.pdf");
    assert_eq!(clean_name("a\u{1b}[31mb"), "a_[31mb");
    assert_eq!(clean_name("x\u{7f}\u{85}y"), "x__y");
    assert_eq!(clean_name("\tBericht.pdf\r\n"), "_Bericht.pdf__");
}

#[test]
fn bidi_and_invisible_characters_become_underscores() {
    for invisible in [
        '\u{AD}',
        '\u{61C}',
        '\u{180E}',
        '\u{200B}',
        '\u{200F}',
        '\u{2028}',
        '\u{202E}',
        '\u{2066}',
        '\u{2069}',
        '\u{FEFF}',
        '\u{FFFB}',
        '\u{E0001}',
        '\u{E007F}',
    ] {
        assert_eq!(
            clean_name(&format!("a{invisible}b.pdf")),
            "a_b.pdf",
            "{invisible:?}"
        );
    }

    assert_eq!(
        clean_name("Rechnung\u{202E}fdp.command"),
        "Rechnung_fdp.command.txt"
    );
}

#[test]
fn empty_or_blank_names_fall_back_to_kladde() {
    for name in ["", "   ", "\u{3000}", "\u{A0}\u{2003}"] {
        assert_eq!(clean_name(name), FALLBACK, "{name:?}");
    }

    assert_eq!(clean_name("  Bericht.pdf  "), "Bericht.pdf");
}

#[test]
fn long_names_keep_their_extension_and_stay_harmless() {
    let long = "ä".repeat(NAME_LIMIT);
    let pdf = clean_name(&format!("{long}.pdf"));

    assert!(pdf.starts_with("ää") && pdf.ends_with("ä.pdf"), "{pdf}");
    assert!(pdf.len() <= NAME_LIMIT);
    assert!(clean_name(&format!("{long}.command")).ends_with(".command.txt"));
    assert!(clean_name(&format!("{long}.{long}")).len() <= NAME_LIMIT);
}

#[test]
fn long_names_are_cut_to_the_byte_limit_without_splitting_a_character() {
    assert_eq!(clean_name(&"a".repeat(NAME_LIMIT * 2)).len(), NAME_LIMIT);
    assert_eq!(clean_name(&"😀".repeat(NAME_LIMIT)).len(), NAME_LIMIT);
    let uneven = clean_name(&format!("a{}", "ä".repeat(NAME_LIMIT)));

    assert_eq!(uneven.len(), NAME_LIMIT - 1);
    assert!(uneven.ends_with('ä'));
}

#[test]
fn launchable_extensions_get_a_harmless_text_extension() {
    for name in [
        "install.command",
        "RUN.SH",
        "Link.webloc",
        "Skript.Py",
        "tool.jar",
        "Paket.pkg",
    ] {
        assert_eq!(clean_name(name), format!("{name}{TEXT_EXTENSION}"));
    }

    assert_eq!(clean_name("install.sh   "), "install.sh.txt");

    for name in ["Bericht.pdf", "archiv.tar.gz", "sh", "bash.pdf"] {
        assert_eq!(clean_name(name), name);
    }
}

#[test]
fn a_launchable_extension_exposed_by_the_length_cut_is_still_defused() {
    let launchable = ".command";
    let cut = clean_name(&format!(
        "{}{launchable}.{}",
        "a".repeat(NAME_LIMIT - launchable.len()),
        "b".repeat(NAME_LIMIT)
    ));

    assert!(
        cut.ends_with(&format!("{launchable}{TEXT_EXTENSION}")),
        "{cut}"
    );
    assert_eq!(cut.len(), NAME_LIMIT + TEXT_EXTENSION.len());
}

#[test]
fn numbered_copies_keep_their_extension_last() {
    assert_eq!(numbered("Bericht.pdf", 0), "Bericht.pdf");
    assert_eq!(numbered("Bericht.pdf", 2), "Bericht (2).pdf");
    assert_eq!(numbered("archiv.tar.gz", 3), "archiv.tar (3).gz");
    assert_eq!(numbered(FALLBACK, 1), "Kladde (1)");
    assert_eq!(numbered("install.sh.txt", 2), "install.sh (2).txt");
    assert_eq!(
        numbered("Bericht.pdf", u32::MAX),
        "Bericht (4294967295).pdf"
    );
}

#[test]
fn trailing_dots_and_spaces_cannot_hide_a_launchable_extension() {
    for (name, cleaned) in [
        ("x.command.", "x.command.txt"),
        ("x.command. .", "x.command.txt"),
        ("RUN.SH...", "RUN.SH.txt"),
        ("Link.webloc .", "Link.webloc.txt"),
        ("Bericht.pdf.", "Bericht.pdf"),
        (" . .profile", "profile"),
        (". .", FALLBACK),
    ] {
        assert_eq!(clean_name(name), cleaned, "{name:?}");
    }
}
