//! The graph model, `application/vnd.pipeui.graph+json`: nodes, edges and
//! groups as data, read from JSON with errors that point at the problem,
//! or from a Mermaid flowchart.
//!
//! Every field but a node's `id` and `label` and an edge's `from` and `to`
//! may be left out. [`Graph::from_value`] checks what serde can't: ids are
//! unique, edges and nodes name things that exist, groups don't nest in a
//! loop and the limits hold. It also gives each edge without an `id` one
//! of its own, `from->to#n`, where `n` counts the edges between those two
//! nodes from 1.

mod mermaid;
mod place;

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{Direction, MAX_EDGES, MAX_NODES, MAX_SUBGRAPHS};

pub use place::{GraphMeasure, layout_graph};

/// The media type of a graph.
pub const GRAPH: &str = "application/vnd.pipeui.graph+json";

/// A graph: what [`GRAPH`] holds.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Graph {
    /// Which way it flows: `TD` (or `TB`), `BT`, `LR` or `RL`. Top down
    /// when left out.
    #[serde(default)]
    pub direction: Direction,
    /// Its nodes, in order.
    #[serde(default)]
    pub nodes: Vec<GraphNode>,
    /// Its edges, in order.
    #[serde(default)]
    pub edges: Vec<GraphEdge>,
    /// Its groups, in order. A group is drawn as a frame around its nodes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<GraphGroup>,
}

/// One node.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GraphNode {
    /// Its id, unique among the nodes.
    pub id: String,
    /// Its title.
    pub label: String,
    /// More about it, drawn under the title in monospace.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// The group it is in, by id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    /// Its outline.
    #[serde(default, skip_serializing_if = "is_default")]
    pub shape: NodeShape,
    /// Its colors.
    #[serde(default, skip_serializing_if = "is_default")]
    pub style: NodeStyle,
    /// Where its box's top left corner goes, so the layout leaves it there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<Position>,
    /// Anything the panel keeps with it, passed on untouched.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
    /// What its menu offers, besides "Open".
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub actions: Vec<NodeAction>,
    /// What "Open" opens: an `open+json` payload, checked by the engine.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open: Option<Value>,
    /// Whether it stays where it is: it can't be moved or renamed.
    #[serde(default, skip_serializing_if = "is_default")]
    pub locked: bool,
    /// Whether it may be deleted. True when left out.
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub deletable: bool,
}

/// A node's outline.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NodeShape {
    /// A box.
    #[default]
    Rect,
    /// A rounded box.
    Round,
    /// A pill.
    Stadium,
    /// A circle.
    Circle,
    /// A decision.
    Diamond,
    /// A hexagon.
    Hexagon,
    /// A database.
    Cylinder,
    /// A box with a rail down each side.
    Subroutine,
}

/// A node's colors, as CSS colors, such as `#f66` or `teal`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeStyle {
    /// Its fill.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<String>,
    /// Its border.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stroke: Option<String>,
}

/// A point, in points from the graph's top left.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Position {
    /// Rightward.
    pub x: f32,
    /// Downward.
    pub y: f32,
}

/// One item of a node's menu.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeAction {
    /// What the `action` event says was chosen.
    pub id: String,
    /// What the menu shows.
    pub label: String,
}

/// One edge.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GraphEdge {
    /// Its id, unique among the edges: `from->to#n` when left out.
    #[serde(default)]
    pub id: String,
    /// The node it starts at, by id.
    pub from: String,
    /// The node it ends at, by id.
    pub to: String,
    /// Its label.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// How it is drawn.
    #[serde(default, skip_serializing_if = "is_default")]
    pub style: EdgeStyle,
    /// Anything the panel keeps with it, passed on untouched.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
    /// Whether it may be deleted. True when left out.
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub deletable: bool,
}

/// How an edge is drawn.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EdgeStyle {
    /// Its line.
    #[serde(default, skip_serializing_if = "is_default")]
    pub line: EdgeLine,
    /// Where its arrowheads are.
    #[serde(default, skip_serializing_if = "is_default")]
    pub arrows: EdgeArrows,
}

/// An edge's line.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EdgeLine {
    /// A solid line.
    #[default]
    Solid,
    /// Dashes.
    Dashed,
    /// Dots.
    Dotted,
    /// A thick solid line.
    Thick,
}

