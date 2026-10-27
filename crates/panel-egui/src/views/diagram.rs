//! `view.diagram`: a Mermaid flowchart.
//!
//! The source is a text field of the bound item, a field, a plain value,
//! or Markdown with a fenced `mermaid` block. A source the parser refuses
//! is shown with its line, column and what would be right, never as a
//! blank. A click on a node is reported as the node's id.

use egui::Ui;
use panel_spec::slice::ModelSlice;

use crate::mdparse::{self, Block};
use crate::states;
use crate::view::{ComponentState, Props, ViewComponent, ViewCx, ViewResponse};
use crate::views::flow;
use crate::views::text_doc::text_of;

/// What an empty source says.
pub const NO_DIAGRAM: &str = "Nothing to draw yet";

/// `view.diagram`.
pub struct Diagram;

/// The Mermaid source in `text`: its first fenced block if it is
/// Markdown with one, else all of it.
pub fn mermaid_of(text: &str) -> String {
    mdparse::parse(text)
        .into_iter()
        .find_map(|block| match block {
            Block::Diagram(source) => Some(source),
            _ => None,
        })
        .unwrap_or_else(|| text.to_owned())
}

impl ViewComponent for Diagram {
    fn id(&self) -> &'static str {
        "view.diagram"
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
        let Some(text) = text_of(slice, props) else {
            states::unsupported(ui, cx.theme, self.id(), slice);
            return ViewResponse::default();
        };
        if text.trim().is_empty() {
            states::empty(ui, cx.theme, NO_DIAGRAM);
            return ViewResponse::default();
        }
        match pipeui_graph::parse(&mermaid_of(&text)) {
            Ok(chart) => {
                let keys: Vec<String> = chart.nodes.iter().map(|node| node.id.clone()).collect();
                flow::draw(ui, cx, &chart, &keys, state)
            }
            Err(error) => {
                ui.label(
                    egui::RichText::new(format!("This diagram can't be drawn: {error}"))
                        .color(cx.theme.error),
                );
                ViewResponse::default()
            }
        }
    }
}

#[cfg(test)]
mod tests;
