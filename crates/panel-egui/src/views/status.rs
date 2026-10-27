//! `view.agent_status` and `view.command`: small status views over one
//! item. They show state, never act: a Run button is `ctl.run`'s.

use egui::{Sense, Ui, vec2};
use panel_spec::slice::{ModelSlice, SliceItem};
use serde_json::Value;

use crate::fit;
use crate::states;
use crate::theme::Theme;
use crate::view::{ComponentState, Props, ViewComponent, ViewCx, ViewResponse};
use crate::views::item_title;

/// What a command that has never run says.
pub const NEVER_RUN: &str = "Never run";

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
fn badge(ui: &mut Ui, theme: &Theme, word: &str) {
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
        ui.painter()
            .circle_filled(rect.center(), 5.0, theme.status(word));
        ui.label(egui::RichText::new(word).color(theme.status(word)));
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
        let status = text(item, &["status", "state"]).unwrap_or("unknown");
        ui.horizontal_wrapped(|ui| {
            ui.label(egui::RichText::new(format!("{}:", item_title(item))).color(theme.text));
            badge(ui, theme, status);
            if let Some(now) = text(item, &["now", "activity"]) {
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
        match last_status(item) {
            Some(status) => badge(ui, theme, status),
            None => {
                ui.label(egui::RichText::new(NEVER_RUN).color(theme.text_tertiary));
            }
        }
        ViewResponse::default()
    }
}

#[cfg(test)]
mod tests;