/// Where an edge's arrowheads are.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EdgeArrows {
    /// None.
    None,
    /// At its end.
    #[default]
    End,
    /// At its start.
    Start,
    /// At both ends.
    Both,
}

/// One group.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GraphGroup {
    /// Its id, unique among the groups.
    pub id: String,
    /// Its title: the id when left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// The group it is nested in, by id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
}

impl Default for GraphNode {
    /// A node with no id or label, and what is true when left out.
    fn default() -> Self {
        Self {
            id: String::new(),
            label: String::new(),
            text: None,
            group: None,
            shape: NodeShape::default(),
            style: NodeStyle::default(),
            position: None,
            data: None,
            actions: Vec::new(),
            open: None,
            locked: false,
            deletable: true,
        }
    }
}

impl Default for GraphEdge {
    /// An edge with no ends, and what is true when left out.
    fn default() -> Self {
        Self {
            id: String::new(),
            from: String::new(),
            to: String::new(),
            label: None,
            style: EdgeStyle::default(),
            data: None,
            deletable: true,
        }
    }
}

impl GraphGroup {
    /// Its title: its label, or its id.
    pub fn title(&self) -> &str {
        self.label.as_deref().unwrap_or(&self.id)
    }
}

/// Why some JSON isn't a graph.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphError {
    /// Where, as a JSON Pointer such as `/edges/2/to`; empty for the whole
    /// document or a syntax error, whose message says where.
    pub pointer: String,
    /// What is wrong, and what would be right.
    pub message: String,
}

impl std::fmt::Display for GraphError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.pointer.as_str() {
            "" => f.write_str(&self.message),
            pointer => write!(f, "at {pointer}: {}", self.message),
        }
    }
}

impl std::error::Error for GraphError {}

impl GraphError {
    /// The error at `pointer`.
    fn at(pointer: String, message: String) -> Self {
        Self { pointer, message }
    }
}

impl Graph {
    /// Read and check a graph from JSON text.
    pub fn from_json(text: &str) -> Result<Self, GraphError> {
        let value = serde_json::from_str(text)
            .map_err(|e| GraphError::at(String::new(), format!("This isn't JSON: {e}.")))?;
        Self::from_value(value)
    }

    /// Read and check a graph from a JSON value, giving every edge an id.
    pub fn from_value(value: Value) -> Result<Self, GraphError> {
        let mut graph: Self = serde_json::from_value(value).map_err(|e| {
            GraphError::at(
                String::new(),
                format!(
                    "This isn't a graph: {e}. A graph is {{\"direction\", \"nodes\": [{{\"id\", \
                     \"label\"}}], \"edges\": [{{\"from\", \"to\"}}], \"groups\": [{{\"id\"}}]}}."
                ),
            )
        })?;
        graph.check()?;
        graph.name_edges();
        Ok(graph)
    }

    /// The index of the node whose id is `id`.
    pub fn node(&self, id: &str) -> Option<usize> {
        self.nodes.iter().position(|node| node.id == id)
    }

    /// The index of the edge whose id is `id`.
    pub fn edge(&self, id: &str) -> Option<usize> {
        self.edges.iter().position(|edge| edge.id == id)
    }

    /// The index of the group whose id is `id`.
    pub fn group(&self, id: &str) -> Option<usize> {
        self.groups.iter().position(|group| group.id == id)
    }

    /// Give each edge without an id `from->to#n`, skipping ids other
    /// edges already have.
    pub fn name_edges(&mut self) {
        let mut taken: BTreeSet<String> = self
            .edges
            .iter()
            .filter(|edge| !edge.id.is_empty())
            .map(|edge| edge.id.clone())
            .collect();
        let mut counts: BTreeMap<(String, String), usize> = BTreeMap::new();
        for edge in &mut self.edges {
            let count = counts
                .entry((edge.from.clone(), edge.to.clone()))
                .or_default();
            *count += 1;
            if !edge.id.is_empty() {
                continue;
            }
            let mut id = format!("{}->{}#{count}", edge.from, edge.to);
            while taken.contains(&id) {
                *count += 1;
                id = format!("{}->{}#{count}", edge.from, edge.to);
            }
            taken.insert(id.clone());
            edge.id = id;
        }
    }

