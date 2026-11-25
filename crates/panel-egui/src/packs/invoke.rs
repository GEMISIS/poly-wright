//! `ctl.invoke` and `ctl.run`: asking an agent, and running a command.
//!
//! Both only ask. `ctl.invoke` returns an [`InvokeRequest`] (the agent,
//! the rendered prompt, its items and slot, and the region) and `ctl.run`
//! a [`RunRequest`]; neither mutates, and neither starts anything: the
//! host does, from this one user gesture, behind its own approvals.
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
//! - **Prompt.** The `prompt` param is a template ([`panel_spec::template`])
//!   rendered at the press against the button's context
//!   ([`crate::prompt`]): the item's fields, the selections, the other
//!   components. One click starts the agent; the button never asks the
//!   user anything. A template that names what the panel hasn't is an
//!   error at the press, in [`PackOutput::errors`], and nothing starts.
//! - **Request box.** With an `input` param the button has a text box
//!   above it, kept in the pack's state: what the user types is their own
//!   request, rendered where the template says `{{input}}` and sent with
//!   the press ([`InvokeRequest::typed`]). The button is off until
//!   something is typed (unless `optional`), Enter in a one-line box
//!   sends, and the box empties once the press is sent. It is how a panel
//!   lets its user say what an agent should do, where a row of buttons
//!   could only offer what its designer foresaw.
//! - **Live state.** Each button reads its work's state from the host
//!   ([`crate::ViewHost::actions`], by its [`ActionKey`]): while it is
//!   waiting or going the button is off, with a spinner or a caption and a
//!   Stop beside it; once it ended it is on again, saying how it went for
//!   as long as the host reports it. A press shows as starting at once,
//!   until the host has heard of it, so a double click asks once.
//! - **Where its agent stands.** With `status: true` (the button an
//!   arrangement's `action` area makes for an agent), the button also says
//!   where its agent stands by its newest task, wherever that was started
//!   ([`crate::ViewHost::agent_state`]), while its own work is not going:
//!   working on another task, waiting on the user, or how its last task
//!   ended, with the task's title when the host knows it and why it failed
//!   on hover. It is what `view.agent_status` shows beside an agent's
//!   name, where the button is; that view stays for the panel files that
//!   name it. The button itself stays as it is: on, and pressed as ever.
//! - **Can't run.** A button whose agent no model runs
//!   ([`crate::ViewHost::agent_unavailable`]), or whose command's program
//!   isn't there ([`crate::ViewHost::command_unavailable`]), is off with
//!   why, and a Check again beside it asks the host to look again.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use egui::Ui;
use panel_spec::action::{self, Action, ActionKey, ActionState};
use panel_spec::slice::{ModelSlice, ViewState};
use panel_spec::{ErrorCode, ItemRef, PanelError, Where, template};
use serde_json::{Value, json};

use crate::controls::{self, ButtonStyle};
use crate::fields::humanize;
use crate::pack::{ControllerPack, InvokeRequest, PackCx, PackOutput, RunRequest, single_item};
use crate::packs::{pack_state, reason};
use crate::prompt::{self, Subject};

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
/// Why an agent button with no prompt template is off (a spec the check
/// never saw).
pub const NO_PROMPT: &str = "This button has no prompt";

/// Why a button that copies an item for its agent is off while the
/// selection it copies from holds none.
pub const NOTHING_COPIED: &str = "Select what to copy first";

/// The items a button copies for its agent: its `copy` param, a key or
/// what a `$selection` holds now; `None` for a button that copies none.
fn copied(cx: &PackCx<'_>, state: &ViewState) -> Option<Vec<String>> {
    let copy = cx.attached.param_str("copy")?;
    Some(match copy.strip_prefix('$') {
        Some(name) => state.selected(name).to_vec(),
        None => vec![copy.to_owned()],
    })
}

