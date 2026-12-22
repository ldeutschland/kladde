use super::{
    Claim, JobView, Stop, backoff, cancel_running, download_problem, held, keeps_going, listed,
    retry_after, without_access,
};

use crate::{
    attachments::{
        network::{Hold, LARGE_FILE_BYTES, Network, Rules, hold, largest_allowed},
        relay_blobs::Refusal,
        uploads::fails_one_file,
    },
    sync::stored_account::UNCONFIRMED,
};

use kladde_store::{Direction, JobState, PINNED, TransferJob};
use uuid::Uuid;

const ONLINE: Network = Network {
    online: true,
    expensive: false,
    constrained: false,
};

const ALLOWED: Rules = Rules {
    cellular: true,
    low_data: true,
};

fn job(direction: Direction, state: JobState, size: u64) -> TransferJob {
    TransferJob {
        doc: Uuid::new_v4(),
        space: Uuid::new_v4(),
        direction,
        revision: Some(Uuid::new_v4()),
        priority: PINNED,
        state,
        error: None,
        attempts: 0,
        retry_at: 0,
        size,
    }
}

fn shown(doc: Uuid, space: Uuid) -> JobView {
    JobView {
        space,
        doc,
        direction: Direction::Down,
        state: JobState::Queued,
        priority: PINNED,
        error: None,
        hold: Some(Hold::Wifi),
    }
}

#[test]
fn without_a_connection_everything_waits_for_the_network() {
    let offline = Network {
        online: false,
        ..ONLINE
    };

    assert_eq!(hold(offline, ALLOWED, 1), Some(Hold::Network));
    assert_eq!(largest_allowed(offline, ALLOWED), None);
}

#[test]
fn cellular_waits_for_wifi_only_when_switched_off() {
    let cellular = Network {
        expensive: true,
        ..ONLINE
    };

    let switched_off = Rules {
        cellular: false,
        ..ALLOWED
    };

    assert_eq!(hold(cellular, ALLOWED, u64::MAX), None);
    assert_eq!(hold(cellular, switched_off, 1), Some(Hold::Wifi));
    assert_eq!(largest_allowed(cellular, switched_off), None);
}

#[test]
fn low_data_mode_holds_only_large_files() {
    let constrained = Network {
        constrained: true,
        ..ONLINE
    };

    let ignored = Rules {
        low_data: false,
        ..ALLOWED
    };

    assert_eq!(hold(constrained, ALLOWED, LARGE_FILE_BYTES), None);
    assert_eq!(
        hold(constrained, ALLOWED, LARGE_FILE_BYTES + 1),
        Some(Hold::Wifi)
    );
    assert_eq!(hold(constrained, ignored, u64::MAX), None);
    assert_eq!(
        largest_allowed(constrained, ALLOWED),
        Some(LARGE_FILE_BYTES)
    );
    assert_eq!(largest_allowed(ONLINE, ALLOWED), Some(u64::MAX));
}

#[test]
fn a_running_download_stops_once_it_is_dropped_or_held() {
    let cellular = Network {
        expensive: true,
        ..ONLINE
    };

    let wifi_only = Rules {
        cellular: false,
        ..ALLOWED
    };

    assert!(keeps_going(true, ONLINE, wifi_only, u64::MAX));
    assert!(keeps_going(true, cellular, ALLOWED, u64::MAX));
    assert!(!keeps_going(false, ONLINE, ALLOWED, 0));
    assert!(!keeps_going(true, cellular, wifi_only, 0));
}

#[test]
fn retries_back_off_up_to_a_minute() {
    let steps: Vec<i64> = (0..8).map(backoff).collect();

    assert_eq!(steps, vec![2, 4, 8, 16, 32, 60, 60, 60]);
}

