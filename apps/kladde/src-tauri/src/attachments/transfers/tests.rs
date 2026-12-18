use super::{Direction, FileTransfer, Ledger, MAX_LISTED};
use uuid::Uuid;

const PART: u64 = 8 * 1024 * 1024;
const TAIL: u64 = 1000;

fn file(ledger: &Ledger, doc: Uuid) -> Option<FileTransfer> {
    ledger
        .overview(false)
        .files
        .into_iter()
        .find(|file| file.doc == doc)
}

#[test]
fn the_parts_of_a_file_add_up_and_leave_together() {
    let mut ledger = Ledger::default();
    let (space, doc) = (Uuid::new_v4(), Uuid::new_v4());
    let (first, second) = (Uuid::new_v4(), Uuid::new_v4());

    ledger.expect((Direction::Up, first), space, doc, PART);
    ledger.expect((Direction::Up, second), space, doc, TAIL);
    ledger.advance((Direction::Up, first), 100);

    let started = file(&ledger, doc).unwrap();

    assert_eq!((started.done, started.total), (100, PART + TAIL));
    ledger.finish((Direction::Up, first));
    assert_eq!(file(&ledger, doc).unwrap().done, PART);
    ledger.finish((Direction::Up, second));
    assert!(file(&ledger, doc).is_none());
}

#[test]
fn progress_stays_within_the_part_and_can_start_over() {
    let mut ledger = Ledger::default();
    let (space, doc, part) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());

    ledger.expect((Direction::Down, part), space, doc, TAIL);
    ledger.advance((Direction::Down, part), u64::MAX);
    assert_eq!(file(&ledger, doc).unwrap().done, TAIL);
    ledger.restart((Direction::Down, part));
    assert_eq!(file(&ledger, doc).unwrap().done, 0);
}

#[test]
fn uploads_and_downloads_of_one_file_are_listed_apart() {
    let mut ledger = Ledger::default();
    let (space, doc) = (Uuid::new_v4(), Uuid::new_v4());

    ledger.expect((Direction::Up, Uuid::new_v4()), space, doc, TAIL);
    ledger.expect((Direction::Down, Uuid::new_v4()), space, doc, PART);
    assert_eq!(ledger.overview(false).files.len(), 2);
    ledger.abandon_all(Direction::Up);

    let left = ledger.overview(false).files;

    assert_eq!(left.len(), 1);
    assert_eq!(left[0].direction, Direction::Down);
}

#[test]
fn an_abandoned_part_no_longer_counts() {
    let mut ledger = Ledger::default();
    let (space, doc, part) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());

    ledger.expect((Direction::Up, part), space, doc, TAIL);
    ledger.abandon((Direction::Up, part));

    assert_eq!(ledger.overview(false), Default::default());
}

#[test]
fn moving_files_come_first_and_the_list_stays_short() {
    let mut ledger = Ledger::default();
    let space = Uuid::new_v4();
    let moving = Uuid::new_v4();

    for _ in 0..MAX_LISTED + 5 {
        ledger.expect((Direction::Up, Uuid::new_v4()), space, Uuid::new_v4(), TAIL);
    }

    let part = Uuid::new_v4();

    ledger.expect((Direction::Up, part), space, moving, TAIL);
    ledger.advance((Direction::Up, part), 1);

    let overview = ledger.overview(true);

    assert_eq!(overview.files.len(), MAX_LISTED);
    assert_eq!(overview.more, 6);
    assert_eq!(overview.files[0].doc, moving);
    assert_eq!(overview.total, TAIL * (MAX_LISTED as u64 + 6));
    assert!(overview.paused);
}

#[test]
fn the_overview_reaches_the_renderer_in_the_shape_it_checks() {
    let mut ledger = Ledger::default();
    let (space, doc, part) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());

    ledger.expect((Direction::Down, part), space, doc, TAIL);
    ledger.advance((Direction::Down, part), 10);

    let sent = serde_json::to_value(ledger.overview(true)).unwrap();
    let expected = serde_json::json!({
        "files": [{
            "space": space.to_string(),
            "doc": doc.to_string(),
            "direction": "down",
            "done": 10,
            "total": TAIL,
        }],
        "more": 0,
        "done": 10,
        "total": TAIL,
        "paused": true,
        "problem": null,
    });

    assert_eq!(sent, expected);
}

#[test]
fn files_no_longer_waiting_leave_the_list_with_all_their_parts() {
    let mut ledger = Ledger::default();
    let (space, other_space) = (Uuid::new_v4(), Uuid::new_v4());
    let (kept, gone, elsewhere) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
    let (done, waiting) = (Uuid::new_v4(), Uuid::new_v4());

    ledger.expect((Direction::Up, done), space, kept, PART);
    ledger.expect((Direction::Up, waiting), space, kept, TAIL);
    ledger.finish((Direction::Up, done));
    ledger.expect((Direction::Up, Uuid::new_v4()), space, gone, PART);
    ledger.expect(
        (Direction::Up, Uuid::new_v4()),
        other_space,
        elsewhere,
        PART,
    );
    ledger.expect((Direction::Down, Uuid::new_v4()), space, gone, PART);
    ledger.keep_files(Direction::Up, space, &[kept].into());

    assert_eq!(file(&ledger, kept).unwrap().done, PART);
    assert!(file(&ledger, elsewhere).is_some());
    assert!(
        ledger
            .overview(false)
            .files
            .iter()
            .all(|file| file.doc != gone || file.direction == Direction::Down)
    );
}

#[test]
fn a_dropped_file_disappears_at_once() {
    let mut ledger = Ledger::default();
    let (space, doc) = (Uuid::new_v4(), Uuid::new_v4());

    ledger.expect((Direction::Up, Uuid::new_v4()), space, doc, PART);
    ledger.expect((Direction::Up, Uuid::new_v4()), space, doc, TAIL);
    ledger.drop_file(Direction::Up, space, doc);

    assert!(file(&ledger, doc).is_none());
}
