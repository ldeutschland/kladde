use super::{Expired, Item, Journal, Marks, PAGE, placed, placed_in_trash, shown_name};
use kladde_store::DriveEntry;
use uuid::Uuid;

fn folder(parent: Option<Uuid>) -> DriveEntry {
    DriveEntry {
        id: Uuid::new_v4(),
        folder: true,
        name: "Ordner".into(),
        parent,
        size: 0,
        modified: 0,
        revision: None,
    }
}

fn file(name: &str, parent: Option<Uuid>) -> DriveEntry {
    DriveEntry {
        id: Uuid::new_v4(),
        folder: false,
        name: name.into(),
        parent,
        size: 12,
        modified: 1_760_000_000_000,
        revision: Some(Uuid::new_v4()),
    }
}

fn items(entries: &[DriveEntry]) -> Vec<Item> {
    placed(entries.to_vec(), &Marks::default())
}

fn marked(entries: &[DriveEntry], marks: &Marks, id: Uuid) -> Item {
    placed(entries.to_vec(), marks)
        .into_iter()
        .find(|item| item.id == id)
        .unwrap()
}

fn parent_of(entries: &[DriveEntry], id: Uuid) -> Option<Uuid> {
    items(entries)
        .into_iter()
        .find(|item| item.id == id)
        .and_then(|item| item.parent)
}

#[test]
fn names_are_made_safe_for_the_finder() {
    assert_eq!(shown_name("a/b.txt"), "a-b.txt");
    assert_eq!(shown_name("  Brief\u{0}.txt "), "Brief.txt");
    assert_eq!(shown_name(""), "Unbenannt");
    assert_eq!(shown_name(".."), "Unbenannt ..");
}

#[test]
fn an_item_with_a_missing_parent_sits_in_the_root() {
    let lost = file("a.txt", Some(Uuid::new_v4()));

    assert_eq!(parent_of(std::slice::from_ref(&lost), lost.id), None);
}

#[test]
fn a_file_cannot_be_a_parent() {
    let holder = file("a.txt", None);
    let inside = file("b.txt", Some(holder.id));

    assert_eq!(parent_of(&[holder, inside.clone()], inside.id), None);
}

#[test]
fn folders_in_a_cycle_move_to_the_root() {
    let mut first = folder(None);
    let second = folder(Some(first.id));

    first.parent = Some(second.id);
    let inside = file("a.txt", Some(second.id));
    let entries = [first.clone(), second.clone(), inside.clone()];

    assert_eq!(parent_of(&entries, first.id), None);
    assert_eq!(parent_of(&entries, second.id), None);
    assert_eq!(parent_of(&entries, inside.id), Some(second.id));
}

#[test]
fn absorbing_the_same_tree_twice_changes_nothing() {
    let mut journal = Journal::default();
    let entries = [file("a.txt", None)];

    assert!(journal.absorb(items(&entries)));
    let anchor = journal.anchor();

    assert!(!journal.absorb(items(&entries)));
    assert_eq!(journal.anchor(), anchor);
}

#[test]
fn a_rename_is_reported_after_the_anchor() {
    let mut journal = Journal::default();
    let mut entry = file("a.txt", None);

    journal.absorb(items(std::slice::from_ref(&entry)));
    let anchor = journal.anchor();

    entry.name = "b.txt".into();
    journal.absorb(items(std::slice::from_ref(&entry)));
    let changes = journal.changes(&anchor).unwrap();

    assert_eq!(changes.updated.len(), 1);
    assert_eq!(changes.updated[0].name, "b.txt");
    assert!(changes.deleted.is_empty());
    assert_eq!(changes.anchor, journal.anchor());
    assert!(!changes.more);
}

#[test]
fn a_removed_item_is_reported_as_deleted() {
    let mut journal = Journal::default();
    let entry = file("a.txt", None);

    journal.absorb(items(std::slice::from_ref(&entry)));
    let anchor = journal.anchor();

    journal.absorb(Vec::new());
    let changes = journal.changes(&anchor).unwrap();

    assert_eq!(changes.deleted, [entry.id]);
    assert!(changes.updated.is_empty());
    assert_eq!(journal.item(entry.id), None);
}

