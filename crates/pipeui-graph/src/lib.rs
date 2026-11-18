//! Graphs for pipeui's panels: the [`Graph`] model
//! (`application/vnd.pipeui.graph+json`), a validated subset of Mermaid's
//! flowchart syntax, and a deterministic layered layout that a UI draws
//! natively.
//!
//! [`Graph::from_json`] reads a graph's JSON, with errors that point at the
//! problem, and [`Graph::from_mermaid`] reads a Mermaid flowchart as one.
//! [`layout_graph`] places a graph, leaving nodes with a `position` where
//! they are.
//!
//! [`parse`] reads a diagram's source into a [`Flowchart`], or into a
//! [`DiagramError`] that gives the line and column of the first problem and
//! is worded so an agent can fix the source. [`layout`] places the
//! flowchart's nodes, subgraph frames, edge routes and edge labels. The
//! caller measures text through a [`Measure`] callback, so this crate never
//! depends on a UI toolkit, and it does no I/O.
//!
//! ```
//! use pipeui_graph::{Measure, Size, layout, parse};
//!
//! let chart = parse("flowchart LR\n  web[Web app] -->|REST| api[API]").unwrap();
//! let placed = layout(&chart, &|item| match item {
//!     Measure::Node(node) => Size::new(8.0 * node.label.len() as f32 + 32.0, 44.0),
//!     Measure::EdgeLabel(text) | Measure::Title(text) => {
//!         Size::new(7.0 * text.len() as f32, 16.0)
//!     }
//! });
//! assert!(placed.nodes[0].max.x < placed.nodes[1].min.x);
//! ```
//!
//! # The Mermaid subset
//!
//! A diagram is a Mermaid flowchart, written as you would write it for
//! GitHub, using only what this section lists. Anything else is an error
//! that names the line and column, says what was expected there, and says
//! what is supported instead.
//!
//! - **Header:** the first line is `flowchart` or `graph`, then a direction:
//!   `TD` or `TB` (top down), `BT` (bottom up), `LR` (left to right) or `RL`
//!   (right to left). Without a direction, the diagram reads top down.
//! - **Statements:** one per line, or several on a line separated by `;`.
//!   Blank lines are ignored. A line that starts with `%%` is a comment.
//!   Comments go on their own line.
//! - **Node ids:** letters, digits and `_`, with single `-` inside, such as
//!   `api`, `auth_service` or `web-app`. `end` is reserved, so it can't be an
//!   id. A node is declared the first time it is mentioned, and later
//!   mentions can use the id alone.
//! - **Shapes:** the shape follows the id with no space between them.
//!
//!   | Source | Shape |
//!   |---|---|
//!   | `A` | a box labeled with its id |
//!   | `A[text]` | a box |
//!   | `A(text)` | a rounded box |
//!   | `A([text])` | a stadium (pill) |
//!   | `A((text))` | a circle |
//!   | `A{text}` | a decision (diamond) |
//!   | `A[[text]]` | a subroutine |
//!   | `A[(text)]` | a database (cylinder) |
//!   | `A>text]` | a flag |
//!
//! - **Labels:** a label with brackets, parentheses, braces or quotes goes in
//!   double quotes, such as `A["Queue (SQS)"]`. `<br/>` breaks a line: the
//!   first line is the node's title, and the rest is its subtitle, drawn in
//!   monospace, such as `api["API<br/>node · express"]`. Inside a label,
//!   `#quot;` writes `"`, and `&amp;`, `&lt;`, `&gt;` and `&quot;` write `&`,
//!   `<`, `>` and `"`. Other HTML tags, such as `<b>`, are dropped.
//! - **Edges:**
//!
//!   | Source | Edge |
//!   |---|---|
//!   | `A --> B` | an arrow |
//!   | `A --- B` | a line |
//!   | `A -.-> B` | a dotted arrow |
//!   | `A -.- B` | a dotted line |
//!   | `A ==> B` | a thick arrow |
//!   | `A === B` | a thick line |
//!   | `A <--> B` | arrows at both ends, also `<-.->` and `<==>` |
//!
//!   Extra `-`, `.` or `=` (`--->`, `-..->`, `===>`) make an edge span more
//!   rows. Label an edge with `A -->|text| B` or `A -- text --> B` (also
//!   `A -. text .-> B` and `A == text ==> B`).
//! - **Chains and groups:** `A --> B --> C` links each neighbor, and
//!   `A & B --> C & D` links every pair.
//! - **Subgraphs:** `subgraph id [Title]` … `end`, nested freely.
//!   `subgraph id` uses the id as the title; `subgraph "Title"` and
//!   `subgraph Some words` make up an id. Declare each node inside the
//!   subgraph it belongs to; a node mentioned in several subgraphs belongs
//!   to the one that closes first. Edges connect nodes, never subgraphs.
//!   `direction` inside a subgraph is accepted and ignored: the whole
//!   diagram flows one way.
//! - **Styles:** `classDef`, `class`, `A:::name`, `style` and `linkStyle` are
//!   accepted. Only `fill` and `stroke` colors are used: they tint a node's
//!   top border with the nearest of red, orange, yellow, green, blue or
//!   purple, and a gray leaves it as it is. Everything else is ignored, so a
//!   diagram always matches the app's light and dark themes.
//! - **Links:** `click A "src/api/server.ts" "Serves the REST API"` (or
//!   `click A href "…" "…"`) links a node to a project file or a URL, with
//!   an optional tooltip that describes the node. A relative path without
//!   `..` opens that file in the project. Callbacks (`click A call fn()`)
//!   aren't supported.
//! - **Not supported:** other diagram types (sequence, class, state, …),
//!   other shapes (`{{…}}`, `[/…/]`, `(((…)))`), circle and cross edge ends
//!   (`--o`, `--x`), edges to subgraphs, icons and Markdown strings.
//! - **Limits:** at most [`MAX_NODES`] nodes, [`MAX_EDGES`] edges and
//!   [`MAX_SUBGRAPHS`] subgraphs. Split anything bigger into several
//!   diagrams.
//!
//! ```text
//! flowchart TD
//!   %% The web app and its backend
//!   subgraph client [Client]
//!     web["Web app<br/>react · vite"]
//!   end
//!   subgraph backend [Backend]
//!     api["API<br/>node · express"] --> db[(Postgres)]
//!     api -.->|jobs| worker[[Worker]]
//!   end
//!   web -->|REST| api
//!   click api "src/server.ts" "Serves the REST API"
//! ```
//!
//! # Layout
//!
//! [`layout`] is a layered (Sugiyama-style) layout, the same for the same
//! source and measurements every time:
//!
//! 1. Each subgraph is laid out on its own, innermost first, and becomes a
//!    block in its parent, so frames never overlap anything outside them.
//!    An edge that leaves a subgraph does so through a port on the frame's
//!    side facing the other end.
//! 2. Cycles are broken by reversing the edges a depth-first search finds
//!    going back, layers come from the longest path and a balancing pass,
//!    and every edge also crosses a row of its own between two layers,
//!    where its label sits.
//! 3. Crossings are reduced with barycenter sweeps, keeping the best
//!    ordering seen.
//! 4. Positions within a layer come from repeated sweeps toward the
//!    weighted average of each slot's neighbors, each solved exactly under
//!    the layer's spacing (isotonic regression), so long edges run straight
//!    and parents sit over their children.
//! 5. When edges leave subgraphs, everything is laid out twice more, with
//!    each subgraph's ports in the order their edges went outside last
//!    time, and edges that tie for a place in a row (two from one node to
//!    one subgraph) in the order of their ends, so the two sides of a gap
//!    between subgraphs agree and edges don't cross on the way.
//! 6. Edges become polylines through their bends, attached to their nodes'
//!    true outlines (a diamond's point, a circle's curve, a flag's notch)
//!    and spread apart where several meet a flat side, ordered so they
//!    don't cross. Side by side, edges keep a gap of their own. The UI
//!    smooths them.
//!
//! Every coordinate is in points, from the top left of the whole diagram,
//! whatever its direction.

