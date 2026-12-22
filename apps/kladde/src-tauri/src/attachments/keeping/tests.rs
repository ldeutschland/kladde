use super::{clean_title, moving, unfinished};
use crate::attachments::{downloads::waits_for_power, transfers::Overview};
use crate::platform::app_lifecycle::derive_allowed;

use kladde_store::{Direction, JobState, PINNED, PREFETCH, TransferJob};
use uuid::Uuid;

fn overview(done: u64, total: u64) -> Overview {
    Overview {
        done,
        total,
        ..Overview::default()
    }
}

fn job(priority: u8, direction: Direction, state: JobState) -> TransferJob {
    TransferJob {
        doc: Uuid::new_v4(),
        space: Uuid::new_v4(),
        direction,
        revision: None,
        priority,
        state,
        error: None,
        attempts: 0,
        retry_at: 0,
        size: 0,
    }
}

#[test]
fn titles_are_plain_short_and_never_empty() {
    assert_eq!(
        clean_title("  Fotos werden übertragen \n").as_deref(),
        Some("Fotos werden übertragen")
    );
    assert_eq!(clean_title("\u{0}\u{7}  "), None);
    assert_eq!(clean_title(&"x".repeat(500)).unwrap().chars().count(), 80);
}

#[test]
fn only_unfinished_running_work_keeps_the_app_busy() {
    assert!(moving(&overview(10, 100)));
    assert!(!moving(&overview(100, 100)));
    assert!(!moving(&overview(0, 0)));
    assert!(!moving(&Overview {
        paused: true,
        ..overview(10, 100)
    }));
    assert!(!moving(&Overview {
        problem: Some("network"),
        ..overview(10, 100)
    }));
}

#[test]
fn stalled_uploads_count_as_unfinished_until_they_are_paused_or_done() {
    let stalled = Overview {
        problem: Some("network"),
        ..overview(10, 100)
    };

    assert!(unfinished(&stalled));
    assert!(!unfinished(&overview(100, 100)));
    assert!(!unfinished(&Overview {
        paused: true,
        ..stalled
    }));
}

#[test]
fn deriving_waits_in_the_background_and_on_low_power() {
    assert!(derive_allowed(false, false));
    assert!(!derive_allowed(true, false));
    assert!(!derive_allowed(false, true));
}

#[test]
fn prefetching_waits_on_low_power_and_pinned_files_do_not() {
    let prefetch = job(PREFETCH, Direction::Down, JobState::Queued);

    assert!(waits_for_power(&prefetch, true));
    assert!(!waits_for_power(&prefetch, false));
    assert!(!waits_for_power(
        &job(PINNED, Direction::Down, JobState::Queued),
        true
    ));
    assert!(!waits_for_power(
        &job(PREFETCH, Direction::Up, JobState::Queued),
        true
    ));
    assert!(!waits_for_power(
        &job(PREFETCH, Direction::Down, JobState::Paused),
        true
    ));
}