#[test]
fn an_item_that_came_back_is_not_reported_as_deleted() {
    let mut journal = Journal::default();
    let entry = file("a.txt", None);

    journal.absorb(items(std::slice::from_ref(&entry)));
    let anchor = journal.anchor();

    journal.absorb(Vec::new());
    journal.absorb(items(std::slice::from_ref(&entry)));
    let changes = journal.changes(&anchor).unwrap();

    assert!(changes.deleted.is_empty());
    assert_eq!(changes.updated.len(), 1);
}

#[test]
fn a_foreign_or_broken_anchor_is_expired() {
    let mut journal = Journal::default();

    journal.absorb(items(&[file("a.txt", None)]));

    assert_eq!(journal.changes(&Journal::default().anchor()), Err(Expired));
    assert_eq!(journal.changes("nonsense"), Err(Expired));
    assert_eq!(journal.changes(""), Err(Expired));
}

#[test]
fn an_anchor_from_the_future_is_expired() {
    let journal = Journal::default();
    let ahead = journal.anchor().replace(":0", ":7");

    assert_eq!(journal.changes(&ahead), Err(Expired));
}

#[test]
fn many_changes_arrive_in_pages() {
    let mut journal = Journal::default();
    let start = journal.anchor();
    let entries: Vec<DriveEntry> = (0..PAGE + 3).map(|_| file("a.txt", None)).collect();

    journal.absorb(items(&entries));
    let first = journal.changes(&start).unwrap();
    let second = journal.changes(&first.anchor).unwrap();

    assert_eq!(first.updated.len(), PAGE);
    assert!(first.more);
    assert_eq!(second.updated.len(), 3);
    assert!(!second.more);
    assert_eq!(second.anchor, journal.anchor());
}

#[test]
fn children_are_listed_in_pages_by_parent() {
    let mut journal = Journal::default();
    let holder = folder(None);
    let mut entries: Vec<DriveEntry> = (0..PAGE + 2)
        .map(|_| file("a.txt", Some(holder.id)))
        .collect();

    entries.push(holder.clone());
    entries.push(file("outside.txt", None));
    journal.absorb(items(&entries));
    let first = journal.children(Some(holder.id), None);
    let second = journal.children(Some(holder.id), first.next);

    assert_eq!(first.items.len(), PAGE);
    assert_eq!(second.items.len(), 2);
    assert_eq!(second.next, None);
    assert_eq!(journal.children(None, None).items.len(), 2);
    assert_eq!(journal.everything(None).items.len(), PAGE);
}

#[test]
fn a_twin_is_found_by_name_without_case() {
    let mut journal = Journal::default();
    let holder = folder(None);
    let entry = file("Brief.TXT", Some(holder.id));

    journal.absorb(items(&[holder.clone(), entry.clone()]));
    let found = journal.child_named(Some(holder.id), "brief.txt", false);

    assert_eq!(found.map(|item| item.id), Some(entry.id));
    assert_eq!(journal.child_named(None, "brief.txt", false), None);
    assert_eq!(
        journal.child_named(Some(holder.id), "brief.txt", true),
        None
    );
}

#[test]
fn only_folders_and_the_root_take_items() {
    let mut journal = Journal::default();
    let holder = folder(None);
    let entry = file("a.txt", None);

    journal.absorb(items(&[holder.clone(), entry.clone()]));

    assert!(journal.is_folder(None));
    assert!(journal.is_folder(Some(holder.id)));
    assert!(!journal.is_folder(Some(entry.id)));
    assert!(!journal.is_folder(Some(Uuid::new_v4())));
}

#[test]
fn a_pin_keeps_the_item_and_everything_below_it() {
    let pinned = folder(None);
    let inner = folder(Some(pinned.id));
    let deep = file("a.txt", Some(inner.id));
    let alone = file("b.txt", None);
    let outside = file("c.txt", None);
    let entries = [
        pinned.clone(),
        inner.clone(),
        deep.clone(),
        alone.clone(),
        outside.clone(),
    ];
    let marks = Marks {
        pins: [pinned.id, alone.id].into(),
        ..Marks::default()
    };

    assert!(marked(&entries, &marks, pinned.id).kept);
    assert!(marked(&entries, &marks, inner.id).kept);
    assert!(marked(&entries, &marks, deep.id).kept);
    assert!(marked(&entries, &marks, alone.id).kept);
    assert!(!marked(&entries, &marks, outside.id).kept);
}

