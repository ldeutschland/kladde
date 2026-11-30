#![no_main]
use arbitrary::Arbitrary;
use kladde_fuzz::notes::{Id, Spec};
use kladde_store::{Note, Record, Store};
use libfuzzer_sys::fuzz_target;
use std::path::Path;
use uuid::Uuid;

const IN_MEMORY: &str = ":memory:";
const KEY: [u8; 32] = [0x6b; 32];
const MAX_OPS: usize = 16;
const MAX_NOTES: usize = 8;
const MAX_QUERY_BYTES: usize = 1024;
const CHECKPOINT: &str = "fuzz:checkpoint";

#[derive(Arbitrary, Debug)]
enum Change {
    Save { notes: Vec<Spec>, remote: bool },
    Merge { notes: Vec<Spec>, state: Vec<u8> },
    Forget { id: Id },
    Restore { space: Id, records: Vec<u8> },
}

#[derive(Arbitrary, Debug)]
enum History {
    Keep {
        id: Id,
        label: Option<String>,
        cause: Option<String>,
    },
    Label {
        id: Id,
        rev: i64,
        label: Option<String>,
    },
    Shared {
        space: Id,
        doc: Id,
        file: Id,
        record: Vec<u8>,
    },
    Reconcile {
        space: Id,
        doc: Id,
    },
}

#[derive(Arbitrary, Debug)]
enum Op {
    Change(Change),
    History(History),
    Search {
        space: Id,
        query: String,
        parent: Option<Id>,
    },
    Files {
        space: Id,
        doc: Id,
        file: Id,
    },
}

fn opened() -> Store {
    Store::open(Path::new(IN_MEMORY), &KEY).expect("an in-memory notebook must open")
}

fn notes_of(specs: &[Spec]) -> Vec<Note> {
    specs.iter().take(MAX_NOTES).map(Spec::note).collect()
}

fn merge(store: &mut Store, specs: &[Spec], state: &[u8]) {
    for note in notes_of(specs) {
        let Ok(mut incoming) = store.incoming(note.id) else {
            continue;
        };

        if incoming.add(note).is_ok() {
            let _ = store.merge_all(incoming, CHECKPOINT, state);
        }
    }
}

fn search(store: &Store, space: Uuid, query: &str, parent: Option<Uuid>) {
    let hits = store.search_content(space, query, parent);

    if query.len() > MAX_QUERY_BYTES {
        assert!(hits.is_err());

        return;
    }

    for hit in hits.expect("a bounded query must search") {
        let note = store
            .get(hit.doc)
            .expect("a hit must load")
            .expect("a hit must exist");

        assert_eq!(note.space, space);
        assert!(!note.archived);
    }
}

fn restore(store: &mut Store, space: Uuid, bytes: &[u8]) {
    let Ok((records, [])) = postcard::take_from_bytes::<Vec<Record>>(bytes) else {
        return;
    };

    if store.begin_restore(space).is_err() {
        return;
    }

    let restored = store
        .restore_records(space, records)
        .and_then(|()| store.finish_restore(space));

    if restored.is_err() {
        store
            .abandon_restore(space)
            .expect("an unfinished restore must be abandoned");
        assert!(store.ids(space).expect("the space must list").is_empty());
    }
}

fn apply_change(store: &mut Store, change: &Change) {
    match change {
        Change::Save { notes, remote } => {
            let _ = store.save(&notes_of(notes), *remote);
        }
        Change::Merge { notes, state } => merge(store, notes, state),
        Change::Forget { id } => {
            let _ = store.forget(id.uuid());
        }
        Change::Restore { space, records } => restore(store, space.uuid(), records),
    }
}

fn apply_history(store: &mut Store, history: &History) {
    let _ = match history {
        History::Keep { id, label, cause } => store
            .keep_version(id.uuid(), label.as_deref(), cause.as_deref())
            .map(drop),
        History::Label { id, rev, label } => store.label_version(id.uuid(), *rev, label.as_deref()),
        History::Shared {
            space,
            doc,
            file,
            record,
        } => store
            .shared_version(space.uuid(), doc.uuid(), file.uuid(), record)
            .map(drop),
        History::Reconcile { space, doc } => {
            store.reconcile_shared(space.uuid(), doc.uuid()).map(drop)
        }
    };
}

fn apply(store: &mut Store, op: &Op) {
    match op {
        Op::Change(change) => apply_change(store, change),
        Op::History(history) => apply_history(store, history),
        Op::Search {
            space,
            query,
            parent,
        } => search(store, space.uuid(), query, parent.map(Id::uuid)),
        Op::Files { space, doc, file } => {
            let _ = store.file_parts(space.uuid(), doc.uuid(), file.uuid());
            let _ = store.blob_listing(space.uuid(), doc.uuid(), file.uuid());
        }
    }
}

fn backed_up(store: &Store, space: Uuid) -> Vec<Vec<Record>> {
    let order = store
        .backup_order(space)
        .expect("a backup must list its notes");

    order
        .into_iter()
        .map(|id| {
            store
                .backup_bundle(space, id)
                .expect("a stored note must back up")
                .records
        })
        .collect()
}

fn check_backup(store: &Store, space: Uuid) {
    let mut copy = opened();

    copy.begin_restore(space)
        .expect("an empty notebook must accept a restore");

    for records in backed_up(store, space) {
        copy.restore_records(space, records)
            .expect("a backup must restore");
    }

    copy.finish_restore(space)
        .expect("a full backup must finish");

    for id in store.ids(space).expect("the space must list") {
        let original = store.get(id).expect("a note must load");

        assert_eq!(copy.get(id).expect("a restored note must load"), original);
    }
}

fuzz_target!(|ops: Vec<Op>| {
    let mut store = opened();

    for op in ops.iter().take(MAX_OPS) {
        apply(&mut store, op);
    }

    for (space, _) in store.spaces().expect("the notebook must list its spaces") {
        check_backup(&store, space);
    }
});
