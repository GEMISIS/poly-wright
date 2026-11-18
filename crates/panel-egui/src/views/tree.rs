//! `view.tree`: items (or files) as a collapsible tree.
//!
//! Each item sits at a slash-separated path: the field the `path` prop
//! names, else the id half of its key (`file/src/main.rs` is at
//! `src/main.rs`). Folders fold and unfold, remembered in the view state;
//! a click on an item is reported when a pack picks from it (else its
//! items are plain rows), the selected ones are highlighted.

use std::collections::BTreeMap;

use egui::epaint::PathShape;
use egui::{Sense, Stroke, Ui, pos2, vec2};
use panel_spec::slice::{ModelSlice, SliceItem};
use serde_json::{Value, json};

use crate::fit;
use crate::states;
use crate::view::{ComponentState, Props, ViewComponent, ViewCx, ViewResponse};

/// A row's height.
pub const ROW: f32 = 26.0;
/// How far each level indents.
pub const INDENT: f32 = 16.0;
/// The tallest the tree gets before it scrolls.
pub const MAX_HEIGHT: f32 = 480.0;

/// `view.tree`.
pub struct Tree;

/// A node of the built tree: a folder, or an item.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Node {
    /// What it is called: its last path segment.
    pub name: String,
    /// The item at this node, if it is one.
    pub key: Option<String>,
    /// Its children by name.
    pub children: BTreeMap<String, Node>,
}

/// One visible row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    /// The path from the root, which names the fold.
    pub path: String,
    /// The node's name.
    pub name: String,
    /// Its item, if it is one.
    pub key: Option<String>,
    /// How deep it is.
    pub depth: usize,
    /// Whether it has children.
    pub folder: bool,
    /// Whether it is open.
    pub open: bool,
}

/// Where `item` sits in the tree. A field that gives no segment (empty, or
/// only slashes) counts as no field, so the item sits under its id.
pub fn path_of(item: &SliceItem, field: Option<&str>) -> String {
    field
        .and_then(|name| item.fields.get(name))
        .and_then(Value::as_str)
        .filter(|path| path.split('/').any(|segment| !segment.is_empty()))
        .map(str::to_owned)
        .unwrap_or_else(|| {
            item.key
                .split_once('/')
                .map_or(item.key.as_str(), |(_, id)| id)
                .to_owned()
        })
}

/// The tree of `items`.
pub fn build(items: &[SliceItem], field: Option<&str>) -> Node {
    let mut root = Node::default();
    for item in items {
        let path = path_of(item, field);
        let mut here = &mut root;
        for segment in path.split('/').filter(|segment| !segment.is_empty()) {
            here = here
                .children
                .entry(segment.to_owned())
                .or_insert_with(|| Node {
                    name: segment.to_owned(),
                    ..Node::default()
                });
        }
        here.key = Some(item.key.clone());
    }
    root
}

/// The visible rows: folders first, then items, each by name; a folder's
/// children only while it is open (`closed` lists the folded paths).
pub fn rows(root: &Node, closed: &[String]) -> Vec<Row> {
    let mut out = Vec::new();
    walk(root, "", 0, closed, &mut out);
    out
}

fn walk(node: &Node, prefix: &str, depth: usize, closed: &[String], out: &mut Vec<Row>) {
    let mut children: Vec<&Node> = node.children.values().collect();
    children.sort_by_key(|child| (child.children.is_empty(), child.name.to_lowercase()));
    for child in children {
        let path = if prefix.is_empty() {
            child.name.clone()
        } else {
            format!("{prefix}/{}", child.name)
        };
        let folder = !child.children.is_empty();
        let open = folder && !closed.contains(&path);
        out.push(Row {
            path: path.clone(),
            name: child.name.clone(),
            key: child.key.clone(),
            depth,
            folder,
            open,
        });
        if open {
            walk(child, &path, depth + 1, closed, out);
        }
    }
}

