//! `ctl.invoke` and `ctl.run`: asking an agent, and running a command.
//!
//! Both only ask. `ctl.invoke` returns an [`InvokeRequest`] (the agent,
//! the prompt, its items and slot, and the region) and `ctl.run` a
//! [`RunRequest`]; neither mutates, and neither starts anything: the host
//! does, from this one user gesture, behind its own approvals.
//!
//! - **Context.** An agent button with an `item` param has a fixed
//!   context: that key, or what the `$selection` it names holds
//!   ([`InvokeRequest::only`]); so does one on a component bound to one
//!   item (by key or by a selection), which is that item, so the button in
//!   a view and the one in the header do the same work. With a `slot`, the
//!   run remakes that part of the item and may change nothing else;
//!   without one, the item is what the run works from, and the request
//!   says what it changes. A fixed context with no item (its selection is
//!   empty) is off until one is picked. Without a fixed context, it asks
//!   about what its component is bound to, with a `slice` selection's
//!   items; with none of those (a header button, an empty list), it asks
//!   with no item, and the agent works from the request (makes new ones,
//!   or works on the project).
//! - **Prompt.** A preset `prompt` starts in one click. Without one, the
//!   click asks for it first: a field (its placeholder the `hint`) with
//!   Start and Cancel.
//! - **Live state.** Each button reads its work's state from the host
//!   ([`crate::ViewHost::actions`], by its [`ActionKey`]): while it is
//!   waiting or going the button is off, with a spinner or a caption and a
//!   Stop beside it; once it ended it is on again, saying how it went for
//!   as long as the host reports it. A press shows as starting at once,
//!   until the host has heard of it, so a double click asks once.
//! - **Can't run.** A button whose agent no model runs
//!   ([`crate::ViewHost::agent_unavailable`]), or whose command's program
//!   isn't there ([`crate::ViewHost::command_unavailable`]), is off with
//!   why, and a Check again beside it asks the host to look again.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use egui::Ui;
use panel_spec::action::{self, ActionKey, ActionState};
use panel_spec::slice::{ModelSlice, ViewState};
use panel_spec::{ItemRef, Source};
use serde_json::{Value, json};

use crate::controls::{self, ButtonStyle};
use crate::fields::humanize;
use crate::pack::{
    ControllerPack, InvokeRequest, PackCx, PackOutput, RunRequest, bound_items, single_item,
};
use crate::packs::{pack_state, reason};

/// What the ask button says when the pack names no label: `Ask Brand Asset Maker`, say.
pub const ASK: &str = "Ask";
/// What the run button says when the pack names no label.
pub const RUN: &str = "Run";
/// Why a disabled ask button is off when its selection is empty and the
/// selection names no kind.
pub const SELECT_ONE: &str = "Select one first";
/// Why an agent button is off when no model the user set up runs it, or a
/// run button when its command's program isn't there.
pub const CANT_RUN: &str = "Can't run";
/// What asks again whether an agent or a command that can't run can now.
pub const CHECK_AGAIN: &str = "Check again";
/// Why a disabled run button is off.
pub const NOTHING_TO_RUN: &str = "No command to run";
/// The asked-for prompt's placeholder when the pack names no `hint`.
pub const WHAT: &str = "What should it do?";
/// The button that sends the asked-for prompt.
pub const START: &str = "Start";
/// The button that puts the asked-for prompt away.
pub const CANCEL: &str = "Cancel";
/// The button beside a running one that stops its work.
pub const STOP: &str = "Stop";
/// What a button whose work is going says.
pub const RUNNING: &str = "Running…";
/// What a pressed button says until the host has heard of it.
pub const STARTING: &str = "Starting…";
/// What a command button waiting on its approval says.
pub const WAITING_APPROVAL: &str = "Waiting for approval above";
/// What an agent button waiting on the user says.
pub const WAITING_YOU: &str = "Waiting for you in the conversation";
/// What a button whose work ended well says.
pub const DONE: &str = "Done";
/// What a button whose work ended badly says (the reason on hover).
pub const FAILED: &str = "Failed";
/// What a button whose work was stopped says.
pub const STOPPED: &str = "Stopped";

/// How long a press shows as starting when the host never hears of it.
pub const PRESS_TIMEOUT: Duration = Duration::from_secs(15);

/// `ctl.invoke`: ask an agent to work on what the panel shows.
pub struct Invoke;

/// `ctl.run`: run the bound command item.
pub struct Run;

