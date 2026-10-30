//! `view.graph`: items and their links as a node graph.
//!
//! Each item is a node (its title over its kind); each link one of an
//! item's refs holds to another item in the graph is an edge labelled
//! with the link's name. A click on a node is reported as the item's key
//! (`ctl.select` turns it into a selection); with `ctl.navigate` the graph
//! pans and zooms.

use egui::Ui;
use panel_spec::slice::{ModelSlice, SliceItem};
use pipeui_graph::{Arrows, Direction, Edge, Flowchart, Node, Shape, Stroke};

use crate::states;
use crate::view::{ComponentState, Props, ViewComponent, ViewCx, ViewResponse};
use crate::views::{flow, item_title};

/// `view.graph`.
pub struct GraphView;

/// The flowchart of `items`, and each node's item key.
pub fn chart_of(items: &[SliceItem]) -> (Flowchart, Vec<String>) {
    let mut keys: Vec<String> = items.iter().map(|item| item.key.clone()).collect();
    let mut nodes: Vec<Node> = items
        .iter()
        .map(|item| Node {
            id: item.key.clone(),
            label: format!("{}\n{}", item_title(item), item.kind),
            shape: Shape::Rounded,
            tone: None,
            subgraph: None,
            link: None,
        })
        .collect();
    let mut edges = Vec::new();
    for (from, item) in items.iter().enumerate() {
        for (link, targets) in &item.refs {
            for target in targets {
                let to = match keys.iter().position(|key| key == target) {
                    Some(to) => to,
                    // A single item shows where its links go.
                    None if items.len() == 1 => {
                        keys.push(target.clone());
                        nodes.push(Node {
                            id: target.clone(),
                            label: target.clone(),
                            shape: Shape::Rounded,
                            tone: None,
                            subgraph: None,
                            link: None,
                        });
                        keys.len() - 1
                    }
                    None => continue,
                };
                edges.push(Edge {
                    from,
                    to,
                    label: Some(link.clone()),
                    stroke: Stroke::Solid,
                    arrows: Arrows::End,
                    length: 1,
                });
            }
        }
    }
    let chart = Flowchart {
        direction: Direction::LeftRight,
        nodes,
        edges,
        subgraphs: Vec::new(),
    };
    (chart, keys)
}

impl ViewComponent for GraphView {
    fn id(&self) -> &'static str {
        "view.graph"
    }

    fn render(
        &self,
        ui: &mut Ui,
        cx: &ViewCx<'_>,
        slice: &ModelSlice,
        _props: &Props<'_>,
        state: &mut ComponentState,
    ) -> ViewResponse {
        if states::stateful(ui, cx.theme, slice, cx.empty_hint) {
            return ViewResponse::default();
        }
        let items = match slice {
            ModelSlice::Collection { items } => items.clone(),
            ModelSlice::Item { item } => vec![item.clone()],
            other => {
                states::unsupported(ui, cx.theme, self.id(), other);
                return ViewResponse::default();
            }
        };
        if items.is_empty() {
            states::empty(ui, cx.theme, cx.empty_hint);
            return ViewResponse::default();
        }
        let (chart, keys) = chart_of(&items);
        flow::draw(ui, cx, &chart, &keys, state)
    }
}

#[cfg(test)]
mod tests;
