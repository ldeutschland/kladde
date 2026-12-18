use super::{Shown, has_room, head_view, room_limits};

use kladde_store::{FileState, MAX_KEPT_PARTS, MAX_KEPT_REVISIONS, Revision};
use uuid::Uuid;

fn revision(id: Uuid, parts: usize) -> Revision {
    Revision {
        id,
        name: "Bericht.pdf".into(),
        media: "application/pdf".into(),
        size: 1,
        parts: (0..parts).map(|_| Uuid::new_v4()).collect(),
        base: None,
        at: 1_700_000_000_000,
        modified: 1_700_000_000_000,
        dropped: false,
    }
}

fn state(revisions: Vec<Revision>, heads: Vec<Uuid>) -> FileState {
    FileState {
        current: heads.iter().max().copied(),
        heads,
        revisions,
    }
}

#[test]
fn room_counts_revisions_and_parts() {
    let one = Uuid::new_v4();
    let small = state(vec![revision(one, 10)], vec![one]);
    let crowded = state(
        (0..MAX_KEPT_REVISIONS)
            .map(|_| revision(Uuid::new_v4(), 1))
            .collect(),
        vec![],
    );

    assert!(has_room(&small, 100));
    assert!(!has_room(&small, MAX_KEPT_PARTS - 9));
    assert!(!has_room(&crowded, 1));
}

#[test]
fn room_limits_leave_space_for_the_next_revision() {
    let limits = room_limits(2048);

    assert_eq!(limits.revisions, MAX_KEPT_REVISIONS - 1);
    assert_eq!(limits.parts, MAX_KEPT_PARTS - 2048);
}

#[test]
fn heads_report_only_conflicts_and_stale_listings() {
    let (old, new, other) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
    let doc = Uuid::new_v4();
    let settled = state(vec![revision(new, 1)], vec![new]);
    let conflicted = state(vec![revision(new, 1), revision(other, 1)], vec![new, other]);
    let listed_new = Shown { doc, revision: new };
    let listed_old = Shown { doc, revision: old };

    assert!(head_view(&settled, &listed_new).is_none());

    let stale = head_view(&settled, &listed_old).unwrap();

    assert_eq!(stale.current.as_ref().map(|current| current.id), Some(new));
    assert!(!stale.known);
    assert_eq!(head_view(&conflicted, &listed_new).unwrap().heads, 2);
}
