use super::{
    Direction, FileTransfer, Ledger, MAX_LISTED, Planned, overview, set_problem, troubled_spaces,
};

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

fn planned(doc: Uuid, size: u64, held: bool) -> Planned {
    Planned {
        part: Uuid::new_v4(),
        doc,
        size,
        held,
    }
}

fn amounts(ledger: &Ledger) -> (u64, u64) {
    let overview = ledger.overview(false);

    (overview.done, overview.total)
}

#[test]
fn finished_files_keep_counting_until_the_whole_batch_is_sent() {
    let mut ledger = Ledger::default();
    let (space, sent, waiting) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
    let (first, second) = (planned(sent, PART, false), planned(waiting, TAIL, false));

    ledger.plan(Direction::Up, space, &[first, second]);
    ledger.finish((Direction::Up, first.part));

    assert_eq!(amounts(&ledger), (PART, PART + TAIL));
    assert!(file(&ledger, sent).is_none());
    assert!(file(&ledger, waiting).is_some());

    ledger.finish((Direction::Up, second.part));

    assert_eq!(ledger.overview(false), Default::default());
}

#[test]
fn files_held_for_processing_count_but_are_not_listed() {
    let mut ledger = Ledger::default();
    let (space, ready, busy) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());

    ledger.plan(
        Direction::Up,
        space,
        &[planned(ready, PART, false), planned(busy, TAIL, true)],
    );

    let overview = ledger.overview(false);

    assert_eq!(overview.total, PART + TAIL);
    assert_eq!(overview.files.len(), 1);
    assert_eq!(overview.files[0].doc, ready);
}

#[test]
fn the_next_round_keeps_what_the_batch_already_sent() {
    let mut ledger = Ledger::default();
    let (space, done, split, later) = (
        Uuid::new_v4(),
        Uuid::new_v4(),
        Uuid::new_v4(),
        Uuid::new_v4(),
    );
    let finished = planned(done, PART, false);
    let (head, tail) = (planned(split, PART, false), planned(split, TAIL, false));

    ledger.plan(Direction::Up, space, &[finished, head, tail]);
    ledger.finish((Direction::Up, finished.part));
    ledger.finish((Direction::Up, head.part));
    ledger.plan(Direction::Up, space, &[tail, planned(later, TAIL, false)]);

    assert_eq!(amounts(&ledger), (2 * PART, 2 * PART + 2 * TAIL));
    assert_eq!(file(&ledger, split).unwrap().done, PART);
}

#[test]
fn a_plan_changes_only_its_own_space_and_direction() {
    let mut ledger = Ledger::default();
    let (space, other_space) = (Uuid::new_v4(), Uuid::new_v4());
    let (gone, elsewhere, fetched) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());

    ledger.plan(Direction::Up, space, &[planned(gone, PART, false)]);
    ledger.plan(
        Direction::Up,
        other_space,
        &[planned(elsewhere, TAIL, false)],
    );
    ledger.expect((Direction::Down, Uuid::new_v4()), space, fetched, PART);
    ledger.plan(Direction::Up, space, &[]);

    assert!(file(&ledger, gone).is_none());
    assert!(file(&ledger, elsewhere).is_some());
    assert!(file(&ledger, fetched).is_some());
}

#[test]
fn a_batch_left_empty_starts_the_next_one_from_zero() {
    let mut ledger = Ledger::default();
    let (space, sent, failed, next) = (
        Uuid::new_v4(),
        Uuid::new_v4(),
        Uuid::new_v4(),
        Uuid::new_v4(),
    );
    let first = planned(sent, PART, false);

    ledger.plan(Direction::Up, space, &[first, planned(failed, TAIL, false)]);
    ledger.finish((Direction::Up, first.part));
    ledger.drop_file(Direction::Up, space, failed);

    assert_eq!(ledger.overview(false), Default::default());

    ledger.plan(Direction::Up, space, &[planned(next, TAIL, false)]);

    assert_eq!(amounts(&ledger), (0, TAIL));
}

#[test]
fn uploads_and_downloads_finish_into_batches_of_their_own() {
    let mut ledger = Ledger::default();
    let space = Uuid::new_v4();
    let (sent, fetched) = (Uuid::new_v4(), Uuid::new_v4());
    let (up_done, down_done) = (Uuid::new_v4(), Uuid::new_v4());

    ledger.expect((Direction::Up, up_done), space, sent, PART);
    ledger.expect((Direction::Up, Uuid::new_v4()), space, Uuid::new_v4(), TAIL);
    ledger.expect((Direction::Down, down_done), space, fetched, PART);
    ledger.expect(
        (Direction::Down, Uuid::new_v4()),
        space,
        Uuid::new_v4(),
        TAIL,
    );
    ledger.finish((Direction::Up, up_done));
    ledger.finish((Direction::Down, down_done));

    assert_eq!(amounts(&ledger), (2 * PART, 2 * PART + 2 * TAIL));

    ledger.abandon_all(Direction::Down);

    assert_eq!(amounts(&ledger), (PART, PART + TAIL));
}

#[test]
fn the_upload_problems_of_two_notebooks_are_kept_apart() {
    let (first, second) = (Uuid::new_v4(), Uuid::new_v4());

    assert!(!set_problem(first, None));
    assert!(set_problem(first, Some("network")));
    assert!(set_problem(second, Some("quota")));
    assert!(set_problem(first, None));
    assert_eq!(troubled_spaces(), [second]);
    assert_eq!(overview().problem, Some("quota"));
    assert!(set_problem(second, None));
    assert!(troubled_spaces().is_empty());
    assert_eq!(overview().problem, None);
}
