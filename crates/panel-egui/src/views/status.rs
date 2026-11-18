//! `view.agent_status` and `view.command`: small status views over one
//! item. They show state, never act: a Run button is `ctl.run`'s.

use std::sync::Arc;

use egui::{Galley, Sense, Ui, vec2};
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

/// `view.command`: a command's title, what it runs, how it last went and
/// the end of what it said.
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
        let reported = action::find(actions, &ActionKey::command(&item.key));
        let last = item.fields.get("last_run").filter(|run| run.is_object());
        let live = reported.is_some_and(|action| action.state.is_live());
        // How it goes, in a block of one height whatever it says, so the
        // card (and the pane the split sizes by it) stays put when a run
        // starts, ends or says its errors.
        let height = outcome_height(theme, ui.spacing());
        ui.allocate_ui(vec2(ui.available_width(), height), |ui| {
            ui.set_min_height(height);
            ui.set_width(ui.available_width());
            // Every state takes a status row and a caption row, so two cards
            // side by side keep their outputs and buttons level.
            match (reported, last, last_status(item)) {
                (Some(action), _, _) if action.state.is_live() => {
                    live_line(ui, theme, &action.state);
                    // Which of its steps it is on, whole on hover.
                    let step = action.step.as_ref().map(panel_spec::RunStep::words);
                    let step = step.unwrap_or_default();
                    let row = caption_row(ui, theme, &step);
                    if !step.is_empty() {
                        row.on_hover_text(step);
                    }
                }
                // Its record says how its newest run went, whole.
                (_, Some(last), _) => last_run(ui, theme, last),
                // Ended a moment ago: how, with why it failed on hover.
                (Some(action), None, _) => {
                    let state = &action.state;
                    let why = match state {
                        ActionState::Failed { reason } => reason.as_str(),
                        _ => state.word(),
                    };
                    let said = action.said.as_str();
                    let words = if said.is_empty() { state.word() } else { said };
                    status_line(ui, theme, state.word(), words).on_hover_text(why);
                    caption_row(ui, theme, "");
                }
                (None, None, Some(status)) => {
                    badge(ui, theme, status);
                    caption_row(ui, theme, "");
                }
                (None, None, None) => {
                    ui.label(egui::RichText::new(NEVER_RUN).color(theme.text_tertiary));
                    caption_row(ui, theme, "");
                }
            }
        });
        // The end of what it said, under its status, failed or not, with
        // no click (issue #268: it sat behind a button, and a log pane
        // showed the item's changes instead). While a run goes, what it
        // printed so far as it arrives (issue #284); dimmed until it
        // prints, the last run's.
        let printing = reported
            .filter(|_| live)
            .map(|action| action.output.as_str())
            .filter(|output| said_something(output));
        let shown = match printing {
            Some(text) => Shown::Live(text),
            None => Shown::Last { last, dim: live },
        };
        output(ui, cx, shown);
        ViewResponse::default()
    }
}

/// A row of a card: a line of `size` text and the space under it.
fn row(size: f32) -> f32 {
    size + 6.0
}

/// The height of a command card's outcome block: its status row and the
/// caption under it. The same whether the command never ran, runs now or
/// ended, so what arrives never moves the card's edges or the panes
/// around it.
pub fn outcome_height(theme: &Theme, spacing: &egui::style::Spacing) -> f32 {
    // A status row is as tall as a row of controls (its dot and words
    // sit in one), whichever of the two is taller.
    let status = spacing.interact_size.y.max(theme.body_size * LINE);
    status + theme.caption_size * LINE + 2.0 * spacing.item_spacing.y
}

/// A line of text's height, as a share of its size.
const LINE: f32 = 1.4;

/// How many lines of a run's output its card shows before it scrolls:
/// the end of it, where a build or a check says how it went.
pub const OUTPUT_LINES: usize = 8;