#[test]
fn a_missing_blob_is_retried_soon_then_rarely_and_a_refusal_fails() {
    assert_eq!(retry_after(Refusal::Missing, 0), Some(5));
    assert_eq!(retry_after(Refusal::Missing, 3), Some(40));
    assert_eq!(retry_after(Refusal::Missing, 7), Some(600));
    assert_eq!(retry_after(Refusal::Missing, 30), Some(600));
    assert_eq!(retry_after(Refusal::Busy, 2), Some(8));
    assert_eq!(retry_after(Refusal::Unreachable, 9), Some(60));
    assert_eq!(retry_after(Refusal::Denied, 0), None);
    assert_eq!(retry_after(Refusal::Invalid, 0), None);
}

#[test]
fn reasons_keep_the_renderer_retrying_only_when_it_helps() {
    assert_eq!(Refusal::Busy.reason(), "Download failed");
    assert_eq!(Refusal::Unreachable.reason(), "Download failed");
    assert_eq!(Refusal::Missing.reason(), "Download denied");
    assert_eq!(Refusal::Invalid.reason(), "Invalid blob");
}

#[test]
fn only_queued_downloads_are_held() {
    let offline = Network {
        online: false,
        ..ONLINE
    };

    let queued = job(Direction::Down, JobState::Queued, 1);
    let paused = job(Direction::Down, JobState::Paused, 1);
    let upload = job(Direction::Up, JobState::Failed, 1);

    assert_eq!(held(&queued, offline, ALLOWED, false), Some(Hold::Network));
    assert_eq!(held(&queued, ONLINE, ALLOWED, true), Some(Hold::Device));
    assert_eq!(held(&queued, ONLINE, ALLOWED, false), None);
    assert_eq!(held(&paused, offline, ALLOWED, true), None);
    assert_eq!(held(&upload, offline, ALLOWED, true), None);
}

#[test]
fn only_file_problems_fail_a_single_upload() {
    assert!(fails_one_file("Invalid local file"));
    assert!(fails_one_file("Blob conflict"));
    assert!(fails_one_file("Upload refused"));
    assert!(!fails_one_file("Sync server storage full"));
    assert!(!fails_one_file("Upload failed"));
}

#[test]
fn claims_share_a_token_until_it_is_cancelled() {
    let doc = Uuid::new_v4();
    let first = Claim::new(doc);
    let second = Claim::new(doc);

    cancel_running(doc);

    assert!(first.token.is_cancelled() && second.token.is_cancelled());

    let fresh = Claim::new(doc);

    assert!(!fresh.token.is_cancelled());
}

#[test]
fn the_job_list_reaches_the_renderer_in_the_shape_it_checks() {
    let (doc, space) = (Uuid::new_v4(), Uuid::new_v4());
    let sent = serde_json::to_value(listed(vec![shown(doc, space)])).unwrap();
    let expected = serde_json::json!({
        "jobs": [{
            "space": space.to_string(),
            "doc": doc.to_string(),
            "direction": "down",
            "state": "queued",
            "priority": 1,
            "error": null,
            "hold": "wifi",
        }],
        "more": 0,
    });

    assert_eq!(sent, expected);
}

#[test]
fn long_job_lists_are_cut() {
    let many = (0..205)
        .map(|_| shown(Uuid::new_v4(), Uuid::new_v4()))
        .collect();
    let list = serde_json::to_value(listed(many)).unwrap();

    assert_eq!(list["jobs"].as_array().unwrap().len(), 200);
    assert_eq!(list["more"], 5);
}

#[test]
fn the_network_problem_wins_over_a_full_device() {
    assert_eq!(download_problem(false, true, true), Some("network"));
    assert_eq!(download_problem(true, true, true), Some("device"));
    assert_eq!(download_problem(true, false, true), None);
    assert_eq!(download_problem(false, true, false), None);
}

#[test]
fn downloads_wait_while_new_keys_are_unconfirmed_and_are_refused_without_access() {
    assert!(matches!(
        without_access(UNCONFIRMED.to_string()),
        Stop::Local
    ));
    assert!(matches!(
        without_access("Not signed in".to_string()),
        Stop::Refused(Refusal::Denied)
    ));
}