/// Now, in milliseconds since the Unix epoch.
pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_millis() as u64)
}

/// Where the work keyed `key` stands, as this pack shows it: starting
/// while a press it made is not heard of yet (forgotten once the host
/// reports it, or after [`PRESS_TIMEOUT`]), else what the host reports.
pub fn live_state(cx: &PackCx<'_>, state: &mut ViewState, key: &ActionKey) -> Option<ActionState> {
    let actions = cx.host.actions();
    let reported = action::find(&actions, key);
    let draft = pack_state(state, cx);
    let wanted = serde_json::to_value(key).unwrap_or_default();
    let pressed = draft
        .get("pressed")
        .filter(|pressed| pressed["key"] == wanted)
        .and_then(|pressed| pressed["at"].as_u64());
    let fresh = pressed.filter(|at| {
        let heard = reported.is_some_and(|action| action.since_ms >= *at);
        let waited = now_ms().saturating_sub(*at) >= PRESS_TIMEOUT.as_millis() as u64;
        !heard && !waited
    });
    if fresh.is_some() {
        return Some(ActionState::Starting);
    }
    if pressed.is_some() {
        draft["pressed"] = Value::Null;
    }
    reported.map(|action| action.state.clone())
}

/// Note a press of the button keyed `key`, now.
pub fn pressed(cx: &PackCx<'_>, state: &mut ViewState, key: &ActionKey) {
    let draft = pack_state(state, cx);
    draft["pressed"] = json!({"key": key, "at": now_ms()});
}

/// What drawing a button with its live state came to.
struct Drawn {
    /// It was pressed (it was on).
    pressed: bool,
    /// Its Stop was pressed.
    stop: bool,
}

/// Whose button it is, for what it says while its work waits or goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Whose {
    /// An agent's: it waits on the user in the conversation.
    Agent,
    /// A command's in the header, or naming its command: it waits on its
    /// approval.
    Command,
    /// A command's on the command's own view, which says how it goes: the
    /// button only says that it is starting.
    Shown,
}

/// The button `label` (off with `missing` as its reason when that says
/// why), with its work's `live` state beside it: a spinner while it
/// starts or goes, a caption while it waits, Stop while there is
/// something to stop, and how it ended once it did.
fn live_button(
    ui: &mut Ui,
    cx: &PackCx<'_>,
    (label, missing): (&str, Option<&str>),
    live: Option<&ActionState>,
    whose: Whose,
) -> Drawn {
    let theme = cx.theme;
    let going = live.is_some_and(ActionState::is_live);
    let mut drawn = Drawn {
        pressed: false,
        stop: false,
    };
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = theme.gap;
        let on = missing.is_none() && !going;
        let press = controls::button(ui, label, ButtonStyle::Primary, on);
        drawn.pressed = press.clicked() && on;
        let caption = |ui: &mut Ui, text: &str, color| {
            ui.label(
                egui::RichText::new(text)
                    .size(theme.caption_size)
                    .color(color),
            )
        };
        match (live, whose) {
            (Some(ActionState::Starting), _) => {
                controls::spinner(ui, theme.body_size + 2.0, theme.pending);
                caption(ui, STARTING, theme.text_secondary);
                ui.ctx().request_repaint_after(Duration::from_millis(250));
            }
            (_, Whose::Shown) | (None, _) => {}
            (Some(ActionState::Running), _) => {
                controls::spinner(ui, theme.body_size + 2.0, theme.pending);
                caption(ui, RUNNING, theme.text_secondary);
            }
            (Some(ActionState::Waiting), Whose::Command) => {
                caption(ui, WAITING_APPROVAL, theme.warn);
            }
            (Some(ActionState::Waiting), _) => {
                caption(ui, WAITING_YOU, theme.warn);
            }
            (Some(ActionState::Done), _) => {
                caption(ui, DONE, theme.ok);
            }
            (Some(ActionState::Failed { reason }), _) => {
                caption(ui, FAILED, theme.error).on_hover_text(reason);
            }
            (Some(ActionState::Stopped), _) => {
                caption(ui, STOPPED, theme.text_tertiary);
            }
        }
        let stoppable = matches!(live, Some(ActionState::Running | ActionState::Waiting));
        if stoppable {
            drawn.stop = controls::button(ui, STOP, ButtonStyle::Secondary, true).clicked();
        }
        if let (Some(why), false) = (missing, going) {
            reason(ui, cx, why);
        }
    });
    drawn
}

