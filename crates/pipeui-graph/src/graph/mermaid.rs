//! A Mermaid flowchart as a [`Graph`]: shapes, lines, arrowheads, colors,
//! subgraphs as groups, and `click` links to project files as `open`.

use serde_json::json;

use super::{
    EdgeArrows, EdgeLine, EdgeStyle, Graph, GraphEdge, GraphGroup, GraphNode, NodeShape, NodeStyle,
};
use crate::parse::{Paint, read};
use crate::{Arrows, DiagramError, Shape, Stroke};

impl Graph {
    /// Read `source`, a Mermaid flowchart in the subset the crate
    /// documents, as a graph.
    ///
    /// A node's label's first line is its `label` and the rest its `text`.
    /// A flag (`A>text]`) becomes a box. `style`, `class` and `classDef`
    /// give its `style` the `fill` and `stroke` colors as written. A
    /// `click` link to a project file becomes `open` (`{"target": "file",
    /// "path"}`), and its tooltip becomes `data.tooltip`; a link anywhere
    /// else is dropped. Each subgraph becomes a group, and edges get ids
    /// `from->to#n`. How far an edge reaches (`--->`) is dropped.
    pub fn from_mermaid(source: &str) -> Result<Self, DiagramError> {
        let (chart, paints) = read(source)?;
        let group = |index: Option<usize>| index.map(|at| chart.subgraphs[at].id.clone());
        let nodes = chart
            .nodes
            .iter()
            .zip(paints)
            .map(|(node, Paint { fill, stroke })| {
                let link = node.link.as_ref();
                GraphNode {
                    id: node.id.clone(),
                    label: node.title().to_owned(),
                    text: node.subtitle().map(str::to_owned),
                    group: group(node.subgraph),
                    shape: shape(node.shape),
                    style: NodeStyle { fill, stroke },
                    data: link
                        .and_then(|link| link.tooltip.as_ref())
                        .map(|tooltip| json!({"tooltip": tooltip})),
                    open: link
                        .and_then(|link| link.project_path())
                        .map(|path| json!({"target": "file", "path": path})),
                    ..GraphNode::default()
                }
            })
            .collect();
        let edges = chart
            .edges
            .iter()
            .map(|edge| GraphEdge {
                from: chart.nodes[edge.from].id.clone(),
                to: chart.nodes[edge.to].id.clone(),
                label: edge.label.clone(),
                style: EdgeStyle {
                    line: match edge.stroke {
                        Stroke::Solid => EdgeLine::Solid,
                        Stroke::Dotted => EdgeLine::Dotted,
                        Stroke::Thick => EdgeLine::Thick,
                    },
                    arrows: match edge.arrows {
                        Arrows::None => EdgeArrows::None,
                        Arrows::End => EdgeArrows::End,
                        Arrows::Both => EdgeArrows::Both,
                    },
                },
                ..GraphEdge::default()
            })
            .collect();
        let groups = chart
            .subgraphs
            .iter()
            .map(|subgraph| GraphGroup {
                id: subgraph.id.clone(),
                label: Some(subgraph.title.clone()),
                parent: group(subgraph.parent),
            })
            .collect();
        let mut graph = Self {
            direction: chart.direction,
            nodes,
            edges,
            groups,
        };
        graph.name_edges();
        Ok(graph)
    }
}

/// The graph shape of a Mermaid shape.
fn shape(shape: Shape) -> NodeShape {
    match shape {
        Shape::Box | Shape::Flag => NodeShape::Rect,
        Shape::Rounded => NodeShape::Round,
        Shape::Stadium => NodeShape::Stadium,
        Shape::Circle => NodeShape::Circle,
        Shape::Diamond => NodeShape::Diamond,
        Shape::Subroutine => NodeShape::Subroutine,
        Shape::Cylinder => NodeShape::Cylinder,
    }
}