/// The height of a command card's output: [`OUTPUT_LINES`] lines, whatever
/// it holds, so lines that arrive fill it, never grow it.
pub fn output_height(theme: &Theme) -> f32 {
    OUTPUT_LINES as f32 * row(theme.mono_size)
}

/// What the output block of a command that never said anything says.
pub const NO_OUTPUT: &str = "Its output shows here once it runs.";
/// What the output block of a run that said nothing says.
pub const SAID_NOTHING: &str = "It printed nothing.";

/// What the output block of a command running that has printed nothing
/// yet, with no earlier output to show, says.
pub const RUNNING_NO_OUTPUT: &str = "Running. Nothing printed yet.";

/// The error lines `last` says it printed.
fn error_lines(last: Option<&Value>) -> Vec<&str> {
    last.and_then(|last| last.get("errors"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect()
}

/// Whether `log` has something to read: more than blank lines.
fn said_something(log: &str) -> bool {
    !log.trim().is_empty()
}

/// `last`'s log, when it printed any.
fn printed(last: Option<&Value>) -> Option<&str> {
    last.and_then(|last| last.get("log"))
        .and_then(Value::as_str)
        .filter(|log| said_something(log))
}

/// What the output block shows: what a run going has printed so far
/// ([`panel_spec::Action::output`]), or how the last run ended (`last`),
/// `dim` while a new run goes that has printed nothing yet.
#[derive(Debug, Clone, Copy)]
enum Shown<'a> {
    /// What the run going printed so far.
    Live(&'a str),
    /// The last run's record.
    Last {
        /// Its `last_run`, when it ran.
        last: Option<&'a Value>,
        /// Whether a new run goes.
        dim: bool,
    },
}

/// What the output block of `shown` is drawn from, `width` wide: the text
/// a run going printed so far; or the run it is (its item and when it
/// ended), how much it said and whether it is dimmed. It is laid out again
/// only when one of those changes.
fn output_key(shown: Shown<'_>, width: f32) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    width.to_bits().hash(&mut hasher);
    match shown {
        // Its length alone stays the same once its tail is full and rolls.
        Shown::Live(text) => text.hash(&mut hasher),
        Shown::Last { last, dim } => {
            let field = |name: &str| last.and_then(|last| last.get(name)).and_then(Value::as_str);
            (field("run"), field("ended"), printed(last).map(str::len)).hash(&mut hasher);
            (error_lines(last).len(), dim).hash(&mut hasher);
        }
    }
    hasher.finish()
}

/// The output block of `shown`, scrolled to its end in a block
/// [`output_height`] tall: what a run going printed so far, in the usual
/// colors; else the end of the last run's output (its `log`, else its
/// error lines), each error line in the error color, all dimmed while a
/// new run goes that has printed nothing yet. It is laid out once per text
/// and width ([`output_key`]), not on every frame.
fn output(ui: &mut Ui, cx: &ViewCx<'_>, shown: Shown<'_>) {
    let theme = cx.theme;
    let (last, dim) = match shown {
        Shown::Live(_) => (None, false),
        Shown::Last { last, dim } => (last, dim),
    };
    let height = output_height(theme);
    egui::Frame::new()
        .fill(theme.inset)
        .corner_radius(theme.radius / 2)
        .inner_margin(egui::Margin::same(theme.gap as i8))
        .show(ui, |ui| {
            egui::ScrollArea::vertical()
                .id_salt(cx.id.with("output"))
                .max_height(height)
                .min_scrolled_height(height)
                .auto_shrink([false, false])
                .stick_to_bottom(true)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let errors = error_lines(last);
                    let live = match shown {
                        Shown::Live(text) => Some(text),
                        Shown::Last { .. } => None,
                    };
                    if live.is_none() && printed(last).is_none() && errors.is_empty() {
                        let empty = match (dim, last.is_some()) {
                            (true, _) => RUNNING_NO_OUTPUT,
                            (false, true) => SAID_NOTHING,
                            (false, false) => NO_OUTPUT,
                        };
                        ui.label(egui::RichText::new(empty).color(theme.text_tertiary));
                        return;
                    }
                    let width = ui.available_width();
                    let key = output_key(shown, width);
                    let id = cx.id.with("output-galley");
                    let kept: Option<(u64, Arc<Galley>)> = ui.data(|data| data.get_temp(id));
                    let galley = match kept {
                        Some((at, galley)) if at == key => galley,
                        _ => {
                            let log = live
                                .or(printed(last))
                                .map_or_else(|| errors.join("\n"), str::to_owned);
                            let mut job = output_job(theme, &log, &errors, dim);
                            job.wrap.max_width = width;
                            let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
                            ui.data_mut(|data| data.insert_temp(id, (key, galley.clone())));
                            galley
                        }
                    };
                    ui.add(egui::Label::new(galley));
                });
        });
}

