//! A tree's items, read from tree+json or a files list into one flat
//! arena, and the rows that show for a set of open folders. Pure, so it is
//! tested without a window.

use std::collections::HashMap;

use pipeui_core::wellknown::{Change, Files, Tree, TreeItem};
use serde_json::{Value, json};

use super::icon::Glyph;

/// The id of the row a `root` prop adds.
pub(crate) const ROOT_ID: &str = "";

/// One item, a leaf or a folder.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Item {
    /// What selects it and keeps its fold: a path, for files.
    pub id: String,
    /// What its row says.
    pub label: String,
    /// Its icon, when the tree shows icons.
    pub glyph: Option<Glyph>,
    /// Quieter text after the label.
    pub detail: Option<String>,
    /// A short tag at the row's end.
    pub badge: Option<String>,
    /// What it opens: its `open`, or the file, for files.
    pub open: Option<Value>,
    /// Whether it starts open, when the data says.
    pub expanded: Option<bool>,
    /// Whether it is a folder, children or not.
    pub folder: bool,
    /// Its items, by index.
    pub children: Vec<usize>,
    /// Its folder, by index.
    pub parent: Option<usize>,
    /// How deep it is: 0 at the top.
    pub depth: usize,
}

impl Item {
    /// What its row shows.
    pub fn row(&self) -> super::row::Row<'_> {
        super::row::Row {
            label: &self.label,
            depth: self.depth,
            folder: self.folder,
            glyph: self.glyph,
            detail: self.detail.as_deref(),
            badge: self.badge.as_deref(),
        }
    }

    /// An item called `label` at `id`.
    fn new(id: &str, label: &str, folder: bool) -> Self {
        Self {
            id: id.to_owned(),
            label: label.to_owned(),
            glyph: None,
            detail: None,
            badge: None,
            open: None,
            expanded: None,
            folder,
            children: Vec::new(),
            parent: None,
            depth: 0,
        }
    }
}

/// Every item, the top level, and each id's item.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Forest {
    /// Every item, parents before their children.
    pub items: Vec<Item>,
    /// The top level, in order.
    pub top: Vec<usize>,
    /// Each id's item.
    index: HashMap<String, usize>,
    /// Whether rows keep room for an icon.
    pub icons: bool,
    /// Whether the top item is the row a `root` prop added.
    pub rooted: bool,
}

impl Forest {
    /// The item with `id`.
    pub fn find(&self, id: &str) -> Option<usize> {
        self.index.get(id).copied()
    }

    /// Add `item` under `parent` (the top level when `None`); `None` when
    /// its id is taken.
    fn add(&mut self, mut item: Item, parent: Option<usize>) -> Option<usize> {
        if self.index.contains_key(&item.id) {
            return None;
        }
        let at = self.items.len();
        item.parent = parent;
        item.depth = parent.map_or(0, |parent| self.items[parent].depth + 1);
        self.index.insert(item.id.clone(), at);
        self.items.push(item);
        match parent {
            Some(parent) => self.items[parent].children.push(at),
            None => self.top.push(at),
        }
        Some(at)
    }

    /// The folders `at` is in, nearest first.
    pub fn ancestors(&self, at: usize) -> Vec<usize> {
        let mut out = Vec::new();
        let mut next = self.items[at].parent;
        while let Some(parent) = next {
            out.push(parent);
            next = self.items[parent].parent;
        }
        out
    }

    /// Whether folder `at` starts open: as its data says; the root row
    /// always; any other when the `expand` levels that show at first reach
    /// its items (a top-level folder's at 2 or more).
    pub fn starts_open(&self, at: usize, expand: usize) -> bool {
        let item = &self.items[at];
        let level = item.depth.saturating_sub(usize::from(self.rooted));
        match (item.expanded, self.rooted && at == 0) {
            (Some(open), _) => open,
            (None, true) => true,
            (None, false) => level + 1 < expand,
        }
    }

    /// The same items under one folder row called `label`, open at first.
    pub fn rooted(self, label: &str) -> Self {
        let mut out = Self {
            icons: self.icons,
            rooted: true,
            ..Self::default()
        };
        let mut root = Item::new(ROOT_ID, label, true);
        root.glyph = self.icons.then_some(Glyph::Folder);
        out.add(root, None);
        let mut stack: Vec<(usize, usize)> = self.top.iter().rev().map(|at| (*at, 0)).collect();
        while let Some((at, parent)) = stack.pop() {
            let item = Item {
                children: Vec::new(),
                ..self.items[at].clone()
            };
            if let Some(added) = out.add(item, Some(parent)) {
                let children = self.items[at].children.iter().rev();
                stack.extend(children.map(|child| (*child, added)));
            }
        }
        out
    }
}

