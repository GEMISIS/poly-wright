//! `view.agent_status` and `view.command`: small status views over one
//! item. They show state, never act: a Run button is `ctl.run`'s.

use egui::{Sense, Ui, vec2};
use panel_spec::action::{self, ActionKey, ActionState};
use panel_spec::slice::{ModelSlice, SliceItem};
use serde_json::Value;

use crate::fit;
use crate::states;
use crate::theme::Theme;
use crate::view::{ComponentState, Props, ViewComponent, ViewCx, ViewResponse};
use crate::views::item_title;

/// What a command that has never run says.
pub const NEVER_RUN: &str = "Never run";
/// What a command running now says.
pub const RUNNING: &str = "Running…";
/// What a command waiting for its approval says.
pub const WAITING: &str = "Waiting for approval";

/// `view.agent_status`: an agent's state, as a badge and a line.
pub struct AgentStatus;

/// `view.command`: a command's title, what it runs and how it last went.
pub struct Command;

/// The first text among `names` in `item`'s fields.
fn text<'a>(item: &'a SliceItem, names: &[&str]) -> Option<&'a str> {
    names
        .iter()
        .filter_map(|name| item.fields.get(*name).and_then(Value::as_str))
        .find(|text| !text.is_empty())
}

/// A colored dot and `word`, as a badge.
fn badge(ui: &mut Ui, theme: &Theme, word: &str) -> egui::Response {
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
        ui.painter()
            .circle_filled(rect.center(), 5.0, theme.status(word));
        ui.label(egui::RichText::new(word).color(theme.status(word)))
    })
    .inner
}

/// A command's live state as its status line: a spinner while it starts
/// or runs, a caption while it waits for its approval.
fn live_line(ui: &mut Ui, theme: &Theme, state: &ActionState) {
    ui.horizontal(|ui| {
        let text = match state {
            ActionState::Waiting => WAITING,
            _ => {
                crate::controls::spinner(ui, theme.body_size + 2.0, theme.pending);
                RUNNING
            }
        };
        ui.label(egui::RichText::new(text).color(theme.status(state.word())));
    });
}

/// The one item a slice is about.
fn one(slice: &ModelSlice) -> Option<&SliceItem> {
    match slice {
        ModelSlice::Item { item } | ModelSlice::Asset { item, .. } => Some(item),
        _ => None,
    }
}

impl ViewComponent for AgentStatus {
    fn id(&self) -> &'static str {
        "view.agent_status"
    }

    fn render(
        &self,
        ui: &mut Ui,
        cx: &ViewCx<'_>,
        slice: &ModelSlice,
        _props: &Props<'_>,
        _state: &mut ComponentState,
    ) -> ViewResponse {
        if states::stateful(ui, cx.theme, slice, cx.empty_hint) {
            return ViewResponse::default();
        }
        let Some(item) = one(slice) else {
            states::unsupported(ui, cx.theme, self.id(), slice);
            return ViewResponse::default();
        };
        let theme = cx.theme;
        // What its buttons started on this panel says what it is doing now.
        let agent = item.key.strip_prefix("agent/").unwrap_or(&item.key);
        let actions = cx.host.actions();
        let working = actions
            .iter()
            .find(|action| action.state.is_live() && action.key.agent_id() == Some(agent));
        let status = match working {
            Some(_) => "working",
            None => text(item, &["status", "state"]).unwrap_or("unknown"),
        };
        let now = working
            .map(|action| format!("Working on {}", action.key.items.join(", ")))
            .or_else(|| text(item, &["now", "activity"]).map(str::to_owned));
        ui.horizontal_wrapped(|ui| {
            ui.label(egui::RichText::new(format!("{}:", item_title(item))).color(theme.text));
            badge(ui, theme, status);
            if let Some(now) = now {
                ui.label(
                    egui::RichText::new(now)
                        .size(theme.caption_size)
                        .color(theme.text_secondary),
                );
            }
        });
        ViewResponse::default()
    }
}

/// The command a command item runs, as one line: its `argv` list joined,
/// else its `command` text.
pub fn argv_summary(item: &SliceItem) -> String {
    match item.fields.get("argv") {
        Some(Value::Array(parts)) => parts
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join(" "),
        _ => text(item, &["command", "run"])
            .unwrap_or_default()
            .to_owned(),
    }
}

/// How a command last went: its `last_status`, or `last_run.status`.
pub fn last_status(item: &SliceItem) -> Option<&str> {
    text(item, &["last_status"]).or_else(|| {
        item.fields
            .get("last_run")
            .and_then(|run| run.get("status"))
            .and_then(Value::as_str)
    })
}

impl ViewComponent for Command {
    fn id(&self) -> &'static str {
        "view.command"
    }

    fn render(
        &self,
        ui: &mut Ui,
        cx: &ViewCx<'_>,
        slice: &ModelSlice,
        _props: &Props<'_>,
        _state: &mut ComponentState,
    ) -> ViewResponse {
        if states::stateful(ui, cx.theme, slice, cx.empty_hint) {
            return ViewResponse::default();
        }
        let Some(item) = one(slice) else {
            states::unsupported(ui, cx.theme, self.id(), slice);
            return ViewResponse::default();
        };
        let theme = cx.theme;
        ui.label(
            egui::RichText::new(item_title(item))
                .size(theme.heading_size)
                .color(theme.text),
        );
        let argv = argv_summary(item);
        if !argv.is_empty() {
            let (galley, _) = fit::line(ui, &argv, theme.mono(), ui.available_width());
            let (rect, _) = ui.allocate_exact_size(galley.size(), Sense::hover());
            ui.painter().galley(rect.min, galley, theme.text_secondary);
        }
        let actions = cx.host.actions();
        let reported = action::find(&actions, &ActionKey::command(&item.key));
        match (reported.map(|action| &action.state), last_status(item)) {
            (Some(state), _) if state.is_live() => live_line(ui, theme, state),
            // Ended a moment ago: how, with why it failed on hover.
            (Some(state), _) => {
                let why = match state {
                    ActionState::Failed { reason } => reason.as_str(),
                    _ => state.word(),
                };
                badge(ui, theme, state.word()).on_hover_text(why);
            }
            (None, Some(status)) => {
                badge(ui, theme, status);
            }
            (None, None) => {
                ui.label(egui::RichText::new(NEVER_RUN).color(theme.text_tertiary));
            }
        }
        ViewResponse::default()
    }
}

#[cfg(test)]
mod tests;