/// `log` as one block of text in the code font: each line it said as an
/// error (one of `errors`, which may be cut short: a line that starts
/// with one) in the error color, the rest secondary, all tertiary when
/// `dim`.
fn output_job(theme: &Theme, log: &str, errors: &[&str], dim: bool) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    let lines: Vec<&str> = log.lines().collect();
    for (at, line) in lines.iter().enumerate() {
        let said = line.trim();
        let error = errors.iter().any(|error| said.starts_with(error));
        let color = match (dim, error) {
            (true, _) => theme.text_tertiary,
            (false, true) => theme.error,
            (false, false) => theme.text_secondary,
        };
        let format = egui::TextFormat::simple(theme.mono(), color);
        let end = if at + 1 < lines.len() { "\n" } else { "" };
        job.append(&format!("{line}{end}"), 0.0, format);
    }
    job
}

/// How a run that ended `status` saying `errors` reads on its card when
/// its record says nothing more: a failure with error lines says how many
/// ("Failed: 3 error lines", its exit code 0 or not); anything else its
/// status.
pub fn status_words(status: &str, errors: usize) -> String {
    match (status, errors) {
        ("failed", 1) => "Failed: 1 error line".to_owned(),
        ("failed", 2..) => format!("Failed: {errors} error lines"),
        (status, _) => status.to_owned(),
    }
}

/// A status row: a dot in `status`'s color, then `words` in it, cut to
/// the card's width (the whole line on hover).
fn status_line(ui: &mut Ui, theme: &Theme, status: &str, words: &str) -> egui::Response {
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
        ui.painter()
            .circle_filled(rect.center(), 5.0, theme.status(status));
        let text = egui::RichText::new(words).color(theme.status(status));
        ui.add(egui::Label::new(text).truncate())
    })
    .inner
}

/// A command's `last_run`: what happened in a line (its `said`, else its
/// status, [`status_words`]), then its exit code, when it ended and how
/// many errors it said (each one on hover).
fn last_run(ui: &mut Ui, theme: &Theme, last: &Value) {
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
    let words = match last.get("said").and_then(Value::as_str) {
        Some(said) if !said.is_empty() => said.to_owned(),
        _ => status_words(status, errors.len()),
    };
    status_line(ui, theme, status, &words).on_hover_text(&words);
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
    // Cut to the card's width, so its outcome block keeps its height: the
    // whole line, and every error line, on hover.
    let caption = said.join(" · ");
    let row = caption_row(ui, theme, &caption);
    if !caption.is_empty() {
        let mut hover = vec![caption];
        hover.extend(errors.iter().map(|line| (*line).to_owned()));
        row.on_hover_text(hover.join("\n"));
    }
}

/// The caption row under a command's status: `text`, cut to the card's width, or an empty row of
/// the same height when it says nothing.
fn caption_row(ui: &mut Ui, theme: &Theme, text: &str) -> egui::Response {
    let text = if text.is_empty() { " " } else { text };
    let text = egui::RichText::new(text)
        .size(theme.caption_size)
        .color(theme.text_secondary);
    ui.add(egui::Label::new(text).truncate())
}

#[cfg(test)]
mod tests;
