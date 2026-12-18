use super::{RETRY_SECONDS, Sending, Uploads, lost_and_dropped};
use std::time::Duration;
use uuid::Uuid;

const REPEATED_FAILURES: usize = 3;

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

#[test]
fn a_failing_upload_pauses_and_backs_off_only_its_own_space() {
    let uploads = Uploads::default();
    let (often, once, other) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
    let first = Duration::from_secs(RETRY_SECONDS[0]);
    let after_repeats = Duration::from_secs(RETRY_SECONDS[REPEATED_FAILURES - 1]);

    for _ in 0..REPEATED_FAILURES {
        uploads.settle(often, false);
    }

    uploads.settle(once, false);

    assert!(uploads.paused(often) && uploads.paused(once));
    assert!(!uploads.paused(other));
    assert_eq!(uploads.paused_for(other), Duration::ZERO);
    assert!(uploads.paused_for(once) <= first);
    assert!(uploads.paused_for(often) > first && uploads.paused_for(often) <= after_repeats);

    uploads.settle(often, true);

    assert!(!uploads.paused(often));
    assert!(uploads.paused(once));
}

#[test]
fn a_round_takes_parts_until_a_general_failure_stops_it() {
    let sending = Sending::new();

    assert!(sending.takes_more());
    sending.take();
    sending.take();
    assert!(sending.left_some(3));
    assert!(!sending.left_some(2));
    sending.stop();
    assert!(!sending.takes_more());
}
