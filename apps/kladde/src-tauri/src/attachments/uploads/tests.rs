use super::lost_and_dropped;

#[test]
fn a_lost_part_is_uploaded_again_while_its_file_still_names_it() {
    assert!(!lost_and_dropped(true, false, || true));
}

#[test]
fn a_lost_part_the_file_dropped_stays_gone() {
    assert!(lost_and_dropped(true, false, || false));
}

#[test]
fn parts_the_relay_holds_or_never_had_are_left_to_the_usual_rules() {
    assert!(!lost_and_dropped(true, true, || false));
    assert!(!lost_and_dropped(false, false, || false));
    assert!(!lost_and_dropped(false, true, || false));
}
