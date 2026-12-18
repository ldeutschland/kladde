use super::{chosen, idle_before};

const DAY: i64 = 24 * 60 * 60;

#[test]
fn a_missing_or_strange_setting_means_thirty_days() {
    assert_eq!(chosen(None), 30);
    assert_eq!(chosen(Some(b"12")), 30);
    assert_eq!(chosen(Some(b"soon")), 30);
    assert_eq!(chosen(Some(&[0xff])), 30);
}

#[test]
fn a_stored_choice_is_kept() {
    assert_eq!(chosen(Some(b"0")), 0);
    assert_eq!(chosen(Some(b"7")), 7);
    assert_eq!(chosen(Some(b"90")), 90);
}

#[test]
fn never_means_nothing_counts_as_idle() {
    assert_eq!(idle_before(1_000_000, 0, DAY), None);
}

#[test]
fn files_unused_for_the_chosen_days_are_idle() {
    assert_eq!(idle_before(100 * DAY, 7, DAY), Some(93 * DAY));
    assert_eq!(idle_before(100 * DAY, 90, DAY), Some(10 * DAY));
}
