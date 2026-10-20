//! Reading a diagram's source, line by line and statement by statement,
//! into a [`Flowchart`], keeping each node's style colors as written for
//! [`crate::Graph::from_mermaid`].

mod scan;
mod style;

use std::collections::BTreeMap;

use crate::{
    DiagramError, Direction, Edge, Flowchart, Link, MAX_EDGES, MAX_NODES, MAX_SUBGRAPHS, Node,
    Shape, Subgraph, Tone,
};
use scan::{ARROWS, Arrow, Line, decode};
pub(crate) use style::Paint;

/// The words that start a statement other than nodes and edges.
const KEYWORDS: [&str; 8] = [
    "subgraph",
    "end",
    "direction",
    "classDef",
    "class",
    "style",
    "linkStyle",
    "click",
];

/// What a statement can be, for errors that list them.
const STATEMENTS: &str = "a node, an edge, `subgraph`, `end`, `classDef`, `class`, `style`, \
    `linkStyle`, `click` or a `%%` comment";

/// Read `source`, a Mermaid flowchart in the subset the crate documents.
pub fn parse(source: &str) -> Result<Flowchart, DiagramError> {
    read(source).map(|(chart, _)| chart)
}

/// Read `source` into its flowchart and each node's style colors, by the
/// node's index.
pub(crate) fn read(source: &str) -> Result<(Flowchart, Vec<Paint>), DiagramError> {
    let mut builder = Builder::default();
    let mut started = false;
    for (index, text) in source.lines().enumerate() {
        let mut line = Line::new(text, index + 1);
        line.skip_space();
        if line.at_end() || line.starts_with("%%") {
            continue;
        }
        if started {
            builder.statements(&mut line)?;
        } else {
            builder.header(&mut line)?;
            started = true;
        }
    }
    if !started {
        return Err(DiagramError {
            line: 1,
            column: 1,
            message: "This diagram is empty. Start it with `flowchart TD` (or `LR`, `BT`, \
                      `RL`), then add nodes and edges."
                .to_string(),
        });
    }
    builder.finish()
}

/// Where something was written: line and column, from 1.
type At = (usize, usize);

/// A subgraph being read.
struct Open {
    /// Its index.
    index: usize,
    /// What it will be.
    subgraph: Subgraph,
    /// Where its `subgraph` statement is.
    at: At,
    /// Every node mentioned inside it, in order.
    mentions: Vec<usize>,
}

/// A statement that names a node, resolved once every node is known.
struct Reference {
    /// The node, or a subgraph, which it leaves alone.
    id: String,
    /// Where.
    at: At,
    /// What it does.
    action: Action,
}

/// What a [`Reference`] does to its node.
enum Action {
    /// Give it a class.
    Class(String),
    /// Give it a tone, unless the style has none, and the colors the
    /// style names.
    Style(Option<Tone>, Paint),
    /// Link it.
    Click(Link),
}

/// The flowchart as it is read.
#[derive(Default)]
struct Builder {
    direction: Direction,
    nodes: Vec<Node>,
    /// Where each node is first mentioned.
    mentioned_at: Vec<At>,
    ids: BTreeMap<String, usize>,
    edges: Vec<Edge>,
    /// Each subgraph once it closes, by index.
    subgraphs: Vec<Option<Subgraph>>,
    /// Each subgraph's id, open or closed, by index.
    subgraph_ids: Vec<String>,
    /// The subgraphs still open, innermost last.
    open: Vec<Open>,
    /// The tone and colors of each class `classDef` defines.
    classes: BTreeMap<String, (Option<Tone>, Paint)>,
    /// `class`, `:::`, `style` and `click`, in source order.
    references: Vec<Reference>,
}