/// The one item `cx`'s component is bound to, when it is bound to one (by
/// key or by a selection): its key, or the selection's name as `$name`.
fn bound_one<'a>(cx: &'a PackCx<'_>) -> Option<&'a ItemRef> {
    match &cx.binding?.source {
        Source::Item(item) => Some(item),
        _ => None,
    }
}

/// The items an agent button works on, and whether its context is fixed:
/// its `item` (a key, or what its `$selection` holds); else, on a
/// component bound to one item, that item, so a button in the view and
/// one in the header naming the same item and `slot` do the same work;
/// else what its component is bound to and its `slice` selection's items.
fn subject(cx: &PackCx<'_>, state: &ViewState, slice: &ModelSlice) -> (Vec<String>, bool) {
    if let Some(item) = cx.attached.param_str("item") {
        let items = match item.strip_prefix('$') {
            Some(name) => state.selected(name).to_vec(),
            None => vec![item.to_owned()],
        };
        return (items, true);
    }
    if bound_one(cx).is_some() {
        return (bound_items(slice), true);
    }
    let named = cx
        .attached
        .param_str("slice")
        .and_then(|name| name.strip_prefix('$'));
    // A header button has no binding of its own, only the selection.
    let mut items = bound_items(slice);
    for key in named.map_or(&[][..], |name| state.selected(name)) {
        if !items.contains(key) {
            items.push(key.clone());
        }
    }
    (items, false)
}

/// Why a fixed-context button with no item is off: its selection (its
/// own `item`'s, or its component's binding's) names a kind ("Select a
/// sprite first") or doesn't.
fn select_first(cx: &PackCx<'_>) -> String {
    let bound = match bound_one(cx) {
        Some(ItemRef::Selection(name)) => Some(name.as_str()),
        _ => None,
    };
    let kind = cx
        .attached
        .param_str("item")
        .and_then(|item| item.strip_prefix('$'))
        .or(bound)
        .and_then(|name| cx.decls.get(name))
        .and_then(|decl| decl.kind.as_deref());
    match kind {
        Some(kind) => format!("Select a {} first", humanize(kind).to_lowercase()),
        None => SELECT_ONE.to_owned(),
    }
}

impl ControllerPack for Invoke {
    fn id(&self) -> &'static str {
        "ctl.invoke"
    }

    fn has_affordances(&self, _cx: &PackCx<'_>, _slice: &ModelSlice) -> bool {
        true
    }

    fn affordances(
        &self,
        ui: &mut Ui,
        cx: &PackCx<'_>,
        state: &mut ViewState,
        slice: &ModelSlice,
    ) -> PackOutput {
        let mut out = PackOutput::default();
        let agent = cx
            .attached
            .param_str("agent")
            .unwrap_or_default()
            .to_owned();
        let region = cx
            .attached
            .param_str("slice")
            .and_then(|name| name.strip_prefix('$'))
            .and_then(|name| state.region(name).cloned());
        let (items, only) = subject(cx, state, slice);
        let preset = cx.attached.param_str("prompt");
        let label = cx
            .attached
            .param_str("label")
            .map_or_else(|| format!("{ASK} {}", humanize(&agent)), str::to_owned);
        let request = InvokeRequest {
            agent: agent.clone(),
            prompt: preset.unwrap_or_default().to_owned(),
            items,
            slot: cx.attached.param_str("slot").map(str::to_owned),
            only,
            region,
            halo: cx.attached.params.get("halo").and_then(Value::as_f64),
            pieces: cx.attached.param_str("pieces").map(str::to_owned),
        };
        let key = request.key();
        let live = live_state(cx, state, &key);
        let unavailable = cx.host.agent_unavailable(&agent);
        let missing = if agent.is_empty() {
            Some("This button names no agent".to_owned())
        } else if let Some(why) = &unavailable {
            Some(format!("{CANT_RUN}: {why}"))
        } else if request.items.is_empty() && only {
            Some(select_first(cx))
        } else {
            None
        };
        let draft = pack_state(state, cx);
        let asking = draft.get("asking").and_then(Value::as_bool) == Some(true);
        let mut typed = draft
            .get("prompt")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let mut send = None;
        let mut asking_now = asking;
        // The question opens where the button was, in a pane that may
        // scroll on its own: the frame it opens, it is scrolled into view.
        let reveal = draft.get("reveal").and_then(Value::as_bool) == Some(true);
        let mut reveal_now = false;
        if asking && missing.is_none() {
            let block = ui.vertical(|ui| {
                let hint = cx.attached.param_str("hint").unwrap_or(WHAT);
                controls::text_field(ui, cx.id.with("prompt"), "", hint, true, &mut typed);
                ui.horizontal(|ui| {
                    let ready = !typed.trim().is_empty();
                    if controls::button(ui, START, ButtonStyle::Primary, ready).clicked() && ready {
                        send = Some(typed.trim().to_owned());
                        asking_now = false;
                        typed.clear();
                    }
                    if controls::button(ui, CANCEL, ButtonStyle::Plain, true).clicked() {
                        asking_now = false;
                    }
                });
            });
            if reveal {
                block.response.scroll_to_me(None);
            }
        } else {
            let shown = (label.as_str(), missing.as_deref());
            let drawn = live_button(ui, cx, shown, live.as_ref(), Whose::Agent);
            if drawn.pressed {
                match preset {
                    Some(prompt) => send = Some(prompt.to_owned()),
                    None => {
                        asking_now = true;
                        reveal_now = true;
                    }
                }
            }
            if drawn.stop {
                out.stop = Some(key.clone());
            }
            // Once a model is connected, a press asks again; nothing starts.
            // One Check again an agent, however many of its buttons can't.
            let check = unavailable.is_some()
                && first_this_pass(ui, &agent)
                && controls::button(ui, CHECK_AGAIN, ButtonStyle::Secondary, true).clicked();
            if check {
                out.recheck = Some(agent.clone());
            }
        }
        let draft = pack_state(state, cx);
        draft["prompt"] = json!(typed);
        draft["asking"] = json!(asking_now);
        draft["reveal"] = json!(reveal_now);
        if let Some(prompt) = send {
            pressed(cx, state, &key);
            out.invoke = Some(InvokeRequest { prompt, ..request });
        }
        out
    }
}

