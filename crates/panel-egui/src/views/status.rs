//! `view.agent_status` and `view.command`: small status views over one
//! item. They show state, never act: a Run button is `ctl.run`'s.

use egui::{Sense, Ui, vec2};
use panel_spec::action::{self, ActionKey, ActionState};
use panel_spec::slice::{ModelSlice, SliceItem};
use serde_json::Value;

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
/// What an agent with nothing going says: it is there to ask.
pub const READY: &str = "ready";
/// What an agent no model the user set up can run says.
pub const CANT_RUN: &str = "can't run";
/// What an item that says nothing of where it stands shows.
pub const UNKNOWN: &str = "unknown";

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
        let (status, now, why) = agent_words(cx, item);
        ui.horizontal_wrapped(|ui| {
            ui.label(egui::RichText::new(format!("{}:", item_title(item))).color(theme.text));
            let badge = badge(ui, theme, &status);
            if let Some(why) = why {
                badge.on_hover_text(why);
            }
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

/// Where the agent `item` stands, as its badge's word, what it is doing,
/// and why it failed (on hover): what one of this panel's buttons has
/// going for it; else its newest task, from wherever it was started
/// (idle once that ended well or was stopped; once it failed, which task
/// that was, by its title), unless it can't run now
/// ([`CANT_RUN`], and why); else what the item says (an agent still being
/// set up, say); else, for an agent there to ask, [`READY`].
fn agent_words(cx: &ViewCx<'_>, item: &SliceItem) -> (String, Option<String>, Option<String>) {
    let agent = item.key.strip_prefix("agent/").unwrap_or(&item.key);
    let actions = cx.host.actions();
    let working = actions
        .iter()
        .find(|action| action.state.is_live() && action.key.agent_id() == Some(agent));
    if let Some(action) = working {
        let now = format!("Working on {}", action.key.items.join(", "));
        let now = (!action.key.items.is_empty()).then_some(now);
        return (action.state.word().to_owned(), now, None);
    }
    let said = || text(item, &["now", "activity"]).map(str::to_owned);
    let state = cx.host.agent_state(agent);
    // An agent that can't run says why, unless its work goes on.
    if !state.as_ref().is_some_and(ActionState::is_live)
        && let Some(why) = cx.host.agent_unavailable(agent)
    {
        return (CANT_RUN.to_owned(), Some(why.clone()), Some(why));
    }
    match state {
        // Which task failed: the agent's newest may be about other items
        // than this panel's (a tileset's, on a characters panel).
        Some(ActionState::Failed { reason }) => {
            let which = cx
                .host
                .agent_last_task(agent)
                .map(|title| format!("{title} failed"));
            ("failed".to_owned(), which.or_else(said), Some(reason))
        }
        Some(ActionState::Done | ActionState::Stopped) => (READY.to_owned(), said(), None),
        Some(state) => (state.word().to_owned(), said(), None),
        None => {
            let fallback = if item.kind == "agent" { READY } else { UNKNOWN };
            let status = text(item, &["status", "state"]).unwrap_or(fallback);
            (status.to_owned(), said(), None)
        }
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
        state: &mut ComponentState,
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
        // What it runs, whole: wrapped in the card, never cut at its edge
        // (live run 13's two Godot checks read alike, cut).
        let argv = argv_summary(item);
        if !argv.is_empty() {
            let text = egui::RichText::new(argv)
                .font(theme.mono())
                .color(theme.text_secondary);
            ui.add(egui::Label::new(text).wrap());
        }
        let actions = cx.host.actions();
        let reported = action::find(&actions, &ActionKey::command(&item.key));
        let last = item.fields.get("last_run").filter(|run| run.is_object());
        // How it goes, in a block of one height whatever it says, so the
        // card (and the pane the split sizes by it) stays put when a run
        // starts, ends or says its errors: what runs past it scrolls.
        let height = outcome_height(theme);
        let mut log = None;
        egui::ScrollArea::vertical()
            .id_salt(cx.id.with("outcome"))
            .max_height(height)
            .min_scrolled_height(height)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                match (reported.map(|action| &action.state), last_status(item)) {
                    (Some(state), _) if state.is_live() => {
                        live_line(ui, theme, state);
                        return;
                    }
                    // Its record says how its newest run went, whole.
                    _ if last.is_some() => {}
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
                if let Some(last) = last {
                    log = last_run(ui, theme, last, state);
                }
            });
        if let Some(log) = log {
            run_log(ui, cx, theme, log);
        }
        ViewResponse::default()
    }
}

/// A row of a card: a line of `size` text and the space under it.
fn row(size: f32) -> f32 {
    size + 6.0
}

/// The height of a command card's outcome block: its status row, the
/// caption under it, [`SHOWN_ERRORS`] lines of errors and the row of the
/// log's button. The same whether the command never ran, runs now or
/// ended saying its errors, so what arrives never moves the card's edges
/// or the panes around it.
pub fn outcome_height(theme: &Theme) -> f32 {
    row(theme.body_size)
        + row(theme.caption_size)
        + SHOWN_ERRORS as f32 * row(theme.mono_size)
        + BUTTON_ROW
}

/// The height the log's button takes in the outcome block.
pub const BUTTON_ROW: f32 = 28.0;

/// A run's log on its card, [`LOG_HEIGHT`] tall whatever it holds and
/// scrolled to its end: lines that arrive fill it, never grow it.
fn run_log(ui: &mut Ui, cx: &ViewCx<'_>, theme: &Theme, log: &str) {
    egui::ScrollArea::vertical()
        .id_salt(cx.id.with("log"))
        .max_height(LOG_HEIGHT)
        .min_scrolled_height(LOG_HEIGHT)
        .auto_shrink([false, false])
        .stick_to_bottom(true)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let text = egui::RichText::new(log)
                .font(theme.mono())
                .color(theme.text_secondary);
            ui.add(egui::Label::new(text).wrap());
        });
}