impl Builder {
    /// The first line: `flowchart` or `graph`, a direction, and maybe
    /// statements after a `;`.
    fn header(&mut self, line: &mut Line) -> Result<(), DiagramError> {
        match line.keyword().as_deref() {
            Some(word @ ("flowchart" | "graph")) => line.advance(word.len()),
            _ => {
                return Err(line.error(format!(
                    "Only flowcharts are supported: start with `flowchart TD` (or `graph LR`), \
                     found {}.",
                    line.found()
                )));
            }
        }
        line.skip_space();
        if !line.at_statement_end() {
            self.direction = direction(line)?;
        }
        line.skip_space();
        if !line.at_statement_end() {
            return Err(line.error(format!(
                "Expected the end of the line after the header, found {}. Put each \
                 statement on its own line.",
                line.found()
            )));
        }
        self.statements(line)
    }

    /// Every statement on the rest of `line`.
    fn statements(&mut self, line: &mut Line) -> Result<(), DiagramError> {
        loop {
            line.skip_space();
            if line.at_end() {
                return Ok(());
            }
            if line.eat(';') {
                continue;
            }
            self.statement(line)?;
            line.skip_space();
            if !line.at_statement_end() {
                let message = if line.starts_with("%%") {
                    "A comment (`%%`) goes on its own line.".to_string()
                } else {
                    format!(
                        "Expected an arrow ({ARROWS}), `&`, `;` or the end of the line, found {}.",
                        line.found()
                    )
                };
                return Err(line.error(message));
            }
        }
    }

    /// One statement.
    fn statement(&mut self, line: &mut Line) -> Result<(), DiagramError> {
        let column = line.column();
        let keyword = line.keyword().unwrap_or_default();
        if !KEYWORDS.contains(&keyword.as_str()) {
            return self.chain(line);
        }
        line.advance(keyword.len());
        match keyword.as_str() {
            "subgraph" => self.subgraph(line),
            "end" => self.end(line, column),
            "direction" => {
                line.skip_space();
                direction(line).map(drop)
            }
            "classDef" => self.class_def(line),
            "class" => self.class(line),
            "style" => self.style(line),
            "linkStyle" => link_style(line),
            _ => self.click(line),
        }
    }

    /// `subgraph id [Title]`, `subgraph id`, `subgraph "Title"` or
    /// `subgraph Some words`.
    fn subgraph(&mut self, line: &mut Line) -> Result<(), DiagramError> {
        let at = (line.number(), line.column());
        if self.subgraphs.len() == MAX_SUBGRAPHS {
            return Err(line.error(format!(
                "This diagram has more than {MAX_SUBGRAPHS} subgraphs, the most one can show. \
                 Split it into smaller diagrams."
            )));
        }
        line.skip_space();
        let made_up = format!("subgraph-{}", self.subgraphs.len() + 1);
        let (id, title) = if let Some(title) = line.quoted()? {
            (made_up, title)
        } else {
            let id = line.id();
            if id.is_empty() {
                return Err(line.error(format!(
                    "`subgraph` needs an id or a title, such as `subgraph api [API]`, found {}.",
                    line.found()
                )));
            }
            line.skip_space();
            if line.eat('[') {
                let title = match line.quoted()? {
                    Some(title) => title,
                    None => line.until(']'),
                };
                if !line.eat(']') {
                    return Err(line.error(format!(
                        "Expected `]` to close the title of subgraph `{id}`, found {}.",
                        line.found()
                    )));
                }
                (id, title)
            } else if line.at_statement_end() {
                (id.clone(), id)
            } else {
                (made_up, format!("{id} {}", line.rest()))
            }
        };
        if self.subgraph_ids.contains(&id) {
            return Err(DiagramError {
                line: at.0,
                column: at.1,
                message: format!("Two subgraphs are called `{id}`. Give each its own id."),
            });
        }
        let title = decode(&title).replace('\n', " ");
        let parent = self.open.last().map(|open| open.index);
        self.open.push(Open {
            index: self.subgraphs.len(),
            subgraph: Subgraph {
                id: id.clone(),
                title,
                parent,
            },
            at,
            mentions: Vec::new(),
        });
        self.subgraphs.push(None);
        self.subgraph_ids.push(id);
        Ok(())
    }