mod geometry;
mod graph;
mod layout;
mod parse;
mod source;

pub use geometry::{Point, Rect, Size};
pub use graph::{
    EdgeArrows, EdgeLine, EdgeStyle, GRAPH, Graph, GraphEdge, GraphError, GraphGroup, GraphMeasure,
    GraphNode, NodeAction, NodeShape, NodeStyle, Position, layout_graph,
};
pub use layout::layout;
pub use parse::parse;
pub use source::{Source, mermaid_blocks, source_of};

/// The most nodes a diagram may have.
pub const MAX_NODES: usize = 300;
/// The most edges a diagram may have.
pub const MAX_EDGES: usize = 600;
/// The most subgraphs a diagram may have.
pub const MAX_SUBGRAPHS: usize = 300;

/// How deep a flag's notch (`A>text]`) cuts into its left side, in points
/// at 100%. The UI draws it this deep, and edges meeting that side meet the
/// notch.
pub const FLAG_NOTCH: f32 = 10.0;

/// A parsed flowchart.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Flowchart {
    /// Which way it flows.
    pub direction: Direction,
    /// Every node, in the order the source first mentions them.
    pub nodes: Vec<Node>,
    /// Every edge, in source order. `linkStyle` numbers them this way too.
    pub edges: Vec<Edge>,
    /// Every subgraph, in the order the source opens them.
    pub subgraphs: Vec<Subgraph>,
}