#[test]
fn a_file_with_waiting_parts_is_not_uploaded_yet() {
    let holder = folder(None);
    let waiting = file("a.txt", Some(holder.id));
    let sent = file("b.txt", None);
    let entries = [holder.clone(), waiting.clone(), sent.clone()];
    let marks = Marks {
        unsent: [waiting.id, holder.id].into(),
        ..Marks::default()
    };

    assert!(!marked(&entries, &marks, waiting.id).uploaded);
    assert!(marked(&entries, &marks, sent.id).uploaded);
    assert!(marked(&entries, &marks, holder.id).uploaded);
}

#[test]
fn a_finished_upload_is_reported_as_a_change() {
    let mut journal = Journal::default();
    let entry = file("a.txt", None);
    let waiting = Marks {
        unsent: [entry.id].into(),
        ..Marks::default()
    };

    journal.absorb(placed(vec![entry.clone()], &waiting));
    let anchor = journal.anchor();

    journal.absorb(placed(vec![entry], &Marks::default()));
    let changes = journal.changes(&anchor).unwrap();

    assert_eq!(changes.updated.len(), 1);
    assert!(changes.updated[0].uploaded);
}

fn with_trash(live: &[DriveEntry], trashed: &[DriveEntry]) -> Journal {
    let mut journal = Journal::default();
    let mut items = items(live);

    items.extend(placed_in_trash(trashed.to_vec(), &Marks::default()));
    journal.absorb(items);

    journal
}

#[test]
fn a_trashed_item_sits_in_the_trash_and_keeps_its_folder_inside_it() {
    let lone = file("weg.txt", None);
    let trashed_folder = folder(None);
    let inside = file("drin.txt", Some(trashed_folder.id));
    let live_folder = folder(None);
    let left_behind = file("raus.txt", Some(live_folder.id));
    let journal = with_trash(
        std::slice::from_ref(&live_folder),
        &[
            lone.clone(),
            trashed_folder.clone(),
            inside.clone(),
            left_behind.clone(),
        ],
    );
    let trash: Vec<Uuid> = journal
        .trash(None)
        .items
        .iter()
        .map(|item| item.id)
        .collect();

    assert!(journal.item(lone.id).unwrap().trashed);
    assert_eq!(
        journal.item(inside.id).unwrap().parent,
        Some(trashed_folder.id)
    );
    assert_eq!(journal.item(left_behind.id).unwrap().parent, None);
    assert_eq!(trash.len(), 3);
    assert!(trash.contains(&lone.id) && trash.contains(&trashed_folder.id));
    assert!(trash.contains(&left_behind.id) && !trash.contains(&inside.id));
}

#[test]
fn the_root_lists_no_trashed_item() {
    let live = file("da.txt", None);
    let gone = file("weg.txt", None);
    let journal = with_trash(std::slice::from_ref(&live), std::slice::from_ref(&gone));
    let root: Vec<Uuid> = journal
        .children(None, None)
        .items
        .iter()
        .map(|item| item.id)
        .collect();

    assert_eq!(root, [live.id]);
    assert_eq!(journal.everything(None).items.len(), 2);
}

#[test]
fn nothing_lands_in_a_trashed_folder_and_trashed_twins_do_not_count() {
    let trashed_folder = folder(None);
    let gone = file("Brief.txt", None);
    let journal = with_trash(&[], &[trashed_folder.clone(), gone]);

    assert!(!journal.is_folder(Some(trashed_folder.id)));
    assert!(journal.child_named(None, "brief.txt", false).is_none());
}

#[test]
fn a_trashed_item_is_kept_out_of_offline_copies_and_counts_as_uploaded() {
    let gone = file("weg.txt", None);
    let marks = Marks {
        pins: [gone.id].into(),
        unsent: Default::default(),
    };

    let item = placed_in_trash(vec![gone], &marks).pop().unwrap();

    assert!(item.trashed && !item.kept && item.uploaded);
}

#[test]
fn moving_an_item_into_the_trash_is_an_update_not_a_deletion() {
    let entry = file("a.txt", None);
    let mut journal = Journal::default();

    journal.absorb(items(std::slice::from_ref(&entry)));
    let anchor = journal.anchor();

    journal.absorb(placed_in_trash(vec![entry.clone()], &Marks::default()));
    let changes = journal.changes(&anchor).unwrap();

    assert!(changes.deleted.is_empty());
    assert_eq!(changes.updated.len(), 1);
    assert!(changes.updated[0].trashed);
}