/// Why a button with a request box is off while nothing is typed in it.
pub const TYPE_FIRST: &str = "Type a request first";
/// What a request box says while it is empty, when its spec names no
/// placeholder; also what a screen reader calls it.
pub const REQUEST_HINT: &str = "Describe what you want";

/// A button's request box, from its `input` param.
struct Input {
    /// What the box says while it is empty.
    placeholder: String,
    /// Whether it takes several lines (the default) or one.
    multiline: bool,
    /// Whether the button works with nothing typed.
    optional: bool,
}

/// The request box the button of `cx` has, when its pack has an `input`
/// param.
fn input_of(cx: &PackCx<'_>) -> Option<Input> {
    let input = cx.attached.params.get("input")?.as_object()?;
    let flag =
        |name: &str, default: bool| input.get(name).and_then(Value::as_bool).unwrap_or(default);
    Some(Input {
        placeholder: input
            .get("placeholder")
            .and_then(Value::as_str)
            .unwrap_or(REQUEST_HINT)
            .to_owned(),
        multiline: flag("multiline", true),
        optional: flag("optional", false),
    })
}

/// Draw the request box `input` of the button of `cx`, kept in the pack's
/// state between frames: what is typed in it now, and whether Enter was
/// just pressed in a one-line box (which sends, as the button does).
fn request_box(
    ui: &mut Ui,
    cx: &PackCx<'_>,
    state: &mut ViewState,
    input: &Input,
) -> (String, bool) {
    let draft = pack_state(state, cx);
    let mut text = draft
        .get("input")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let id = cx.id.with("input");
    let field = controls::text_field(ui, id, "", &input.placeholder, input.multiline, &mut text);
    let entered = !input.multiline
        && field.lost_focus()
        && ui.input(|keys| keys.key_pressed(egui::Key::Enter));
    draft["input"] = json!(text);
    (text, entered)
}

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

/// What a button that says where its agent stands says while the agent
/// works on something this button did not start, when the host knows no
/// title for it.
pub const BUSY_ELSEWHERE: &str = "Working on another task";
/// What such a button says once its agent's newest task ended well.
pub const LAST_DONE: &str = "Last task done";
/// What such a button says once its agent's newest task ended badly (the
/// reason on hover).
pub const LAST_FAILED: &str = "Last task failed";
/// What such a button says once its agent's newest task was stopped.
pub const LAST_STOPPED: &str = "Last task stopped";

/// Where a button's agent stands by its newest task, as the button says
/// it beside itself.
#[derive(Debug, Clone, PartialEq)]
struct Standing {
    /// What it says: the task's title after a word for how it stands, or a
    /// line of its own when the host knows no title.
    words: String,
    /// The color it says it in.
    tone: egui::Color32,
    /// Why it failed, shown on hover; empty when it did not.
    why: String,
    /// Whether the agent is working now: a spinner stands before it.
    working: bool,
}

