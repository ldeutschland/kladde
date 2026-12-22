use super::{Change, NOT_READY, drive_finder_requests, give_up_claimed, queued};
use uuid::Uuid;

#[test]
fn a_reloaded_window_gives_back_what_it_had_taken_and_keeps_the_rest() {
    let trash = || Change::Trash { id: Uuid::new_v4() };
    let (_, mut taken) = queued(trash()).unwrap();

    assert_eq!(drive_finder_requests().len(), 1);
    let (waiting, mut unread) = queued(trash()).unwrap();

    give_up_claimed();

    assert_eq!(taken.try_recv().unwrap(), Err(NOT_READY.to_string()));
    assert!(unread.try_recv().is_err());
    assert_eq!(drive_finder_requests()[0].request, waiting);
}
