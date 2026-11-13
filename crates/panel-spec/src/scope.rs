//! Where each of a panel's header entries sits: above the tab strip for
//! the whole panel, or under the strip of the tabs that show what its
//! buttons work on. Worked out once from the spec and the layout, for the
//! renderer to draw by and the checks to judge by.
//!
//! An entry is tab-scoped when its buttons work on selections (`item:
//! $hero`, `select: hero`) that only views in tabs show. It sits under
//! the strip of the tabs that show them: starting at each outermost tab
//! node with a tab holding such a view, it steps down into an inner tab
//! node while every such view is inside one tab of the node, one inner
//! node holds them all, and some tab of that inner node shows none of them
//! (a strip that tells the tabs apart). An agent's status
//! (`view.agent_status` on `agent/<id>`) goes with that agent's buttons:
//! tab-scoped when they all are, under all of their strips. Every other
//! entry is panel-wide, including one a view with no slot shows (that view
//! is drawn under the layout, on every tab).

use crate::binding::{ItemRef, Source};
use crate::spec::{ComponentInstance, Layout, PanelSpec, Tab};

/// The component id of an agent's status.
pub const STATUS: &str = "view.agent_status";

/// One tab node an entry sits under, and the tabs it sits on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TabHome {
    /// The tab node's path in the layout, as the renderer names its
    /// nodes: `root`, then `/a` and `/b` in a split, `/<n>` in a grid's
    /// cell and `/tab<n>` in a tab.
    pub path: String,
    /// The indexes of the tabs it sits on.
    pub tabs: Vec<usize>,
}

/// Where a header entry is drawn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HeaderScope {
    /// Above the tab strip, the same on every tab.
    Wide,
    /// Under the strip of each of these tab nodes, on its tabs.
    Tabs(Vec<TabHome>),
}

impl HeaderScope {
    /// Whether an entry with this scope and one with `other` are on
    /// screen together at some time: a panel-wide one always is, and tabbed
    /// ones are unless they share a tab node and no tab of it.
    pub fn shows_with(&self, other: &HeaderScope) -> bool {
        let (Self::Tabs(one), Self::Tabs(other)) = (self, other) else {
            return true;
        };
        one.iter().any(|a| {
            other
                .iter()
                .any(|b| a.path != b.path || a.tabs.iter().any(|tab| b.tabs.contains(tab)))
        })
    }
}

/// Each header entry's scope, in the header's order, for `layout` (the
/// spec's layout with its templates expanded; `None` when it does not
/// expand, which leaves every entry panel-wide).
pub fn header_scopes(spec: &PanelSpec, layout: Option<&Layout>) -> Vec<HeaderScope> {
    let Some(layout) = layout else {
        return vec![HeaderScope::Wide; spec.header.len()];
    };
    let own: Vec<Option<Vec<TabHome>>> = spec
        .header
        .iter()
        .map(|entry| homes_of(spec, layout, entry))
        .collect();
    spec.header
        .iter()
        .enumerate()
        .map(|(at, entry)| {
            let homes = match status_of(entry) {
                None => own[at].clone(),
                Some(agent) => status_homes(spec, &own, agent),
            };
            homes.map_or(HeaderScope::Wide, HeaderScope::Tabs)
        })
        .collect()
}

/// The tab nodes `entry`'s buttons sit under, when views in tabs alone
/// show what they work on.
fn homes_of(spec: &PanelSpec, layout: &Layout, entry: &ComponentInstance) -> Option<Vec<TabHome>> {
    let targets = entry.button_targets();
    let mut showing: Vec<&str> = Vec::new();
    for view in &spec.components {
        if targets.iter().any(|name| view.shows_selection(name)) {
            // A view with no slot is drawn under the layout, on every tab.
            showing.push(view.slot.as_deref()?);
        }
    }
    if showing.is_empty() {
        return None;
    }
    let mut roots = Vec::new();
    tab_nodes(layout, "root", &mut roots);
    let mut homes = Vec::new();
    let mut covered: Vec<&str> = Vec::new();
    for root in roots {
        let mine: Vec<&str> = showing
            .iter()
            .copied()
            .filter(|slot| {
                root.tabs
                    .iter()
                    .any(|tab| tab.content.slots().contains(slot))
            })
            .collect();
        if !mine.is_empty() {
            covered.extend(&mine);
            homes.push(home_of(root, &mine));
        }
    }
    showing
        .iter()
        .all(|slot| covered.contains(slot))
        .then_some(homes)
}

