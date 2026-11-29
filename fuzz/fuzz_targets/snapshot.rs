#![no_main]
use libfuzzer_sys::fuzz_target;
use yrs::{Doc, Map, ReadTxn, StateVector, Transact, Update, Xml, XmlFragment, types::ToJson};

const MAX_UPDATE: usize = 65536;
const MAPS: [&str; 5] = ["meta", "properties", "files", "pages", "versions"];
const BLOCKS: &str = "blocks";
const FILE_URL: &str = "url";

fn full_state(doc: &Doc) -> Vec<u8> {
    doc.transact()
        .encode_state_as_update_v1(&StateVector::default())
}

fn read_like_the_store(doc: &Doc) {
    let maps: Vec<_> = MAPS
        .iter()
        .map(|name| doc.get_or_insert_map(*name))
        .collect();
    let blocks = doc.get_or_insert_xml_fragment(BLOCKS);
    let txn = doc.transact();

    for map in &maps {
        let mut json = String::new();

        map.to_json(&txn).to_json(&mut json);
        map.iter(&txn).for_each(drop);
    }

    for element in blocks
        .successors(&txn)
        .filter_map(|node| node.into_xml_element())
    {
        element.get_attribute(&txn, FILE_URL);
    }
}

fn restored(state: &[u8]) -> Doc {
    let update = Update::decode_complete_v1(state).expect("an encoded state must decode");
    let doc = Doc::new();

    doc.transact_mut()
        .apply_update(update)
        .expect("an encoded state must apply");

    doc
}

fn check_round_trip(doc: &Doc) {
    let copy = restored(&full_state(doc));
    let again = restored(&full_state(&copy));
    let state = doc.transact().state_vector();

    assert_eq!(copy.transact().state_vector(), state);
    assert_eq!(again.transact().state_vector(), state);
}

fuzz_target!(|data: &[u8]| {
    if data.len() >= MAX_UPDATE {
        return;
    }

    let Ok(update) = Update::decode_complete_v1(data) else {
        return;
    };

    let doc = Doc::new();

    if doc.transact_mut().apply_update(update).is_ok() {
        check_round_trip(&doc);
        read_like_the_store(&doc);
    }
});
