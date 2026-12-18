#![no_main]
use kladde_fuzz::notes::Spec;
use kladde_store::{DRIVE, Incoming, NOTEBOOK, wire_form};
use libfuzzer_sys::fuzz_target;

const MAX_NOTES: usize = 8;
const EMPTY_PROPS: &str = "{}";

fuzz_target!(|specs: Vec<Spec>| {
    let mut incoming = Incoming::default();

    for note in specs.iter().take(MAX_NOTES).map(Spec::note) {
        let before = (incoming.is_empty(), incoming.root());
        let root = note.kind == NOTEBOOK || note.kind == DRIVE;
        let wire = wire_form(note.clone());

        assert!(wire.links.is_empty() && wire.props == EMPTY_PROPS);

        match incoming.add(note) {
            Ok(()) => assert_eq!(incoming.root().is_some(), root),
            Err(_) => assert_eq!((incoming.is_empty(), incoming.root()), before),
        }
    }
});
