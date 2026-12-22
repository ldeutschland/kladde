use kladde_store::DriveEntry;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use uuid::Uuid;

pub const PAGE: usize = 500;
const MAX_DEPTH: usize = 64;
const MAX_REMEMBERED_REMOVALS: usize = 20_000;
const UNNAMED: &str = "Unbenannt";
const RESERVED: [&str; 2] = [".", ".."];

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Item {
    pub id: Uuid,
    pub parent: Option<Uuid>,
    pub name: String,
    pub folder: bool,
    pub size: u64,
    pub modified: i64,
    pub revision: Option<Uuid>,
    pub kept: bool,
    pub uploaded: bool,
    pub trashed: bool,
}

#[derive(Default)]
pub struct Marks {
    pub pins: BTreeSet<Uuid>,
    pub unsent: BTreeSet<Uuid>,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Changes {
    pub updated: Vec<Item>,
    pub deleted: Vec<Uuid>,
    pub anchor: String,
    pub more: bool,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Listed {
    pub items: Vec<Item>,
    pub next: Option<Uuid>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Expired;

pub struct Journal {
    epoch: Uuid,
    seq: u64,
    floor: u64,
    items: HashMap<Uuid, (Item, u64)>,
    removed: BTreeMap<u64, Uuid>,
    read: bool,
}

enum Step {
    Updated(Item),
    Deleted(Uuid),
}

pub fn shown_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .filter(|c| !c.is_control())
        .map(|c| if c == '/' { '-' } else { c })
        .collect();
    let trimmed = cleaned.trim();

    if trimmed.is_empty() {
        return UNNAMED.into();
    }

    if RESERVED.contains(&trimmed) {
        return format!("{UNNAMED} {trimmed}");
    }

    trimmed.into()
}

fn reaches_root(folders: &HashMap<Uuid, Option<Uuid>>, start: Uuid) -> bool {
    let mut seen = HashSet::new();
    let mut at = Some(start);

    while let Some(id) = at {
        if !seen.insert(id) || seen.len() > MAX_DEPTH {
            return false;
        }

        at = folders.get(&id).copied().flatten();
    }

    true
}

fn live_folders(entries: &[DriveEntry]) -> HashMap<Uuid, Option<Uuid>> {
    let ids: HashSet<Uuid> = entries
        .iter()
        .filter(|entry| entry.folder)
        .map(|entry| entry.id)
        .collect();

    entries
        .iter()
        .filter(|entry| entry.folder)
        .map(|entry| (entry.id, entry.parent.filter(|parent| ids.contains(parent))))
        .collect()
}

fn rooted_folders(entries: &[DriveEntry]) -> HashMap<Uuid, Option<Uuid>> {
    let listed = live_folders(entries);

    listed
        .iter()
        .map(|(id, parent)| (*id, parent.filter(|_| reaches_root(&listed, *id))))
        .collect()
}

fn parent_of(entry: &DriveEntry, folders: &HashMap<Uuid, Option<Uuid>>) -> Option<Uuid> {
    if entry.folder {
        return folders.get(&entry.id).copied().flatten();
    }

    entry.parent.filter(|parent| folders.contains_key(parent))
}

fn is_kept(folders: &HashMap<Uuid, Option<Uuid>>, pins: &BTreeSet<Uuid>, start: Uuid) -> bool {
    let mut at = Some(start);
    let mut steps = 0;

    while let Some(id) = at.filter(|_| steps <= MAX_DEPTH) {
        if pins.contains(&id) {
            return true;
        }

        steps += 1;
        at = folders.get(&id).copied().flatten();
    }

    false
}

fn item_of(entry: DriveEntry, parent: Option<Uuid>, kept: bool, marks: &Marks) -> Item {
    Item {
        parent,
        kept,
        id: entry.id,
        name: shown_name(&entry.name),
        folder: entry.folder,
        size: entry.size,
        modified: entry.modified,
        revision: entry.revision,
        uploaded: entry.folder || !marks.unsent.contains(&entry.id),
        trashed: false,
    }
}

pub fn placed(entries: Vec<DriveEntry>, marks: &Marks) -> Vec<Item> {
    let folders = rooted_folders(&entries);

    entries
        .into_iter()
        .map(|entry| {
            let parent = parent_of(&entry, &folders);
            let pinned_above = parent.is_some_and(|above| is_kept(&folders, &marks.pins, above));
            let kept = marks.pins.contains(&entry.id) || pinned_above;

            item_of(entry, parent, kept, marks)
        })
        .collect()
}

pub fn placed_in_trash(entries: Vec<DriveEntry>, marks: &Marks) -> Vec<Item> {
    let folders = rooted_folders(&entries);

    entries
        .into_iter()
        .map(|entry| {
            let parent = parent_of(&entry, &folders);

            Item {
                trashed: true,
                ..item_of(entry, parent, false, marks)
            }
        })
        .collect()
}

impl Default for Journal {
    fn default() -> Self {
        Self {
            epoch: Uuid::new_v4(),
            seq: 0,
            floor: 0,
            items: HashMap::new(),
            removed: BTreeMap::new(),
            read: false,
        }
    }
}

impl Journal {
    pub fn anchor(&self) -> String {
        format!("{}:{}", self.epoch, self.seq)
    }

    pub fn is_read(&self) -> bool {
        self.read
    }

    pub fn item(&self, id: Uuid) -> Option<&Item> {
        self.items.get(&id).map(|(item, _)| item)
    }

    pub fn is_folder(&self, place: Option<Uuid>) -> bool {
        place.is_none_or(|id| {
            self.item(id)
                .is_some_and(|item| item.folder && !item.trashed)
        })
    }

    pub fn child_named(&self, parent: Option<Uuid>, name: &str, folder: bool) -> Option<&Item> {
        let wanted = name.to_lowercase();

        self.items
            .values()
            .map(|(item, _)| item)
            .filter(|item| item.parent == parent && item.folder == folder && !item.trashed)
            .filter(|item| item.name.to_lowercase() == wanted)
            .min_by_key(|item| item.id)
    }

    pub fn absorb(&mut self, items: Vec<Item>) -> bool {
        let before = self.seq;
        let current: HashSet<Uuid> = items.iter().map(|item| item.id).collect();
        let gone: Vec<Uuid> = self
            .items
            .keys()
            .filter(|id| !current.contains(id))
            .copied()
            .collect();

        for item in items {
            self.keep(item);
        }

        for id in gone {
            self.forget(id);
        }

        self.trim();
        self.read = true;

        self.seq != before
    }

    fn keep(&mut self, item: Item) {
        if self.item(item.id) == Some(&item) {
            return;
        }

        self.seq += 1;
        self.items.insert(item.id, (item, self.seq));
    }

    fn forget(&mut self, id: Uuid) {
        self.seq += 1;
        self.items.remove(&id);
        self.removed.insert(self.seq, id);
    }

    fn trim(&mut self) {
        while self.removed.len() > MAX_REMEMBERED_REMOVALS {
            if let Some((seq, _)) = self.removed.pop_first() {
                self.floor = seq;
            }
        }
    }

    fn page(mut items: Vec<Item>, after: Option<Uuid>) -> Listed {
        items.retain(|item| after.is_none_or(|last| item.id > last));
        items.sort_by_key(|item| item.id);
        let more = items.len() > PAGE;

        items.truncate(PAGE);

        Listed {
            next: items.last().filter(|_| more).map(|item| item.id),
            items,
        }
    }

    pub fn children(&self, parent: Option<Uuid>, after: Option<Uuid>) -> Listed {
        self.listed(after, |item| {
            item.parent == parent && (parent.is_some() || !item.trashed)
        })
    }

    pub fn trash(&self, after: Option<Uuid>) -> Listed {
        self.listed(after, |item| item.trashed && item.parent.is_none())
    }

    fn listed(&self, after: Option<Uuid>, wanted: impl Fn(&Item) -> bool) -> Listed {
        let found = self
            .items
            .values()
            .map(|(item, _)| item)
            .filter(|item| wanted(item))
            .cloned()
            .collect();

        Self::page(found, after)
    }

    pub fn everything(&self, after: Option<Uuid>) -> Listed {
        Self::page(
            self.items.values().map(|(item, _)| item.clone()).collect(),
            after,
        )
    }

    fn seq_of(&self, anchor: &str) -> Result<u64, Expired> {
        let (epoch, seq) = anchor.split_once(':').ok_or(Expired)?;
        let seq: u64 = seq.parse().map_err(|_| Expired)?;
        let known = epoch.parse::<Uuid>().ok() == Some(self.epoch);

        if !known || seq < self.floor || seq > self.seq {
            return Err(Expired);
        }

        Ok(seq)
    }

    fn steps_after(&self, seq: u64) -> Vec<(u64, Step)> {
        let updated = self
            .items
            .values()
            .filter(|(_, at)| *at > seq)
            .map(|(item, at)| (*at, Step::Updated(item.clone())));
        let deleted = self
            .removed
            .range(seq + 1..)
            .filter(|(_, id)| !self.items.contains_key(id))
            .map(|(at, id)| (*at, Step::Deleted(*id)));
        let mut steps: Vec<(u64, Step)> = updated.chain(deleted).collect();

        steps.sort_by_key(|(at, _)| *at);

        steps
    }

    pub fn changes(&self, anchor: &str) -> Result<Changes, Expired> {
        let mut steps = self.steps_after(self.seq_of(anchor)?);
        let more = steps.len() > PAGE;

        steps.truncate(PAGE);
        let reached = steps
            .last()
            .filter(|_| more)
            .map_or(self.seq, |(at, _)| *at);
        let mut changes = Changes {
            updated: Vec::new(),
            deleted: Vec::new(),
            anchor: format!("{}:{reached}", self.epoch),
            more,
        };

        for (_, step) in steps {
            match step {
                Step::Updated(item) => changes.updated.push(item),
                Step::Deleted(id) => changes.deleted.push(id),
            }
        }

        Ok(changes)
    }
}

#[cfg(test)]
mod tests;