    /// `end`: close the innermost subgraph, which takes every node it
    /// mentions that no subgraph has yet.
    fn end(&mut self, line: &mut Line, column: usize) -> Result<(), DiagramError> {
        line.skip_space();
        if !line.at_statement_end() {
            return Err(line.error_at(
                column,
                "`end` closes a subgraph, so it can't be a node id: rename the node.",
            ));
        }
        let Some(open) = self.open.pop() else {
            return Err(line.error_at(column, "This `end` has no `subgraph` to close."));
        };
        for node in open.mentions {
            let node = &mut self.nodes[node];
            node.subgraph = node.subgraph.or(Some(open.index));
        }
        self.subgraphs[open.index] = Some(open.subgraph);
        Ok(())
    }

    /// `classDef name[,name…] fill:…,stroke:…`.
    fn class_def(&mut self, line: &mut Line) -> Result<(), DiagramError> {
        line.skip_space();
        let names = id_list(
            line,
            "`classDef` needs a class name, such as `classDef db fill:#fd6`",
        )?;
        let rest = line.rest();
        let (tone, paint) = (style::tone(&rest), style::paint(&rest));
        for name in names {
            self.classes.insert(name, (tone, paint.clone()));
        }
        Ok(())
    }

    /// `class id[,id…] name`.
    fn class(&mut self, line: &mut Line) -> Result<(), DiagramError> {
        line.skip_space();
        let usage = "`class` needs nodes and a class name, such as `class api,db backend`";
        let at = (line.number(), line.column());
        let ids = id_list(line, usage)?;
        line.skip_space();
        let class = line.id();
        if class.is_empty() {
            return Err(line.error(format!("{usage}, found {}.", line.found())));
        }
        for id in ids {
            self.references.push(Reference {
                id,
                at,
                action: Action::Class(class.clone()),
            });
        }
        Ok(())
    }

    /// `style id fill:…,stroke:…`.
    fn style(&mut self, line: &mut Line) -> Result<(), DiagramError> {
        line.skip_space();
        let at = (line.number(), line.column());
        let id = line.id();
        if id.is_empty() {
            return Err(line.error(format!(
                "`style` needs a node id, such as `style api stroke:#f66`, found {}.",
                line.found()
            )));
        }
        let rest = line.rest();
        self.references.push(Reference {
            id,
            at,
            action: Action::Style(style::tone(&rest), style::paint(&rest)),
        });
        Ok(())
    }

    /// `click id "path" "tooltip"`, `click id href "path" "tooltip"`, either
    /// with an optional link target such as `_blank`.
    fn click(&mut self, line: &mut Line) -> Result<(), DiagramError> {
        line.skip_space();
        let at = (line.number(), line.column());
        let id = line.id();
        let usage = "`click` links a node to a file or URL in quotes, such as \
            `click api \"src/server.ts\" \"Serves the API\"`";
        if id.is_empty() {
            return Err(line.error(format!("{usage}; found {}.", line.found())));
        }
        line.skip_space();
        if line.keyword().as_deref() == Some("href") {
            line.advance(4);
            line.skip_space();
        }
        let Some(target) = line.quoted()? else {
            return Err(line.error(format!(
                "{usage}; callbacks aren't supported. Found {}.",
                line.found()
            )));
        };
        line.skip_space();
        let tooltip = line.quoted()?.map(|text| decode(&text));
        // A link target such as `_blank` changes nothing here.
        line.rest();
        self.references.push(Reference {
            id,
            at,
            action: Action::Click(Link {
                target: target.trim().to_string(),
                tooltip,
            }),
        });
        Ok(())
    }

    /// Nodes and edges: `A & B --> C -->|label| D`.
    fn chain(&mut self, line: &mut Line) -> Result<(), DiagramError> {
        let mut left = self.group(line)?;
        loop {
            line.skip_space();
            let column = line.column();
            let Some(arrow) = line.arrow()? else {
                return Ok(());
            };
            line.skip_space();
            let right = self.group(line)?;
            for &from in &left {
                for &to in &right {
                    self.edge(line, column, from, to, &arrow)?;
                }
            }
            left = right;
        }
    }

