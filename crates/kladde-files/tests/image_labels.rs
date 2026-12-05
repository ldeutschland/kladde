use kladde_files::image_labels::{german, searchable, shown, shown_labels};

fn ids(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| name.to_string()).collect()
}

#[test]
fn common_vision_labels_have_german_words() {
    assert_eq!(german("beach"), Some("Strand"));
    assert_eq!(german("dog"), Some("Hund"));
    assert_eq!(german("water_body"), Some("Gewässer"));
    assert_eq!(german("receipt"), Some("Kassenbon"));
    assert_eq!(german("abacus"), None);
    assert_eq!(german("Beach"), None);
}

#[test]
fn shown_labels_prefer_german_and_spell_out_the_rest() {
    assert_eq!(shown("beach"), "Strand");
    assert_eq!(shown("adult_cat"), "adult cat");
    assert_eq!(shown("abacus"), "abacus");
}

#[test]
fn searchable_words_hold_german_and_english() {
    assert_eq!(
        searchable(&ids(&["beach", "water_body", "abacus"])),
        "Strand beach Gewässer water body abacus"
    );
}

#[test]
fn searchable_words_appear_once() {
    assert_eq!(
        searchable(&ids(&["dog", "canine", "dog"])),
        "Hund dog canine"
    );
}

#[test]
fn only_vision_identifiers_become_words() {
    let odd = ids(&["", "Beach", "be ach", "strand<b>", "über", "dog"]);

    assert_eq!(searchable(&odd), "Hund dog");
}

#[test]
fn at_most_thirty_two_labels_count() {
    let many: Vec<String> = (0..40)
        .map(|index| format!("label_{}", "x".repeat(index + 1)))
        .collect();
    let words = searchable(&many);

    assert!(words.contains(&format!("label {}", "x".repeat(32))));
    assert!(!words.contains(&format!("label {}", "x".repeat(33))));
}

#[test]
fn shown_labels_name_each_word_once() {
    assert_eq!(
        shown_labels(&ids(&["sky", "blue_sky", "ocean", "adult_cat", "Beach"])),
        vec!["Himmel", "Meer", "adult cat"]
    );
}