    /// Everything serde can't check.
    fn check(&self) -> Result<(), GraphError> {
        limit("nodes", self.nodes.len(), MAX_NODES)?;
        limit("edges", self.edges.len(), MAX_EDGES)?;
        limit("groups", self.groups.len(), MAX_SUBGRAPHS)?;
        let groups = unique(
            self.groups.iter().map(|g| g.id.as_str()).collect(),
            "groups",
            "group",
        )?;
        let nodes = unique(
            self.nodes.iter().map(|n| n.id.as_str()).collect(),
            "nodes",
            "node",
        )?;
        unique(
            self.edges.iter().map(|edge| edge.id.as_str()).collect(),
            "edges",
            "edge",
        )
        .map_err(|e| GraphError {
            message: format!("{} Leave `id` out to get `from->to#n`.", e.message),
            ..e
        })?;
        let named =
            |set: &BTreeSet<&str>, id: &Option<String>, pointer: String, what: &str| match id {
                Some(id) if !set.contains(id.as_str()) => Err(GraphError::at(
                    pointer,
                    format!("There is no {what} `{id}`. Add it, or fix the id."),
                )),
                _ => Ok(()),
            };
        for (at, node) in self.nodes.iter().enumerate() {
            named(&groups, &node.group, format!("/nodes/{at}/group"), "group")?;
            if let Some(position) = node.position
                && !(position.x.is_finite() && position.y.is_finite())
            {
                return Err(GraphError::at(
                    format!("/nodes/{at}/position"),
                    "A position is two finite numbers, `x` and `y`.".to_owned(),
                ));
            }
            unique(
                node.actions
                    .iter()
                    .map(|action| action.id.as_str())
                    .collect(),
                &format!("nodes/{at}/actions"),
                "action",
            )?;
        }
        for (at, edge) in self.edges.iter().enumerate() {
            for (end, id) in [("from", &edge.from), ("to", &edge.to)] {
                named(
                    &nodes,
                    &Some(id.clone()),
                    format!("/edges/{at}/{end}"),
                    "node",
                )?;
            }
        }
        for (at, group) in self.groups.iter().enumerate() {
            named(
                &groups,
                &group.parent,
                format!("/groups/{at}/parent"),
                "group",
            )?;
            let mut seen = BTreeSet::from([group.id.as_str()]);
            let mut parent = group.parent.as_deref();
            while let Some(id) = parent {
                if !seen.insert(id) {
                    return Err(GraphError::at(
                        format!("/groups/{at}/parent"),
                        format!(
                            "Group `{}` ends up inside itself. Groups nest like folders: \
                             give one of them no `parent`.",
                            group.id
                        ),
                    ));
                }
                parent = self.groups[self.group(id).unwrap_or_default()]
                    .parent
                    .as_deref();
            }
        }
        Ok(())
    }
}

/// An error when `len` items in `list` is more than `max`.
fn limit(list: &str, len: usize, max: usize) -> Result<(), GraphError> {
    if len > max {
        return Err(GraphError::at(
            format!("/{list}"),
            format!("A graph has at most {max} {list}; this one has {len}. Split it."),
        ));
    }
    Ok(())
}

/// The ids, when each is non-empty and unique; an error at the first that
/// isn't, within `list`. An edge may leave its id empty, for a default.
fn unique<'a>(ids: Vec<&'a str>, list: &str, what: &str) -> Result<BTreeSet<&'a str>, GraphError> {
    let mut seen = BTreeSet::new();
    for (at, id) in ids.into_iter().enumerate() {
        if id.is_empty() && what == "edge" {
            continue;
        }
        if id.is_empty() {
            return Err(GraphError::at(
                format!("/{list}/{at}/id"),
                format!("A {what}'s `id` can't be empty."),
            ));
        }
        if !seen.insert(id) {
            return Err(GraphError::at(
                format!("/{list}/{at}/id"),
                format!("Another {what} already has the id `{id}`. Ids are unique."),
            ));
        }
    }
    Ok(seen)
}

/// Whether `value` is its type's default, for leaving it out.
fn is_default<T: Default + PartialEq>(value: &T) -> bool {
    *value == T::default()
}

/// Whether `value` is true, for leaving it out.
fn is_true(value: &bool) -> bool {
    *value
}

/// True, for a field that is true when left out.
fn yes() -> bool {
    true
}

#[cfg(test)]
mod tests;