/// The tab nodes of the agent `agent`'s buttons, merged, when every one
/// of its buttons is tab-scoped and it has some.
fn status_homes(
    spec: &PanelSpec,
    own: &[Option<Vec<TabHome>>],
    agent: &str,
) -> Option<Vec<TabHome>> {
    let buttons: Vec<&Option<Vec<TabHome>>> = spec
        .header
        .iter()
        .zip(own)
        .filter(|(entry, _)| invokes(entry, agent))
        .map(|(_, homes)| homes)
        .collect();
    if buttons.is_empty() || buttons.iter().any(|homes| homes.is_none()) {
        return None;
    }
    let mut merged: Vec<TabHome> = Vec::new();
    for home in buttons.into_iter().flatten().flatten() {
        match merged.iter_mut().find(|known| known.path == home.path) {
            Some(known) => {
                known.tabs.extend(&home.tabs);
                known.tabs.sort_unstable();
                known.tabs.dedup();
            }
            None => merged.push(home.clone()),
        }
    }
    Some(merged)
}

/// A tab node: where it is, and its tabs.
struct Node<'l> {
    path: String,
    tabs: &'l [Tab],
}

/// The tab nodes under `layout` (at `path`) reached through splits and
/// grids alone: the first strips met on the way down.
fn tab_nodes<'l>(layout: &'l Layout, path: &str, out: &mut Vec<Node<'l>>) {
    match layout {
        Layout::Split(split) => {
            tab_nodes(&split.a, &format!("{path}/a"), out);
            tab_nodes(&split.b, &format!("{path}/b"), out);
        }
        Layout::Grid(grid) => {
            for (at, cell) in grid.cells.iter().enumerate() {
                tab_nodes(cell, &format!("{path}/{at}"), out);
            }
        }
        Layout::Tabs(tabs) => out.push(Node {
            path: path.to_owned(),
            tabs,
        }),
        Layout::Single(_) | Layout::Template { .. } => {}
    }
}

/// The indexes of the tabs of `node` holding one of `slots`.
fn holding(node: &Node<'_>, slots: &[&str]) -> Vec<usize> {
    let held = |tab: &Tab| tab.content.slots().iter().any(|slot| slots.contains(slot));
    (0..node.tabs.len())
        .filter(|at| held(&node.tabs[*at]))
        .collect()
}

/// Where `slots` (the views showing an entry's selections inside `node`)
/// put the entry: `node`, or an inner node when that tells the tabs apart.
fn home_of(node: Node<'_>, slots: &[&str]) -> TabHome {
    let mut node = node;
    loop {
        let tabs = holding(&node, slots);
        let inner = match tabs.as_slice() {
            [only] => {
                let content = &node.tabs[*only].content;
                let mut inner = Vec::new();
                tab_nodes(content, &format!("{}/tab{only}", node.path), &mut inner);
                inner.into_iter().find(|inner| {
                    let among = holding(inner, slots);
                    let all = slots
                        .iter()
                        .all(|slot| inner.tabs.iter().any(|t| t.content.slots().contains(slot)));
                    all && among.len() < inner.tabs.len()
                })
            }
            _ => None,
        };
        match inner {
            Some(inner) => node = inner,
            None => {
                return TabHome {
                    path: node.path,
                    tabs,
                };
            }
        }
    }
}

/// The agent a header entry shows the status of (`view.agent_status`
/// bound to `agent/<id>`), by id.
fn status_of(entry: &ComponentInstance) -> Option<&str> {
    if entry.component.as_deref() != Some(STATUS) {
        return None;
    }
    match entry.bind.as_ref().map(|bind| &bind.source) {
        Some(Source::Item(ItemRef::Key(key))) => key.strip_prefix("agent/"),
        _ => None,
    }
}

/// Whether a header entry has a button that starts the agent `agent`.
fn invokes(entry: &ComponentInstance, agent: &str) -> bool {
    entry
        .controllers
        .iter()
        .any(|pack| pack.started_agent() == Some(agent))
}

#[cfg(test)]
mod tests;
