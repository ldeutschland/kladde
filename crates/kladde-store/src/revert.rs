use std::{collections::HashMap, sync::Arc};
use yrs::{
    Array, ArrayRef, Doc, In, Map, MapRef, ReadTxn, Text, Transact, TransactionMut, Xml,
    XmlElementPrelim, XmlFragment, XmlFragmentPrelim, XmlFragmentRef, XmlOut, XmlTextPrelim,
    types::{AsPrelim, Attrs, Delta, text::YChange, xml::XmlIn},
};

const EXACT_MAPS: [&str; 7] = [
    "meta",
    "properties",
    "schema",
    "views",
    "automations",
    "chat",
    "settings",
];
const ENTRY_MAPS: [&str; 3] = ["pages", "index", "templates"];
const ADDED_MAPS: [&str; 1] = ["files"];
const ROW_ORDER: &str = "row_order";
const BLOCKS: &str = "blocks";

#[derive(Clone, Copy, PartialEq)]
enum MapRule {
    Exact,
    Entries,
    Added,
}

#[derive(PartialEq)]
enum Node {
    Element {
        tag: Arc<str>,
        attributes: HashMap<Arc<str>, In>,
        children: Vec<Node>,
    },
    Text {
        attributes: HashMap<Arc<str>, In>,
        chunks: Vec<(In, Option<Box<Attrs>>)>,
    },
    Fragment(Vec<Node>),
}

struct Roots {
    maps: Vec<(MapRef, MapRef, MapRule)>,
    order: (ArrayRef, ArrayRef),
    blocks: (XmlFragmentRef, XmlFragmentRef),
}

pub(crate) fn revert(current: &Doc, earlier: &Doc) -> bool {
    let roots = roots(current, earlier);
    let before = current.transact().snapshot();
    let source = earlier.transact();
    let mut target = current.transact_mut();

    for (to, from, rule) in &roots.maps {
        restore_map(&mut target, to, &source, from, *rule);
    }

    restore_order(&mut target, &roots.order.0, &source, &roots.order.1);
    restore_blocks(&mut target, &roots.blocks.0, &source, &roots.blocks.1);
    drop(target);

    current.transact().snapshot() != before
}

fn roots(current: &Doc, earlier: &Doc) -> Roots {
    let ruled = [
        (&EXACT_MAPS[..], MapRule::Exact),
        (&ENTRY_MAPS[..], MapRule::Entries),
        (&ADDED_MAPS[..], MapRule::Added),
    ];
    let maps = ruled
        .into_iter()
        .flat_map(|(names, rule)| names.iter().map(move |name| (*name, rule)))
        .map(|(name, rule)| {
            let pair = (
                current.get_or_insert_map(name),
                earlier.get_or_insert_map(name),
            );

            (pair.0, pair.1, rule)
        })
        .collect();

    Roots {
        maps,
        order: (
            current.get_or_insert_array(ROW_ORDER),
            earlier.get_or_insert_array(ROW_ORDER),
        ),
        blocks: (
            current.get_or_insert_xml_fragment(BLOCKS),
            earlier.get_or_insert_xml_fragment(BLOCKS),
        ),
    }
}

fn restore_map(
    target: &mut TransactionMut,
    to: &MapRef,
    source: &impl ReadTxn,
    from: &MapRef,
    rule: MapRule,
) {
    if rule == MapRule::Exact {
        let stale: Vec<String> = to
            .keys(target)
            .filter(|key| from.get(source, key).is_none())
            .map(str::to_string)
            .collect();

        for key in stale {
            to.remove(target, &key);
        }
    }

    for (key, value) in from.iter(source) {
        let wanted = value.as_prelim(source);
        let present = to.get(target, key).map(|out| out.as_prelim(target));
        let keep = match rule {
            MapRule::Added => present.is_some(),
            _ => present.as_ref() == Some(&wanted),
        };

        if !keep {
            to.insert(target, key, wanted);
        }
    }
}

fn restore_order(
    target: &mut TransactionMut,
    to: &ArrayRef,
    source: &impl ReadTxn,
    from: &ArrayRef,
) {
    let present: Vec<In> = to.iter(target).map(|out| out.as_prelim(target)).collect();
    let mut wanted: Vec<In> = Vec::new();

    for item in from
        .iter(source)
        .map(|out| out.as_prelim(source))
        .chain(present.iter().cloned())
    {
        if !wanted.contains(&item) {
            wanted.push(item);
        }
    }

    if wanted == present {
        return;
    }

    let length = to.len(target);

    to.remove_range(target, 0, length);

    for item in wanted {
        to.push_back(target, item);
    }
}

fn restore_blocks(
    target: &mut TransactionMut,
    to: &XmlFragmentRef,
    source: &impl ReadTxn,
    from: &XmlFragmentRef,
) {
    let wanted = read_nodes(from, source);

    if read_nodes(to, target) == wanted {
        return;
    }

    let length = to.len(target);

    to.remove_range(target, 0, length);
    write_nodes(to, target, wanted);
}

fn read_nodes(parent: &impl XmlFragment, txn: &impl ReadTxn) -> Vec<Node> {
    parent
        .children(txn)
        .map(|child| read_node(child, txn))
        .collect()
}

fn read_node(child: XmlOut, txn: &impl ReadTxn) -> Node {
    match child {
        XmlOut::Element(element) => Node::Element {
            tag: element.tag().clone(),
            attributes: attributes_of(&element, txn),
            children: read_nodes(&element, txn),
        },
        XmlOut::Text(text) => Node::Text {
            attributes: attributes_of(&text, txn),
            chunks: text
                .diff(txn, YChange::identity)
                .into_iter()
                .map(|chunk| (chunk.insert.as_prelim(txn), chunk.attributes))
                .collect(),
        },
        XmlOut::Fragment(fragment) => Node::Fragment(read_nodes(&fragment, txn)),
    }
}

fn attributes_of(node: &impl Xml, txn: &impl ReadTxn) -> HashMap<Arc<str>, In> {
    node.attributes(txn)
        .map(|(key, value)| (Arc::from(key), value.as_prelim(txn)))
        .collect()
}

fn write_nodes(parent: &impl XmlFragment, txn: &mut TransactionMut, nodes: Vec<Node>) {
    for node in nodes {
        write_node(parent, txn, node);
    }
}

fn write_node(parent: &impl XmlFragment, txn: &mut TransactionMut, node: Node) {
    match node {
        Node::Element {
            tag,
            attributes,
            children,
        } => {
            let element = parent.push_back(txn, XmlElementPrelim::empty(tag));

            write_attributes(&element, txn, attributes);
            write_nodes(&element, txn, children);
        }
        Node::Text { attributes, chunks } => {
            let text = parent.push_back(txn, XmlTextPrelim::default());
            let delta = chunks
                .into_iter()
                .map(|(insert, format)| Delta::Inserted(insert, format));

            write_attributes(&text, txn, attributes);
            text.apply_delta(txn, delta);
        }
        Node::Fragment(children) => {
            let made = parent.push_back(txn, XmlIn::from(XmlFragmentPrelim::default()));

            if let Some(fragment) = made.into_xml_fragment() {
                write_nodes(&fragment, txn, children);
            }
        }
    }
}

fn write_attributes(node: &impl Xml, txn: &mut TransactionMut, attributes: HashMap<Arc<str>, In>) {
    for (key, value) in attributes {
        node.insert_attribute(txn, key, value);
    }
}