/// The rows that show: each item in order, a folder's items after it while
/// `open` says it is open.
pub(crate) fn rows(forest: &Forest, open: &dyn Fn(usize) -> bool) -> Vec<usize> {
    let mut out = Vec::new();
    let mut stack: Vec<usize> = forest.top.iter().rev().copied().collect();
    while let Some(at) = stack.pop() {
        out.push(at);
        let item = &forest.items[at];
        if item.folder && open(at) {
            stack.extend(item.children.iter().rev());
        }
    }
    out
}

/// The items in `value`: a files list (`{"files": [...]}`) or tree+json.
pub(crate) fn read(value: &Value) -> Result<Forest, String> {
    match value.get("files") {
        Some(_) => serde_json::from_value::<Files>(value.clone())
            .map(|files| from_files(&files))
            .map_err(|error| error.to_string()),
        None => serde_json::from_value::<Tree>(value.clone())
            .map(|tree| from_tree(&tree))
            .map_err(|error| error.to_string()),
    }
}

/// A forest from tree+json, in its order; an item whose id is taken is
/// left out with its children.
pub(crate) fn from_tree(tree: &Tree) -> Forest {
    let mut forest = Forest::default();
    let mut stack: Vec<(&TreeItem, Option<usize>)> =
        tree.items.iter().rev().map(|item| (item, None)).collect();
    while let Some((data, parent)) = stack.pop() {
        let mut item = Item::new(&data.id, &data.label, data.children.is_some());
        item.glyph = data.icon.as_deref().and_then(Glyph::named);
        forest.icons |= item.glyph.is_some();
        item.detail.clone_from(&data.detail);
        item.badge.clone_from(&data.badge);
        item.open.clone_from(&data.open);
        item.expanded = data.expanded;
        if let Some(at) = forest.add(item, parent) {
            let children = data.children.iter().flatten().rev();
            stack.extend(children.map(|child| (child, Some(at))));
        }
    }
    forest
}

/// A forest from a files list: a folder for each directory in the paths,
/// each folder's folders first, then its files, by name ignoring case.
/// Removed files are left out.
pub(crate) fn from_files(files: &Files) -> Forest {
    let mut forest = Forest {
        icons: true,
        ..Forest::default()
    };
    for file in &files.files {
        if file.change == Some(Change::Removed) {
            continue;
        }
        let mut parent = None;
        let mut id = String::new();
        let parts: Vec<&str> = file
            .path
            .split('/')
            .filter(|part| !part.is_empty())
            .collect();
        for (index, part) in parts.iter().enumerate() {
            if index > 0 {
                id.push('/');
            }
            id.push_str(part);
            let last = index + 1 == parts.len();
            parent = match forest.find(&id) {
                Some(have) => Some(have),
                None => {
                    let mut item = Item::new(&id, part, !last);
                    item.glyph = Some(match last {
                        true => Glyph::for_path(part),
                        false => Glyph::Folder,
                    });
                    item.open = last.then(|| json!({"target": "file", "path": id}));
                    forest.add(item, parent)
                }
            };
        }
    }
    sort(&mut forest);
    forest
}

/// Each folder's items, and the top level: folders first, then by name
/// ignoring case, then by name.
fn sort(forest: &mut Forest) {
    let keys: Vec<(bool, String)> = forest
        .items
        .iter()
        .map(|item| (!item.folder, item.label.to_lowercase()))
        .collect();
    let order = |list: &mut Vec<usize>, items: &[Item]| {
        list.sort_by(|a, b| (&keys[*a], &items[*a].label).cmp(&(&keys[*b], &items[*b].label)));
    };
    let mut top = std::mem::take(&mut forest.top);
    order(&mut top, &forest.items);
    forest.top = top;
    for at in 0..forest.items.len() {
        let mut children = std::mem::take(&mut forest.items[at].children);
        order(&mut children, &forest.items);
        forest.items[at].children = children;
    }
}