impl Flowchart {
    /// The index of the node whose id is `id`.
    pub fn node(&self, id: &str) -> Option<usize> {
        self.nodes.iter().position(|node| node.id == id)
    }
}

/// Which way a flowchart or a graph flows. In a graph's JSON it is `TD`
/// (or `TB`), `BT`, `LR` or `RL`.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize,
)]
pub enum Direction {
    /// Top down: `TD` or `TB`.
    #[default]
    #[serde(rename = "TD", alias = "TB")]
    TopDown,
    /// Bottom up: `BT`.
    #[serde(rename = "BT")]
    BottomUp,
    /// Left to right: `LR`.
    #[serde(rename = "LR")]
    LeftRight,
    /// Right to left: `RL`.
    #[serde(rename = "RL")]
    RightLeft,
}

impl Direction {
    /// Whether edges run up and down rather than across.
    pub fn is_vertical(self) -> bool {
        matches!(self, Self::TopDown | Self::BottomUp)
    }
}

/// One node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Node {
    /// Its id in the source, such as `api`.
    pub id: String,
    /// Its label, lines split by `\n` (written `<br/>`). The id when the
    /// source gives none.
    pub label: String,
    /// Its shape.
    pub shape: Shape,
    /// The color `style`, `class` or `classDef` gave it, if any.
    pub tone: Option<Tone>,
    /// The innermost subgraph it belongs to, by index.
    pub subgraph: Option<usize>,
    /// Where `click` links it to.
    pub link: Option<Link>,
}

impl Node {
    /// The label's first line.
    pub fn title(&self) -> &str {
        self.label.split('\n').next().unwrap_or_default()
    }

    /// The label's other lines, if it has any.
    pub fn subtitle(&self) -> Option<&str> {
        self.label.split_once('\n').map(|(_, rest)| rest)
    }
}

/// A node's shape.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Shape {
    /// `A` or `A[text]`.
    Box,
    /// `A(text)`.
    Rounded,
    /// `A([text])`.
    Stadium,
    /// `A((text))`.
    Circle,
    /// `A{text}`.
    Diamond,
    /// `A[[text]]`.
    Subroutine,
    /// `A[(text)]`.
    Cylinder,
    /// `A>text]`.
    Flag,
}

