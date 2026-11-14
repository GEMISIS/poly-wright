//! A flowchart outside a panel, drawn as a panel's graph looks
//! (`panel_egui::views::flow`) in the shell's palette: a mermaid block in a
//! Markdown file's preview ([`show`]), whose nodes open the project file
//! their `click` line links, and an agent's flow ([`show_chart`]), whose
//! nodes are picked by a click.

use eframe::egui::{Id, Ui};
use panel_egui::view::{ViewCx, ViewHost, ViewNeeds};
use panel_egui::views::flow;
use panel_spec::open::OpenRequest;
use pipeui_graph::Flowchart;
use serde_json::Value;

use crate::theme::panel::panel_theme;
use crate::theme::{Text, colors};

/// A diagram outside a panel reads nothing from the model.
struct NoModel;

impl ViewHost for NoModel {}

/// Draw `chart` under `key`. The node the user clicked this frame, by id.
pub(crate) fn show_chart(ui: &mut Ui, key: Id, chart: &Flowchart) -> Option<String> {
    let theme = panel_theme(ui.ctx());
    let needs = ViewNeeds::default();
    let cx = ViewCx {
        linked: None,
        theme: &theme,
        host: &NoModel,
        id: key,
        needs: &needs,
        selected: &[],
        empty_hint: "",
        region: None,
        playback: Default::default(),
        fill: false,
        alone: false,
        screen: None,
        kind: None,
    };
    let keys: Vec<String> = chart.nodes.iter().map(|node| node.id.clone()).collect();
    // Where the chart was moved to lives with the chart, between frames.
    let held = key.with("view");
    let before: Value = ui.data(|data| data.get_temp(held)).unwrap_or(Value::Null);
    let mut state = before.clone();
    let clicked = flow::draw(ui, &cx, chart, &keys, &mut state).clicked;
    if state != before {
        ui.data_mut(|data| data.insert_temp(held, state));
    }
    clicked
}

/// Draw the Mermaid `source` under `key`, or say why it can't be drawn.
/// What the user asked to open this frame: the project file a clicked
/// node links.
pub(crate) fn show(ui: &mut Ui, key: Id, source: &str) -> Vec<OpenRequest> {
    let chart = match pipeui_graph::parse(source) {
        Ok(chart) => chart,
        Err(error) => {
            let why = format!("This diagram can't be drawn: {error}");
            ui.label(Text::Caption.color(why, colors(ui).danger));
            return Vec::new();
        }
    };
    let clicked = show_chart(ui, key, &chart);
    let linked = clicked
        .and_then(|id| chart.node(&id))
        .and_then(|at| chart.nodes[at].link.as_ref())
        .and_then(|link| link.project_path())
        .and_then(|path| OpenRequest::location(path).ok());
    linked.into_iter().collect()
}

/// Draw the Mermaid `source` as the app does, for the gallery.
pub fn preview(ui: &mut Ui, source: &str) {
    let key = Id::unique(("polywright-graph-preview", source));
    show(ui, key, source);
}

#[cfg(test)]
mod tests;