    /// Nodes joined by `&`.
    fn group(&mut self, line: &mut Line) -> Result<Vec<usize>, DiagramError> {
        let mut nodes = vec![self.node(line)?];
        loop {
            line.skip_space();
            if !line.eat('&') {
                return Ok(nodes);
            }
            line.skip_space();
            nodes.push(self.node(line)?);
        }
    }

    /// One node: its id, maybe a shape and label, maybe `:::class`.
    fn node(&mut self, line: &mut Line) -> Result<usize, DiagramError> {
        let at = (line.number(), line.column());
        let id = line.id();
        if id.is_empty() {
            return Err(line.error(format!(
                "Expected a node id (letters, digits, `_` or `-`) or {STATEMENTS}, found {}.",
                line.found()
            )));
        }
        if id == "end" {
            return Err(line.error_at(
                at.1,
                "`end` closes a subgraph, so it can't be a node id: rename the node.",
            ));
        }
        let shape = line.shape(&id)?;
        if line.eat_str(":::") {
            let class = line.id();
            if class.is_empty() {
                return Err(line.error(format!(
                    "Expected a class name after `:::`, such as `{id}:::backend`, found {}.",
                    line.found()
                )));
            }
            self.references.push(Reference {
                id: id.clone(),
                at,
                action: Action::Class(class),
            });
        }
        let index = match self.ids.get(&id) {
            Some(&index) => index,
            None => self.add_node(line, at, id)?,
        };
        if let Some((shape, label)) = shape {
            let label = decode(&label);
            let node = &mut self.nodes[index];
            node.shape = shape;
            if !label.trim().is_empty() {
                node.label = label;
            }
        }
        if let Some(open) = self.open.last_mut() {
            open.mentions.push(index);
        }
        Ok(index)
    }

    /// A new node called `id`, first mentioned at `at`.
    fn add_node(&mut self, line: &Line, at: At, id: String) -> Result<usize, DiagramError> {
        if self.nodes.len() == MAX_NODES {
            return Err(line.error_at(
                at.1,
                format!(
                    "This diagram has more than {MAX_NODES} nodes, the most one can show. Split \
                     it into smaller diagrams."
                ),
            ));
        }
        let index = self.nodes.len();
        self.ids.insert(id.clone(), index);
        self.mentioned_at.push(at);
        self.nodes.push(Node {
            label: id.clone(),
            id,
            shape: Shape::Box,
            tone: None,
            subgraph: None,
            link: None,
        });
        Ok(index)
    }

    /// An edge from `from` to `to`, written at `column`.
    fn edge(
        &mut self,
        line: &Line,
        column: usize,
        from: usize,
        to: usize,
        arrow: &Arrow,
    ) -> Result<(), DiagramError> {
        if self.edges.len() == MAX_EDGES {
            return Err(line.error_at(
                column,
                format!(
                    "This diagram has more than {MAX_EDGES} edges, the most one can show. Split \
                     it into smaller diagrams."
                ),
            ));
        }
        self.edges.push(Edge {
            from,
            to,
            label: arrow
                .label
                .as_deref()
                .map(decode)
                .filter(|label| !label.is_empty()),
            stroke: arrow.stroke,
            arrows: arrow.arrows,
            length: arrow.length,
        });
        Ok(())
    }

