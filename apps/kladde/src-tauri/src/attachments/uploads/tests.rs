use super::{Holding, Placement, RETRY_SECONDS, Sending, Sorted, Uploads, lost_and_dropped};
use crate::attachments::network::{Hold, Network, Rules};
use std::collections::{BTreeMap, BTreeSet};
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

fn online(expensive: bool) -> Network {
    Network {
        online: true,
        expensive,
        constrained: false,
    }
}

#[test]
fn a_file_waits_while_it_is_processed_and_a_stopped_one_is_left_out() {
    let (stopped, busy, ready) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
    let holding = Holding {
        stopped: BTreeSet::from([stopped]),
        processing: BTreeSet::from([busy, stopped]),
        rules: Rules::default(),
        network: online(false),
    };

    assert_eq!(holding.placement(stopped, 1), Placement::Skip);
    assert_eq!(
        holding.placement(busy, 1),
        Placement::Hold(Hold::Processing)
    );
    assert_eq!(holding.placement(ready, 1), Placement::Upload);

    let cellular = Holding {
        network: online(true),
        rules: Rules {
            cellular: false,
            low_data: true,
        },
        ..holding
    };

    assert_eq!(cellular.placement(ready, 1), Placement::Hold(Hold::Wifi));
}

#[test]
fn only_files_waiting_for_processing_join_the_batch_while_held() {
    let mut sorted = Sorted::default();
    let (ready, busy, on_wifi, stopped) = (
        Uuid::new_v4(),
        Uuid::new_v4(),
        Uuid::new_v4(),
        Uuid::new_v4(),
    );
    let parts: Vec<Uuid> = (0..4).map(|_| Uuid::new_v4()).collect();

    sorted.place(parts[0], ready, Placement::Upload);
    sorted.place(parts[1], busy, Placement::Hold(Hold::Processing));
    sorted.place(parts[2], on_wifi, Placement::Hold(Hold::Wifi));
    sorted.place(parts[3], stopped, Placement::Skip);

    assert_eq!(sorted.kept, vec![(parts[0], Some(ready))]);
    assert_eq!(sorted.processing, vec![(parts[1], Some(busy))]);
    assert_eq!(
        sorted.held,
        BTreeMap::from([(busy, Hold::Processing), (on_wifi, Hold::Wifi)])
    );
}