/// How many of a run's error lines a command's card shows; the rest are
/// on hover.
pub const SHOWN_ERRORS: usize = 3;

/// What the button that shows a run's whole log says.
pub const SHOW_LOG: &str = "Show the log";
/// What the button that hides it again says.
pub const HIDE_LOG: &str = "Hide the log";
/// The tallest a run's log shown on its card gets before it scrolls.
pub const LOG_HEIGHT: f32 = 220.0;

/// How a run that ended `status` saying `errors` reads on its card: a
/// failure with error lines says how many ("Failed: 3 error lines", its
/// exit code 0 or not); anything else its status.
pub fn status_words(status: &str, errors: usize) -> String {
    match (status, errors) {
        ("failed", 1) => "Failed: 1 error line".to_owned(),
        ("failed", 2..) => format!("Failed: {errors} error lines"),
        (status, _) => status.to_owned(),
    }
}

/// A command's `last_run`: its status ([`status_words`]), its exit code,
/// when it ended and how many errors it said, then the first
/// [`SHOWN_ERRORS`] of them (each whole, wrapped) and how many more (every
/// one on hover), and the button that shows its log on the card
/// ([`SHOW_LOG`]): the log to show, when it is shown.
fn last_run<'a>(
    ui: &mut Ui,
    theme: &Theme,
    last: &'a Value,
    state: &mut ComponentState,
) -> Option<&'a str> {
    let errors: Vec<&str> = last
        .get("errors")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    let status = last
        .get("status")
        .and_then(Value::as_str)
        .unwrap_or("ended");
    let words = status_words(status, errors.len());
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
        ui.painter()
            .circle_filled(rect.center(), 5.0, theme.status(status));
        ui.label(egui::RichText::new(words).color(theme.status(status)));
    });
    let mut said = Vec::new();
    if let Some(code) = last.get("exit").and_then(Value::as_i64) {
        said.push(format!("exit {code}"));
    }
    if let Some(ended) = last.get("ended").and_then(Value::as_str) {
        said.push(crate::views::log::when(ended));
    }
    match errors.len() {
        0 => {}
        1 => said.push("1 error".to_owned()),
        n => said.push(format!("{n} errors")),
    }
    if !said.is_empty() {
        ui.label(
            egui::RichText::new(said.join(" · "))
                .size(theme.caption_size)
                .color(theme.text_secondary),
        );
    }
    for line in errors.iter().take(SHOWN_ERRORS) {
        let text = egui::RichText::new(*line)
            .font(theme.mono())
            .color(theme.error);
        ui.add(egui::Label::new(text).wrap());
    }
    let more = errors.len().saturating_sub(SHOWN_ERRORS);
    if more > 0 {
        ui.label(
            egui::RichText::new(format!("{more} more on hover"))
                .size(theme.caption_size)
                .color(theme.text_tertiary),
        )
        .on_hover_text(errors.join("\n"));
    }
    let log = last
        .get("log")
        .and_then(Value::as_str)
        .filter(|log| !log.is_empty())?;
    let shown = state.get("log").and_then(Value::as_bool).unwrap_or(false);
    let label = if shown { HIDE_LOG } else { SHOW_LOG };
    let style = crate::controls::ButtonStyle::Plain;
    if crate::controls::button(ui, label, style, true).clicked() {
        if !state.is_object() {
            *state = Value::Object(serde_json::Map::new());
        }
        state["log"] = Value::Bool(!shown);
        return (!shown).then_some(log);
    }
    shown.then_some(log)
}

#[cfg(test)]
mod tests;