impl ViewComponent for Tree {
    fn id(&self) -> &'static str {
        "view.tree"
    }

    fn render(
        &self,
        ui: &mut Ui,
        cx: &ViewCx<'_>,
        slice: &ModelSlice,
        props: &Props<'_>,
        state: &mut ComponentState,
    ) -> ViewResponse {
        if states::stateful(ui, cx.theme, slice, cx.empty_hint) {
            return ViewResponse::default();
        }
        let items = match slice {
            ModelSlice::Collection { items } => super::with_extensions(items, props),
            ModelSlice::Item { item } | ModelSlice::Asset { item, .. } => vec![item.clone()],
            other => {
                states::unsupported(ui, cx.theme, self.id(), other);
                return ViewResponse::default();
            }
        };
        if items.is_empty() {
            states::empty(ui, cx.theme, cx.empty_hint);
            return ViewResponse::default();
        }
        let theme = cx.theme;
        let mut closed: Vec<String> = state
            .get("closed")
            .and_then(Value::as_array)
            .map(|paths| {
                paths
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        let list = rows(&build(&items, props.str("path")), &closed);
        let mut out = ViewResponse::default();
        let mut toggled = None;
        // Like a table's rows: filling its pane it runs to the bottom,
        // else it stops at its rows, at most [`MAX_HEIGHT`]. It grows: in
        // its pane it needs a few rows.
        let few = list.len().min(super::table::LEAST_ROWS) as f32 * ROW;
        crate::view::keep_least_height(ui, cx, few);
        let (most, least) = match cx.fill && ui.available_height().is_finite() {
            true => (
                ui.available_height().max(ROW),
                ui.available_height().max(ROW),
            ),
            false => (MAX_HEIGHT, (list.len() as f32 * ROW).min(MAX_HEIGHT)),
        };
        egui::ScrollArea::vertical()
            .id_salt(cx.id.with("rows"))
            .max_height(most)
            .min_scrolled_height(least)
            .auto_shrink([false, true])
            .show_rows(ui, ROW, list.len(), |ui, shown| {
                for at in shown {
                    let row = &list[at];
                    // A folder folds; an item is clicked only when a pack
                    // picks it (live run 9's file tree with no ctl.select
                    // lit up and did nothing).
                    let live = row.folder || cx.needs.pick;
                    let sense = if live { Sense::click() } else { Sense::hover() };
                    let (rect, response) =
                        ui.allocate_exact_size(vec2(ui.available_width(), ROW), sense);
                    let picked = row
                        .key
                        .as_ref()
                        .is_some_and(|key| cx.selected.contains(key));
                    if picked {
                        ui.painter()
                            .rect_filled(rect, 6.0, theme.accent.gamma_multiply(0.22));
                    } else if live && response.hovered() {
                        ui.painter().rect_filled(rect, 6.0, theme.raised_hover);
                    }
                    let left = rect.left() + 6.0 + INDENT * row.depth as f32;
                    if row.folder {
                        chevron(
                            ui,
                            pos2(left + 6.0, rect.center().y),
                            row.open,
                            theme.text_tertiary,
                        );
                    }
                    let text_left = left + INDENT;
                    let (galley, _) = fit::line(
                        ui,
                        &row.name,
                        theme.font(theme.body_size),
                        (rect.right() - text_left - 6.0).max(1.0),
                    );
                    let color = if row.folder && row.key.is_none() {
                        theme.text_secondary
                    } else {
                        theme.text
                    };
                    ui.painter().galley(
                        pos2(text_left, rect.center().y - galley.size().y / 2.0),
                        galley,
                        color,
                    );
                    let name = row.name.clone();
                    response.widget_info(move || {
                        egui::WidgetInfo::selected(egui::Role::TreeItem, true, picked, name.clone())
                    });
                    if response.clicked() {
                        if row.folder {
                            toggled = Some(row.clone());
                        }
                        if let Some(key) = &row.key {
                            out.clicked = Some(key.clone());
                        }
                    }
                    if live && response.hovered() {
                        out.hovered = row.key.clone();
                    }
                }
            });
        if let Some(row) = toggled {
            match closed.iter().position(|path| *path == row.path) {
                Some(at) => {
                    closed.remove(at);
                }
                None => closed.push(row.path),
            }
            state["closed"] = json!(closed);
        }
        out
    }
}

/// A chevron: right when closed, down when open.
fn chevron(ui: &Ui, center: egui::Pos2, open: bool, color: egui::Color32) {
    let points = if open {
        vec![
            center + vec2(-3.5, -1.5),
            center + vec2(0.0, 2.0),
            center + vec2(3.5, -1.5),
        ]
    } else {
        vec![
            center + vec2(-1.5, -3.5),
            center + vec2(2.0, 0.0),
            center + vec2(-1.5, 3.5),
        ]
    };
    ui.painter()
        .add(PathShape::line(points, Stroke::new(1.5, color)));
}

#[cfg(test)]
mod tests;
