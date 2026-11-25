//! `view.diagram`: a Mermaid flowchart, drawn, and its source to write.
//!
//! The source is a text field of the bound item, a field, a plain value,
//! or Markdown with a fenced `mermaid` block. A source the parser refuses
//! is shown with its line, column and what would be right, never as a
//! blank. A click on a node is reported as the node's id.
//!
//! With `ctl.text_edit` attached, and an item whose edit policy permits
//! it, the diagram has two tabs ([`MODES`]): the drawing, and its source in
//! a box to write in, the drawing under it following what is typed. While
//! what is typed can't be drawn, what is wrong is said under the box and
//! the last drawing that could be is kept under that, so a half-typed
//! arrow never blanks the chart. The edit is committed when the box loses
//! focus and reported, never written here, as a document's is.

use egui::Ui;
use panel_spec::slice::ModelSlice;
use serde_json::{Value, json};

use crate::controls::{self, Rows};
use crate::states;
use crate::view::{ComponentState, Props, ViewComponent, ViewCx, ViewResponse};
use crate::views::flow;
use crate::views::text_doc::{self, Look};

/// What an empty source says.
pub const NO_DIAGRAM: &str = "Nothing to draw yet";
/// What the tabs of a diagram that can be written say: where it is drawn,
/// and where its source is written.
pub const MODES: [&str; 2] = ["Diagram", "Source"];
/// What the box of an empty source says.
pub const SOURCE_HINT: &str = "flowchart TD, then a line for each arrow: A[Start] --> B[End]";
/// What stands before why a source can't be drawn.
pub const CANT_DRAW: &str = "This diagram can't be drawn:";
/// What is said over the drawing kept while the source can't be drawn.
pub const LAST_GOOD: &str = "Showing the last one that could be drawn.";
/// How tall the box a source is written in is.
const SOURCE_ROWS: Rows = Rows { min: 6, max: 12 };
/// Where the view's state keeps the last source that could be drawn.
const GOOD: &str = "good";

/// `view.diagram`.
pub struct Diagram;

/// The Mermaid source in `text`: its first fenced block if it is
/// Markdown with one, else all of it, by the rule a document is checked by
/// before it is written ([`pipeui_graph::source_of`]).
pub fn mermaid_of(text: &str) -> String {
    pipeui_graph::source_of(text).text
}

/// Draw the chart `text` holds. One that can't be drawn says why; with
/// `keep`, the last one drawn here that could be is then drawn under that
/// (and what is drawn now is remembered for it).
fn drawn(
    ui: &mut Ui,
    cx: &ViewCx<'_>,
    text: &str,
    state: &mut ComponentState,
    keep: bool,
) -> ViewResponse {
    if text.trim().is_empty() {
        states::empty(ui, cx.theme, NO_DIAGRAM);
        return ViewResponse::default();
    }
    let chart = match pipeui_graph::parse(&mermaid_of(text)) {
        Ok(chart) => {
            if keep {
                state[GOOD] = json!(text);
            }
            chart
        }
        Err(error) => {
            ui.label(egui::RichText::new(format!("{CANT_DRAW} {error}")).color(cx.theme.error));
            let good = match keep {
                true => state.get(GOOD).and_then(Value::as_str),
                false => None,
            };
            let kept = good.and_then(|good| pipeui_graph::parse(&mermaid_of(good)).ok());
            let Some(chart) = kept else {
                return ViewResponse::default();
            };
            ui.label(
                egui::RichText::new(LAST_GOOD)
                    .size(cx.theme.caption_size)
                    .color(cx.theme.text_secondary),
            );
            chart
        }
    };
    let keys: Vec<String> = chart.nodes.iter().map(|node| node.id.clone()).collect();
    flow::draw(ui, cx, &chart, &keys, state)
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
        // The field its pack edits is the one it draws.
        let field = cx.needs.text_field.as_deref().or(props.str("field"));
        let Some(source) = text_doc::source(slice, field) else {
            states::unsupported(ui, cx.theme, self.id(), slice);
            return ViewResponse::default();
        };
        let target = source
            .target
            .clone()
            .filter(|_| cx.needs.edits && source.permitted);
        let Some(target) = target else {
            // Only drawn: as it always was.
            return drawn(ui, cx, &source.text, state, false);
        };
        text_doc::rebase(state, &source.base);
        // With no tab chosen, a diagram is drawn, and one with nothing in
        // it yet opens on its source.
        let chosen = state.get("mode").and_then(Value::as_u64);
        let mode = chosen.unwrap_or(u64::from(source.text.trim().is_empty())) as usize;
        let labels: Vec<String> = MODES.iter().map(|mode| (*mode).to_owned()).collect();
        // The tab pressed shows from the next frame: this one still draws
        // the box being left, which commits what was typed in it.
        let mut at = mode;
        if controls::tabs(ui, cx.id.with("mode"), &labels, &mut at).changed() {
            state["mode"] = json!(at);
        }
        ui.add_space(cx.theme.gap);
        if mode == 0 {
            return drawn(ui, cx, &source.text, state, true);
        }
        let look = Look {
            mono: true,
            placeholder: props.str("hint").unwrap_or(SOURCE_HINT),
            rows: SOURCE_ROWS,
            language: None,
            fill: false,
        };
        let written = text_doc::edit(ui, cx, &source, target, look, state);
        // The drawing follows what is typed, before it is saved.
        let draft = state.get("draft").and_then(Value::as_str);
        let text = draft.unwrap_or(&source.text).to_owned();
        ui.add_space(cx.theme.gap);
        let mut out = drawn(ui, cx, &text, state, true);
        out.edits.extend(written.edits);
        out.file_edits.extend(written.file_edits);
        out
    }
}

#[cfg(test)]
mod tests;