    /// The flowchart, once every subgraph is closed and every reference
    /// names something.
    fn finish(mut self) -> Result<(Flowchart, Vec<Paint>), DiagramError> {
        if let Some(open) = self.open.last() {
            return Err(DiagramError {
                line: open.at.0,
                column: open.at.1,
                message: format!(
                    "Subgraph `{}` has no `end`: close it with `end` on its own line.",
                    open.subgraph.id
                ),
            });
        }
        for (node, at) in self.nodes.iter().zip(&self.mentioned_at) {
            if self.subgraph_ids.contains(&node.id) {
                return Err(DiagramError {
                    line: at.0,
                    column: at.1,
                    message: format!(
                        "`{}` names both a subgraph and a node. Edges connect nodes, so link \
                         to a node inside the subgraph, or rename one of them.",
                        node.id
                    ),
                });
            }
        }
        let default = self.classes.get("default").cloned().unwrap_or_default();
        let mut classes: Vec<(Option<Tone>, Paint)> = vec![default; self.nodes.len()];
        let mut styles: Vec<(Option<Tone>, Paint)> = vec![Default::default(); self.nodes.len()];
        for reference in self.references {
            let Some(&index) = self.ids.get(&reference.id) else {
                if self.subgraph_ids.contains(&reference.id) {
                    continue;
                }
                return Err(DiagramError {
                    line: reference.at.0,
                    column: reference.at.1,
                    message: format!(
                        "`{}` isn't a node in this diagram. Declare it, or fix the id.",
                        reference.id
                    ),
                });
            };
            match reference.action {
                Action::Class(class) => {
                    if let Some(class) = self.classes.get(&class) {
                        classes[index] = class.clone();
                    }
                }
                Action::Style(tone, paint) => {
                    let (old_tone, old_paint) = &mut styles[index];
                    *old_tone = tone.or(*old_tone);
                    old_paint.fill = paint.fill.or(old_paint.fill.take());
                    old_paint.stroke = paint.stroke.or(old_paint.stroke.take());
                }
                Action::Click(link) => self.nodes[index].link = Some(link),
            }
        }
        let mut paints = Vec::with_capacity(self.nodes.len());
        for ((node, class), style) in self.nodes.iter_mut().zip(classes).zip(styles) {
            node.tone = style.0.or(class.0);
            paints.push(Paint {
                fill: style.1.fill.or(class.1.fill),
                stroke: style.1.stroke.or(class.1.stroke),
            });
        }
        let chart = Flowchart {
            direction: self.direction,
            nodes: self.nodes,
            edges: self.edges,
            subgraphs: self.subgraphs.into_iter().flatten().collect(),
        };
        Ok((chart, paints))
    }
}

/// A direction: `TD`, `TB`, `BT`, `LR` or `RL`.
fn direction(line: &mut Line) -> Result<Direction, DiagramError> {
    let at = line.column();
    let word = line.id();
    match word.as_str() {
        "TD" | "TB" => Ok(Direction::TopDown),
        "BT" => Ok(Direction::BottomUp),
        "LR" => Ok(Direction::LeftRight),
        "RL" => Ok(Direction::RightLeft),
        _ => {
            let found = if word.is_empty() {
                line.found()
            } else {
                format!("`{word}`")
            };
            Err(line.error_at(
                at,
                format!("Expected a direction: TD, TB, BT, LR or RL, found {found}."),
            ))
        }
    }
}

/// `linkStyle 0,1 stroke:…` or `linkStyle default …`: accepted, and
/// ignored.
fn link_style(line: &mut Line) -> Result<(), DiagramError> {
    line.skip_space();
    let at = line.column();
    let mut targets = vec![line.id()];
    while line.eat(',') {
        line.skip_space();
        targets.push(line.id());
    }
    let numbers = targets
        .iter()
        .all(|target| !target.is_empty() && target.chars().all(|c| c.is_ascii_digit()));
    if !numbers && targets != ["default"] {
        return Err(line.error_at(
            at,
            "`linkStyle` takes edge numbers from 0, such as `linkStyle 0,2 stroke:#f66`, or \
             `default`.",
        ));
    }
    line.rest();
    Ok(())
}

/// Ids separated by commas, such as `api,db`.
fn id_list(line: &mut Line, usage: &str) -> Result<Vec<String>, DiagramError> {
    let mut ids = Vec::new();
    loop {
        let id = line.id();
        if id.is_empty() {
            return Err(line.error(format!("{usage}, found {}.", line.found())));
        }
        ids.push(id);
        if !line.eat(',') {
            return Ok(ids);
        }
        line.skip_space();
    }
}

#[cfg(test)]
mod tests;