/// Where the agent `agent` of the button of `cx` stands, when the button
/// is told to say (`status: true`) and the host knows: see the module
/// docs.
fn standing(cx: &PackCx<'_>, agent: &str) -> Option<Standing> {
    let told = cx.attached.params.get("status") == Some(&Value::Bool(true));
    let state = cx.host.agent_state(agent).filter(|_| told)?;
    let title = cx.host.agent_last_task(agent);
    let theme = cx.theme;
    let (word, plain, tone) = match &state {
        ActionState::Starting | ActionState::Running => {
            ("Working", BUSY_ELSEWHERE, theme.text_secondary)
        }
        ActionState::Waiting => ("Waiting for you", WAITING_YOU, theme.warn),
        ActionState::Done => (DONE, LAST_DONE, theme.ok),
        ActionState::Failed { .. } => (FAILED, LAST_FAILED, theme.error),
        ActionState::Stopped => (STOPPED, LAST_STOPPED, theme.text_tertiary),
    };
    let why = match &state {
        ActionState::Failed { reason } => reason.clone(),
        _ => String::new(),
    };
    Some(Standing {
        words: title.map_or_else(|| plain.to_owned(), |title| format!("{word}: {title}")),
        tone,
        why,
        working: matches!(state, ActionState::Starting | ActionState::Running),
    })
}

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
/// reports it, or after [`PRESS_TIMEOUT`]), else what the host reports
/// among its `actions`.
pub fn live_state(
    cx: &PackCx<'_>,
    actions: &[Action],
    state: &mut ViewState,
    key: &ActionKey,
) -> Option<ActionState> {
    let reported = action::find(actions, key);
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

/// The most characters of what a run said ([`panel_spec::Action::said`])
/// a header button shows beside it; the whole line is on hover.
pub const SAID_CHARS: usize = 80;

/// `said` cut to [`SAID_CHARS`] characters, with an ellipsis when cut.
pub fn said_short(said: &str) -> String {
    match said.char_indices().nth(SAID_CHARS) {
        Some((at, _)) => format!("{}…", said.get(..at).unwrap_or(said).trim_end()),
        None => said.to_owned(),
    }
}

/// The button `label` (off with `missing` as its reason when that says
/// why; saying `hint` on hover when it has one), with its work's `live`
/// state beside it: a spinner while it
/// starts or goes, a caption while it waits, Stop while there is
/// something to stop, and how it ended once it did, in the host's words
/// when it `said` them ("Built in 12 s"), else in one. With no work of
/// its own to show, it says where its agent stands (`standing`), when it
/// is given that.
fn live_button(
    ui: &mut Ui,
    cx: &PackCx<'_>,
    (label, hint, missing): (&str, &str, Option<&str>),
    (live, said, standing): (Option<&ActionState>, &str, Option<&Standing>),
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
        let press = match hint.is_empty() {
            true => press,
            false => press.on_hover_text(hint).on_disabled_hover_text(hint),
        };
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
            (_, Whose::Shown) => {}
            (None, _) => {
                if let Some(standing) = standing {
                    if standing.working {
                        controls::spinner(ui, theme.body_size + 2.0, theme.pending);
                    }
                    let line = caption(ui, &said_short(&standing.words), standing.tone);
                    if !standing.why.is_empty() {
                        line.on_hover_text(&standing.why);
                    }
                }
            }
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
            (Some(ActionState::Done), _) if !said.is_empty() => {
                caption(ui, &said_short(said), theme.ok).on_hover_text(said);
            }
            (Some(ActionState::Done), _) => {
                caption(ui, DONE, theme.ok);
            }
            (Some(ActionState::Failed { .. }), _) if !said.is_empty() => {
                caption(ui, &said_short(said), theme.error).on_hover_text(said);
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

/// Why a fixed-context button with no item is off: its selection (its
/// own `item`'s, or its component's binding's) names a kind ("Select a
/// sprite first") or doesn't.
pub(super) fn select_first(cx: &PackCx<'_>) -> String {
    let bound = match cx.binding.map(|binding| &binding.source) {
        Some(panel_spec::Source::Item(ItemRef::Selection(name))) => Some(name.as_str()),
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
        Some(kind) => format!(
            "Select {} first",
            crate::states::with_article(&humanize(kind).to_lowercase())
        ),
        None => SELECT_ONE.to_owned(),
    }
}

/// The prompt `template` rendered for a button working on `items`, with
/// what was `typed` in its request box when it has one (`{{input}}`), or
/// why it couldn't be, as the panel's banner says it.
fn render_prompt(
    cx: &PackCx<'_>,
    state: &ViewState,
    slice: &ModelSlice,
    template: &str,
    (items, typed): (&[String], Option<&str>),
) -> Result<String, PanelError> {
    let subject = Subject {
        host: cx.host,
        scope: cx.scope,
        decls: cx.decls,
        state,
        slice,
    };
    let mut context = subject.context(items);
    if let Some(typed) = typed {
        context["input"] = json!(typed);
    }
    template::render(template, &context).map_err(|error| {
        PanelError::new(ErrorCode::TemplateError, format!("prompt: {error}"))
            .at(Where::new().component(cx.instance).pack("ctl.invoke"))
            .expected(
                "a name the button has: item.<field>, items, selection.<name>.<field>, \
                 slot.<name>.<field>, or input when it has a request box",
            )
            .actual(template.to_owned())
    })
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
        let (items, only) = prompt::subject(cx.attached, cx.binding, state, slice);
        let copy = copied(cx, state);
        let template = cx.attached.param_str("prompt").map(str::to_owned);
        let label = cx
            .attached
            .param_str("label")
            .map_or_else(|| format!("{ASK} {}", humanize(&agent)), str::to_owned);
        // Its request box, above the button: what is typed is the user's
        // own words, and goes where the template says `{{input}}`.
        let input = input_of(cx);
        let boxed = input
            .as_ref()
            .map(|input| request_box(ui, cx, state, input));
        let typed = boxed.as_ref().map(|(text, _)| text.trim().to_owned());
        let entered = boxed.is_some_and(|(_, entered)| entered);
        let unasked = input.is_some_and(|input| !input.optional)
            && typed.as_ref().is_some_and(String::is_empty);
        let request = InvokeRequest {
            agent: agent.clone(),
            prompt: String::new(),
            template: template.clone().unwrap_or_default(),
            items,
            slot: cx.attached.param_str("slot").map(str::to_owned),
            only,
            region,
            halo: cx.attached.params.get("halo").and_then(Value::as_f64),
            pieces: cx.attached.param_str("pieces").map(str::to_owned),
            copy: copy.clone().unwrap_or_default(),
            typed,
        };
        let key = request.key();
        let live = live_state(cx, cx.host.actions(), state, &key);
        let unavailable = cx.host.agent_unavailable(&agent);
        let missing = if agent.is_empty() {
            Some("This button names no agent".to_owned())
        } else if template.is_none() {
            Some(NO_PROMPT.to_owned())
        } else if let Some(why) = &unavailable {
            Some(format!("{CANT_RUN}: {why}"))
        } else if request.items.is_empty() && only {
            Some(select_first(cx))
        } else if copy.is_some_and(|copy| copy.is_empty()) {
            Some(NOTHING_COPIED.to_owned())
        } else if unasked {
            Some(TYPE_FIRST.to_owned())
        } else {
            None
        };
        // What its `tip` says on hover: who does what the label says.
        let tip = cx.attached.param_str("tip").unwrap_or_default();
        let shown = (label.as_str(), tip, missing.as_deref());
        // Beside it, with no work of its own going: where its agent stands.
        let standing = standing(cx, &agent);
        let beside = (live.as_ref(), "", standing.as_ref());
        let drawn = live_button(ui, cx, shown, beside, Whose::Agent);
        // Enter in a one-line request box sends, when the button is on.
        let going = live.as_ref().is_some_and(ActionState::is_live);
        let sent = drawn.pressed || (entered && missing.is_none() && !going);
        if sent && let Some(template) = &template {
            let subject = (request.items.as_slice(), request.typed.as_deref());
            match render_prompt(cx, state, slice, template, subject) {
                Ok(prompt) => {
                    pressed(cx, state, &key);
                    // Sent: the box is empty for the next request.
                    if request.typed.is_some() {
                        pack_state(state, cx)["input"] = json!("");
                    }
                    out.invoke = Some(InvokeRequest { prompt, ..request });
                }
                Err(error) => {
                    reason(ui, cx, &error.message);
                    out.errors.push(error);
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
        // One look at the host's actions a frame, for its state and its words.
        let actions = cx.host.actions();
        let live = target
            .as_ref()
            .and_then(|_| live_state(cx, actions, state, &key));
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
        let shown = (label, "", missing.as_deref());
        let said = action::find(actions, &key).map_or("", |action| action.said.as_str());
        let drawn = live_button(ui, cx, shown, (live.as_ref(), said, None), whose);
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