/// The color a style gave a node: the nearest hue to its `stroke`, or its
/// `fill` when the stroke has none.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Tone {
    /// Reds and pinkish reds.
    Red,
    /// Oranges.
    Orange,
    /// Yellows and ambers.
    Yellow,
    /// Greens and teals.
    Green,
    /// Cyans and blues.
    Blue,
    /// Violets, purples and magentas.
    Purple,
}

/// Where a node's `click` statement points.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    /// The path or URL, as written.
    pub target: String,
    /// What the node is, if the statement says.
    pub tooltip: Option<String>,
}

impl Link {
    /// The project file the link names: a relative path without `..`, a
    /// scheme, a backslash or a home folder, with any leading `./` removed.
    pub fn project_path(&self) -> Option<&str> {
        let path = self.target.trim_start_matches("./");
        let relative = !path.is_empty()
            && !path.starts_with(['/', '~'])
            && !path.contains(['\\', ':', '?', '#'])
            && !path.split('/').any(|part| part == ".." || part.is_empty());
        relative.then_some(path)
    }
}

/// One edge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edge {
    /// The node it starts at, by index.
    pub from: usize,
    /// The node it ends at, by index.
    pub to: usize,
    /// Its label, lines split by `\n`.
    pub label: Option<String>,
    /// How its line is drawn.
    pub stroke: Stroke,
    /// Where its arrowheads are.
    pub arrows: Arrows,
    /// How many rows it spans at least: 1, plus one per extra `-`, `.` or
    /// `=`.
    pub length: usize,
}

/// How an edge's line is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Stroke {
    /// `-->` and `---`.
    Solid,
    /// `-.->` and `-.-`.
    Dotted,
    /// `==>` and `===`.
    Thick,
}

/// Where an edge's arrowheads are.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Arrows {
    /// None: `---`.
    None,
    /// At its end: `-->`.
    End,
    /// At both ends: `<-->`.
    Both,
}

/// One subgraph.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Subgraph {
    /// Its id, as written or made up.
    pub id: String,
    /// Its title.
    pub title: String,
    /// The subgraph it is nested in, by index.
    pub parent: Option<usize>,
}

/// Why a source isn't a diagram this crate draws.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("line {line}, column {column}: {message}")]
pub struct DiagramError {
    /// The line, from 1.
    pub line: usize,
    /// The column, from 1, in characters.
    pub column: usize,
    /// What is wrong, and what would be right.
    pub message: String,
}

/// Something [`layout`] needs the size of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Measure<'a> {
    /// A node's whole box: label, padding and shape.
    Node(&'a Node),
    /// An edge label's chip.
    EdgeLabel(&'a str),
    /// A subgraph's title.
    Title(&'a str),
}

/// Where everything in a flowchart goes.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Layout {
    /// The whole diagram's size; everything lies within it.
    pub size: Size,
    /// Each node's box, by the node's index.
    pub nodes: Vec<Rect>,
    /// Each edge's route, by the edge's index.
    pub edges: Vec<Route>,
    /// Each subgraph's frame, by the subgraph's index, or `None` for one
    /// with no nodes in it.
    pub subgraphs: Vec<Option<Frame>>,
}

/// The path of one edge.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Route {
    /// From the edge's start to its end, each end on its node's outline
    /// where it faces the flow: a polyline with one point per row it
    /// crosses, for the UI to smooth (leaving and entering along the flow
    /// keeps arrowheads square). For an edge from a node to itself, the four
    /// points are one cubic Bézier curve, its start, two control points and
    /// end, looping out of the node's side.
    pub points: Vec<Point>,
    /// Where its label goes, centered on the line.
    pub label: Option<Rect>,
}

/// A subgraph's frame.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Frame {
    /// The frame.
    pub rect: Rect,
    /// Where its title goes, inside the frame's top left.
    pub title: Rect,
}

#[cfg(test)]
mod tests;
