#![no_main]
use kladde_fuzz::notes::Spec;
use kladde_store::{Incoming, wire_form};
use libfuzzer_sys::fuzz_target;

const MAX_NOTES: usize = 8;
const WORKSPACE: &str = "workspace";
const EMPTY_PROPS: &str = "{}";

fuzz_target!(|specs: Vec<Spec>| {
    let mut incoming = Incoming::default();

    for note in specs.iter().take(MAX_NOTES).map(Spec::note) {
        let before = (incoming.is_empty(), incoming.workspace_title());
        let workspace = note.kind == WORKSPACE;
        let wire = wire_form(note.clone());

        assert!(wire.links.is_empty() && wire.props == EMPTY_PROPS);

        match incoming.add(note) {
            Ok(()) => assert_eq!(incoming.workspace_title().is_some(), workspace),
            Err(_) => assert_eq!((incoming.is_empty(), incoming.workspace_title()), before),
        }
    }
});