/// Whether this is the first button of `agent` to ask in this pass of
/// the frame (a panel's buttons draw in one pass, top to bottom).
fn first_this_pass(ui: &Ui, agent: &str) -> bool {
    let key = egui::Id::NULL.with((CHECK_AGAIN, agent));
    let pass = ui.ctx().cumulative_pass_nr();
    ui.ctx().data_mut(|data| {
        let before: Option<u64> = data.get_temp(key);
        data.insert_temp(key, pass);
        before != Some(pass)
    })
}

impl ControllerPack for Run {
    fn id(&self) -> &'static str {
        "ctl.run"
    }

    fn has_affordances(&self, _cx: &PackCx<'_>, _slice: &ModelSlice) -> bool {
        true
    }

    fn affordances(
        &self,
        ui: &mut Ui,
        cx: &PackCx<'_>,
        state: &mut ViewState,
        slice: &ModelSlice,
    ) -> PackOutput {
        let mut out = PackOutput::default();
        let target = cx
            .attached
            .param_str("command")
            .map(str::to_owned)
            .or_else(|| single_item(slice).map(|(item, _)| item.key.clone()));
        let label = cx.attached.param_str("label").unwrap_or(RUN);
        let key = ActionKey::command(target.as_deref().unwrap_or_default());
        let live = target.as_ref().and_then(|_| live_state(cx, state, &key));
        let unavailable = target
            .as_deref()
            .and_then(|command| cx.host.command_unavailable(command));
        let missing = match (&target, &unavailable) {
            (None, _) => Some(NOTHING_TO_RUN.to_owned()),
            (Some(_), Some(why)) => Some(format!("{CANT_RUN}: {why}")),
            (Some(_), None) => None,
        };
        // Run on its own command's view, the view says how it goes.
        let whose = match cx.attached.param_str("command") {
            Some(_) => Whose::Command,
            None => Whose::Shown,
        };
        let shown = (label, missing.as_deref());
        let drawn = live_button(ui, cx, shown, live.as_ref(), whose);
        // Once its program is there, a press asks again; nothing runs.
        let check = unavailable.is_some()
            && controls::button(ui, CHECK_AGAIN, ButtonStyle::Secondary, true).clicked();
        if check {
            out.recheck.clone_from(&target);
        }
        if let (true, Some(command)) = (drawn.pressed, target) {
            pressed(cx, state, &key);
            out.run = Some(RunRequest {
                command,
                component: String::new(),
            });
        }
        if drawn.stop {
            out.stop = Some(key);
        }
        out
    }
}

#[cfg(test)]
mod tests;
