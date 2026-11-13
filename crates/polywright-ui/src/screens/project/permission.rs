//! The permission dialog: an agent asking for the user's OK, such as to run
//! a command, over whatever the project window shows (the workspace, a new
//! project's creator, or setting up a folder).
//!
//! ```text
//! ┌ ● ● ●                                         1 of 3  ‹  › ┐
//! │ [icon] An agent needs your OK                               │
//! │        Scaffolder is working on “Scaffold the project”…     │
//! │ ┌ Run a command in your project ───────────────────────────┐│
//! │ │ COMMAND                                                  ││
//! │ │ ┌ npm pkg set devDependencies.vite=^5 && npm install …  ┐││
//! │ │ └───────────────────────────────────────────────────────┘││
//! │ │ 📁 in ~/Projects/northstar                               ││
//! │ │ ⚠ Can't be undone automatically                          ││
//! │ └──────────────────────────────────────────────────────────┘│
//! │ › Details                                                   │
//! │                                  [Deny ▾] [Allow once ▾]     │
//! │ Allow everything from now on                                │
//! └─────────────────────────────────────────────────────────────┘
//! ```
//!
//! It opens by itself when a request arrives that it has not shown yet.
//! Dismissing it (the close control or Escape) leaves every request
//! pending: the toolbar's "Waiting for you" pill and a creator step's
//! Review link open it again. Its answers ([`crate::views::answers`]) are
//! the ones the drawer's task cards offer and send the same
//! `Command::AnswerTask`, and the model's pending state is shared, so
//! answering in either place settles both. Allow's menu holds the wider
//! scopes the request offers; Deny's holds "Deny and tell it why", which
//! opens a note. "Allow everything from now on", for a tool, lets agents
//! run commands without asking once the user confirms it.
//!
//! A specialist's question shows its options as chips: the first is chosen
//! until the user picks another, and Allow sends the one chosen. A question
//! asking for words takes them in a field, and Allow sends them. Nothing
//! answers a question for the user: it waits, and the task with it.

pub(crate) mod fit;
pub(crate) mod request;

use std::collections::{BTreeMap, BTreeSet};

use eframe::egui::scroll_area::ScrollAreaOutput;
use eframe::egui::{self, Align, Id, Key, Layout, Margin, Modifiers, Rect, Ui, vec2};
use polywright_core::TaskId;
use polywright_core::decision::Door;
use polywright_core::specialist::AgentSummary;

use super::Ctx;
use crate::format::truncate_middle;
use crate::icons::{self, Icon};
use crate::model::tasks::NeedsInput;
use crate::theme::{Text, Tone, colors, radius, space};
use crate::views::answers::{self, ALLOW_ALL, ALLOW_ONCE, Buttons, Pick};
use crate::views::messages::{icon_tile, markdown, refusal};
use crate::views::settings_view::autonomy::UNATTENDED_CONFIRM;
use crate::views::task_card::{approve_label, specialist_icon};
use crate::widgets::{
    Button, CloseStyle, IconButton, Size, TextArea, chip, dialog_close, disclosure, edge_fade,
    scroll_with_cue, spinner, warning_link,
};
pub(crate) use fit::CODE_HEIGHT;
use fit::{Fit, Fitting};
use request::Request;

/// The dialog's width, in points.
pub(crate) const WIDTH: f32 = 540.0;

/// The dialog's title.
pub(crate) const TITLE: &str = "An agent needs your OK";

/// What the close control is called: closing it decides nothing.
pub(crate) const CLOSE: &str = "Decide later";

/// What the secondary button says.
pub(crate) const DENY: &str = answers::DENY;

/// What the button that leaves the note for Deny says.
pub(crate) const CANCEL: &str = "Cancel";

/// What the note field is called.
pub(crate) const NOTE: &str = "Why not";

/// The line above the note field.
pub(crate) const NOTE_LABEL: &str =
    "Why not? The agent reads this when you deny, and tries another way.";

/// The note field's hint.
pub(crate) const NOTE_HINT: &str = "For example: run the unit tests only";

/// The line above the answer to a question asking for words.
pub(crate) const ANSWER_LABEL: &str = "Your answer. Allow sends it to the agent.";

/// What the answer field is called.
pub(crate) const ANSWER: &str = "Your answer";

/// The answer field's hint.
pub(crate) const ANSWER_HINT: &str = "Leave it empty to answer “Yes”";

/// The line above a question's options.
pub(crate) const CHOOSE: &str = "Choose one. Allow sends it.";

/// What screen readers call an option, before its words.
pub(crate) const OPTION: &str = "Option";

/// The line under a one-way door's request.
pub(crate) const ONE_WAY: &str = "Can’t be undone automatically";

/// What the dialog says once the answer is sent.
pub(crate) const SENT: &str = "Answer sent. Waiting for the agent…";

/// What the earlier request's button is called.
pub(crate) const PREVIOUS: &str = "Previous request";

/// What the later request's button is called.
pub(crate) const NEXT: &str = "Next request";

/// The most characters of the working folder the dialog shows; the full
/// path is in its tooltip.
pub(crate) const FOLDER_CHARS: usize = 56;

/// The space around the dialog's contents, but at the top, where the row
/// of the close control and the pager sits.
const MARGIN: f32 = space::S24;

/// The height of the row the close control and the pager share, centered
/// where the platform's close control is.
const TOP_ROW: f32 = 24.0;

/// What the dialog keeps between frames.
#[derive(Debug, Default)]
pub(crate) struct PermissionUi {
    /// Whether it is shown. Dismissing it only hides it.
    pub(crate) open: bool,
    /// The request shown, by its interaction id.
    pub(crate) shown: Option<String>,
    /// Every request the dialog has opened for, so only a new one opens it
    /// again.
    seen: BTreeSet<String>,
    /// The requests whose note for Deny is open.
    telling: BTreeSet<String>,
    /// The notes being written, by request.
    notes: BTreeMap<String, String>,
    /// Whether the note field takes keyboard focus on the next frame, as
    /// it does when "Tell it why" opens it.
    focus_note: bool,
    /// What the user answered each request with (`true` for an allow),
    /// until the agent moves on.
    answered: BTreeMap<String, bool>,
    /// The option the user chose, by request, for a question with options;
    /// until they choose, its first.
    chosen: BTreeMap<String, String>,
    /// Whether "Allow everything from now on" is being confirmed.
    pub(crate) confirming: bool,
    /// How the dialog measured itself, which sizes its body to the window.
    fitting: Fitting,
}

impl PermissionUi {
    /// Show the dialog again: on `interaction` when given, otherwise where
    /// it was. The toolbar's pill and a creator step's Review link call
    /// this.
    pub(crate) fn review(&mut self, interaction: Option<&str>) {
        self.open = true;
        if let Some(interaction) = interaction {
            self.shown = Some(interaction.to_string());
        }
    }

    /// Bring the dialog up to date with the requests `pending`, by
    /// interaction id: a request it has not opened for opens it on that
    /// request, unless it is open already; with nothing pending it closes;
    /// and it always shows a pending request.
    pub(crate) fn sync(&mut self, pending: &[String]) {
        for id in pending {
            if self.seen.insert(id.clone()) && !self.open {
                self.open = true;
                self.shown = Some(id.clone());
            }
        }
        let shown = self.shown.as_ref().filter(|id| pending.contains(id));
        self.shown = shown.or(pending.first()).cloned();
        self.open &= self.shown.is_some();
        self.telling.retain(|id| pending.contains(id));
        self.notes.retain(|id, _| pending.contains(id));
        self.answered.retain(|id, _| pending.contains(id));
        self.chosen.retain(|id, _| pending.contains(id));
        self.confirming &= self.open;
    }
}

/// The agent's name as people say it: its display name from the agents
/// list, or its id in words, such as `release-notes` as "Release notes".
pub(crate) fn agent_name(specialist: &str, agents: Option<&[AgentSummary]>) -> String {
    if let Some(agent) = agents
        .unwrap_or_default()
        .iter()
        .find(|agent| agent.id == specialist)
    {
        return agent.name.clone();
    }
    let words = specialist.replace(['-', '_'], " ");
    let words = words.trim();
    let mut chars = words.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => "An agent".to_string(),
    }
}

/// Who asks, in a sentence: the agent, its task and the project.
pub(crate) fn who(agent: &str, title: Option<&str>, project: &str) -> String {
    match title {
        Some(title) => format!("{agent} is working on “{title}” in {project}."),
        None => format!("{agent} is working in {project}."),
    }
}

/// One request, as the dialog shows it.
struct Shown<'a> {
    task: &'a TaskId,
    request: &'a NeedsInput,
    read: Request,
    /// The agent's name.
    agent: String,
    /// Who asks, in a sentence.
    who: String,
    /// The folder the agent works in, when known.
    folder: Option<String>,
    /// Which of the pending requests it is, from 0, and how many there are.
    index: usize,
    count: usize,
    /// Whether the answer is on its way.
    answering: bool,
    /// What the user answered here, if they did.
    answered: Option<bool>,
    /// Why the last answer was refused.
    refusal: Option<&'a str>,
    /// Whether "Allow everything from now on" is offered: for a tool,
    /// while agents still ask.
    allow_all: bool,
}

/// What the user did in the dialog this frame.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Act {
    /// Answered.
    Answer(Pick),
    /// Moved to another request, by index.
    Go(usize),
    /// Closed it for now.
    Dismiss,
}

/// Show the dialog while any task waits on the user and it is open.
pub(crate) fn show(ui: &Ui, ctx: &mut Ctx<'_>) {
    let tasks = &ctx.model.tasks;
    let pending: Vec<String> = tasks
        .needs_input
        .values()
        .map(|request| request.interaction.clone())
        .collect();
    let state = &mut ctx.ui_state.permission;
    state.sync(&pending);
    let Some(current) = state.shown.clone().filter(|_| state.open) else {
        return;
    };
    let (index, (task, request)) = tasks
        .needs_input
        .iter()
        .enumerate()
        .find(|(_, (_, request))| request.interaction == current)
        .expect("the dialog shows a pending request");
    let record = tasks.get(task);
    let agent = record.map_or_else(
        || "An agent".to_string(),
        |record| agent_name(&record.specialist, ctx.model.agents.list.as_deref()),
    );
    let mut read = request::read_call(&request.prompt, request.call.as_ref());
    if let Some(chosen) = state.chosen.get(&current) {
        read.approve = Some(chosen.clone());
    }
    let shown = Shown {
        task,
        request,
        read,
        who: who(
            &agent,
            record.map(|record| record.title.as_str()),
            &ctx.project.name,
        ),
        agent,
        folder: record
            .map(|record| record.workdir.display().to_string())
            .filter(|folder| !folder.is_empty()),
        index,
        count: pending.len(),
        answering: tasks.answering.contains(task),
        answered: state.answered.get(&current).copied(),
        refusal: tasks.refusals.get(task).map(String::as_str),
        allow_all: false,
    };
    let unattended = ctx
        .model
        .setup
        .report
        .as_ref()
        .is_some_and(|report| report.run_without_asking);
    let shown = Shown {
        allow_all: shown.read.action.is_some() && !unattended,
        ..shown
    };
    let act = dialog(ui, &shown, state);
    match act {
        Some(Act::Answer(Pick::Tell)) => {
            state.telling.insert(current.clone());
            state.focus_note = true;
        }
        Some(Act::Answer(pick)) => {
            let note = state.notes.remove(&current).unwrap_or_default();
            let note = note.trim();
            let allows = pick != Pick::Deny;
            // Allow carries the note only where it is the answer itself: a
            // question, not a tool.
            let note = (!note.is_empty() && (!allows || shown.read.action.is_none()))
                .then(|| note.to_string());
            match chosen_option(&shown.read, pick) {
                Some(option) => ctx.outbox.push(answers::choose(task, request, option)),
                None => ctx
                    .outbox
                    .extend(answers::commands(task, request, pick, note)),
            }
            state.telling.remove(&current);
            state.answered.insert(current.clone(), allows);
            // On to the next request still waiting, if there is one.
            let next = tasks.needs_input.iter().find(|(other, request)| {
                request.interaction != current && !tasks.answering.contains(*other)
            });
            if let Some((_, next)) = next {
                state.shown = Some(next.interaction.clone());
            }
        }
        Some(Act::Go(index)) => {
            state.shown = pending.get(index).cloned();
            state.confirming = false;
        }
        Some(Act::Dismiss) => {
            state.open = false;
            state.confirming = false;
        }
        None => {}
    }
}

/// The dialog's id, which is its area's in egui's memory.
pub(crate) fn dialog_id() -> Id {
    Id::unique("polywright-permission")
}

/// Draw the dialog for `shown`. Returns what the user did.
fn dialog(ui: &Ui, shown: &Shown<'_>, state: &mut PermissionUi) -> Option<Act> {
    let p = colors(ui);
    let frame = egui::Frame::NONE
        .fill(p.overlay)
        .stroke(egui::Stroke::new(1.0, p.border))
        .corner_radius(radius::DIALOG)
        .shadow(ui.visuals().window_shadow)
        .inner_margin(Margin {
            left: MARGIN as i8,
            right: MARGIN as i8,
            top: space::S8 as i8,
            bottom: MARGIN as i8,
        });
    let key = fit_key(ui, shown, state);
    let fit = state.fitting.fit(&key);
    let mut area = egui::Modal::default_area(dialog_id());
    if let Some(fit) = fit {
        let top = fit.top(ui.ctx().content_rect().height());
        area = area.anchor(egui::Align2::CENTER_TOP, vec2(0.0, top));
    }
    let mut act = None;
    let response = egui::Modal::new(dialog_id())
        .area(area)
        .frame(frame)
        .backdrop_color(p.scrim)
        .show(ui.ctx(), |ui| {
            ui.set_width(WIDTH - 2.0 * MARGIN);
            let measure = contents(ui, shown, state, fit, &mut act);
            let inner = ui.min_rect();
            let dialog = Rect::from_min_max(
                inner.min - vec2(MARGIN, space::S8),
                inner.max + vec2(MARGIN, MARGIN),
            );
            if dialog_close(ui, dialog, CLOSE).clicked() {
                act = Some(Act::Dismiss);
            }
            measure
        });
    // The dialog's whole height, its frame included, less the body's: what
    // stays whatever the body is given.
    let measure = response.inner;
    let measured = Fit {
        chrome: response.response.rect.height() - measure.view,
        rest: measure.rest,
        code: measure.code,
        open: measure.open,
    };
    if state.fitting.measured(measured) {
        // Drawn again at once when egui allows one more pass this frame;
        // when it does not, the repaint settles it on the next.
        ui.ctx()
            .request_discard("the permission dialog measured itself");
        ui.ctx().request_repaint();
    }
    let escape = response.is_top_modal
        && !response.any_popup_open
        && ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape));
    if escape {
        act = Some(Act::Dismiss);
    }
    act
}

/// What the dialog's measure of itself holds for, this frame.
fn fit_key(ui: &Ui, shown: &Shown<'_>, state: &PermissionUi) -> fit::Key {
    let id = &shown.request.interaction;
    let open = !shown.answering;
    fit::Key {
        interaction: id.clone(),
        writing: open && (state.telling.contains(id) || shown.read.words),
        confirming: open && state.confirming,
        answering: shown.answering,
        refused: shown.refusal.is_some(),
        window: ui.ctx().content_rect().size(),
        scale: ui.ctx().pixels_per_point(),
    }
}

/// What the dialog's contents measured of themselves; the rest of a
/// [`Fit`] only the whole dialog knows.
struct Measure {
    /// How tall the body shows.
    view: f32,
    /// [`Fit::rest`].
    rest: f32,
    /// [`Fit::code`].
    code: f32,
    /// [`Fit::open`].
    open: f32,
}

/// The dialog's contents, top to bottom, laid out by `fit`, the measure of
/// the last frame (none at first: nothing is held back, and the frame is
/// drawn again once measured).
fn contents(
    ui: &mut Ui,
    shown: &Shown<'_>,
    state: &mut PermissionUi,
    fit: Option<Fit>,
    act: &mut Option<Act>,
) -> Measure {
    top_row(ui, shown, act);
    header(ui, shown);
    ui.add_space(space::S20);
    // Everything between the header and the buttons scrolls, so the dialog
    // fits a short window, its note too; see `fit` for what gives way
    // first. The card has its own edge, so the body's cue that it goes on
    // is its scroll bar, kept in sight at rest.
    let screen = ui.ctx().content_rect().height();
    let room = fit.map_or(f32::INFINITY, |fit| fit.room(screen));
    let code_room = fit.map_or(CODE_HEIGHT, |fit| fit.code_room(room));
    let id = &shown.request.interaction;
    // Salted by the request, so each starts scrolled to its top.
    let area = egui::ScrollArea::vertical()
        .id_salt(("polywright-permission-body", id))
        .max_height(room)
        .auto_shrink([false, true]);
    let output = scroll_with_cue(ui, area, |ui| body(ui, shown, code_room));
    let view = shown_height(&output);
    let content = output.content_size.y;
    let drawn = output.inner;
    if let Some(option) = drawn.picked {
        state.chosen.insert(id.clone(), option);
    }
    ui.add_space(space::S16);
    footer(ui, shown, state, act);
    Measure {
        view,
        rest: content - drawn.code.0 - drawn.details,
        code: drawn.code.1,
        open: drawn.details,
    }
}

/// The row the close control sits in: the pager on the other side.
fn top_row(ui: &mut Ui, shown: &Shown<'_>, act: &mut Option<Act>) {
    let leading = CloseStyle::for_os(ui.ctx().os()).leading();
    let layout = if leading {
        Layout::right_to_left(Align::Center)
    } else {
        Layout::left_to_right(Align::Center)
    };
    let width = ui.available_width();
    ui.allocate_ui_with_layout(vec2(width, TOP_ROW), layout, |ui| {
        ui.set_min_height(TOP_ROW);
        if shown.count > 1
            && let Some(index) = pager(ui, shown, leading)
        {
            *act = Some(Act::Go(index));
        }
    });
    ui.add_space(space::S8);
}

/// "1 of 3", with the earlier and later requests' buttons, in reading
/// order whichever way the row is laid out (`reversed` for right to left).
/// Returns the request to go to.
fn pager(ui: &mut Ui, shown: &Shown<'_>, reversed: bool) -> Option<usize> {
    ui.spacing_mut().item_spacing.x = space::S4;
    let index = shown.index;
    let back = |ui: &mut Ui| step(ui, Icon::ArrowLeft, PREVIOUS, index > 0).then(|| index - 1);
    let ahead = |ui: &mut Ui| step(ui, Icon::ArrowRight, NEXT, index + 1 < shown.count);
    if reversed {
        let ahead = ahead(ui);
        let back = back(ui);
        position(ui, shown);
        back.or(ahead.then_some(index + 1))
    } else {
        position(ui, shown);
        let back = back(ui);
        let ahead = ahead(ui);
        back.or(ahead.then_some(index + 1))
    }
}

/// Where the shown request is among those pending, such as "1 of 3".
fn position(ui: &mut Ui, shown: &Shown<'_>) {
    let p = colors(ui);
    let position = format!("{} of {}", shown.index + 1, shown.count);
    ui.label(Text::Mono.color(position, p.text_secondary));
}

/// One of the pager's buttons. Returns whether it was clicked.
fn step(ui: &mut Ui, icon: Icon, name: &str, enabled: bool) -> bool {
    IconButton::new(icon, name)
        .size(Size::Small)
        .enabled(enabled)
        .show(ui)
        .clicked()
}

/// The agent's icon, the title, and who asks.
fn header(ui: &mut Ui, shown: &Shown<'_>) {
    let p = colors(ui);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = space::S16;
        icon_tile(ui, specialist_icon(&shown.agent), 44.0, Tone::Warning);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = space::S4;
            ui.add(egui::Label::new(Text::Title.color(TITLE, p.text)).wrap());
            ui.add(egui::Label::new(Text::Callout.color(&shown.who, p.text_secondary)).wrap());
        });
    });
}

/// What the body drew this frame.
struct Body {
    /// The option the user picked, for a question with options.
    picked: Option<String>,
    /// How tall the command's block shows and how tall its text is (0 and
    /// 0 without one).
    code: (f32, f32),
    /// How tall what "Details" shows while open is.
    details: f32,
}

/// What the agent would do, the exact command, where, how reversible, and
/// the request as the task runner sent it, the command's block no taller
/// than `code_room`.
fn body(ui: &mut Ui, shown: &Shown<'_>, code_room: f32) -> Body {
    let p = colors(ui);
    let read = &shown.read;
    let mut picked = None;
    let mut code_height = (0.0, 0.0);
    egui::Frame::NONE
        .fill(p.raised)
        .stroke(egui::Stroke::new(1.0, p.hairline))
        .corner_radius(radius::CARD)
        .inner_margin(Margin::same(space::S16 as i8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            match &read.action {
                Some(action) => {
                    ui.label(Text::Headline.color(&action.what, p.text));
                    if !read.text.is_empty() {
                        ui.add_space(space::S4);
                        let said = Text::Callout.color(&read.text, p.text_secondary);
                        ui.add(egui::Label::new(said).wrap());
                    }
                    if let Some(arguments) = &action.arguments {
                        ui.add_space(space::S12);
                        let label = action.kind.arguments_label();
                        let id = &shown.request.interaction;
                        code_height = code(ui, label, arguments, id, code_room);
                    }
                }
                None => markdown(ui, &read.text),
            }
            picked = options(ui, read);
            if let Some(folder) = &shown.folder {
                ui.add_space(space::S8);
                folder_line(ui, folder);
            }
            // How long an approval lasts, as the chat says it.
            if let Some(note) = answers::reach_note(shown.request) {
                ui.add_space(space::S8);
                let note = Text::Caption.color(note, p.text_secondary);
                ui.add(egui::Label::new(note).wrap());
            }
            if shown.request.door == Door::OneWay {
                ui.add_space(space::S12);
                one_way(ui);
            }
        });
    ui.add_space(space::S12);
    let header = disclosure(ui, "Details", |ui| details(ui, shown));
    Body {
        picked,
        code: code_height,
        details: ui.min_rect().bottom() - header.rect.bottom(),
    }
}

/// The exact command or arguments of request `id`, in a mono block that
/// wraps and scrolls past `room`. Returns how tall the block's scrolling
/// part shows and how tall the text is.
fn code(ui: &mut Ui, label: &str, text: &str, id: &str, room: f32) -> (f32, f32) {
    let p = colors(ui);
    ui.label(Text::Label.color(label, p.text_tertiary));
    ui.add_space(space::S4);
    egui::Frame::NONE
        .fill(p.inset)
        .stroke(egui::Stroke::new(1.0, p.border))
        .corner_radius(radius::CONTROL)
        .inner_margin(Margin::symmetric(space::S12 as i8, space::S8 as i8))
        .show(ui, |ui| {
            // Salted by the request, so each starts at its first line.
            let area = egui::ScrollArea::vertical()
                .id_salt(("polywright-permission-code", id))
                .max_height(room)
                // egui keeps a scroll area at least 64 points tall unless told
                // otherwise, which would overrun the room the body measured.
                .min_scrolled_height(fit::CODE_MIN)
                .auto_shrink([false, true]);
            let output = scroll_with_cue(ui, area, |ui| {
                ui.add(egui::Label::new(Text::Mono.color(text, p.text)).wrap());
            });
            // A command cut at a line's end reads as whole: the fade, in the
            // block's own fill, says it goes on.
            edge_fade(ui, &output, p.inset);
            (shown_height(&output), output.content_size.y)
        })
        .inner
}

/// How tall a scroll area that shrinks to its content shows. egui 0.37's
/// `ScrollAreaOutput::inner_rect` is the room the area was given when it
/// began; it shrinks to its content only afterwards, inside the area, and
/// that rect is not returned. So an area shorter than its room (a short
/// command, or a body in a tall window) reports the room.
fn shown_height<R>(output: &ScrollAreaOutput<R>) -> f32 {
    output.inner_rect.height().min(output.content_size.y)
}

/// The options a question offers, as chips, the one Allow sends selected.
/// Returns the one the user picked this frame.
fn options(ui: &mut Ui, read: &Request) -> Option<String> {
    if read.options.is_empty() {
        return None;
    }
    let p = colors(ui);
    ui.add_space(space::S12);
    ui.label(Text::Caption.color(CHOOSE, p.text_tertiary));
    ui.add_space(space::S4);
    let mut picked = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(space::S8, space::S8);
        for option in &read.options {
            let selected = read.approve.as_deref() == Some(option.as_str());
            let name = format!("{OPTION}: {option}");
            if chip(ui, option, selected, &name).clicked() {
                picked = Some(option.clone());
            }
        }
    });
    picked
}

/// The option Allow sends for `pick`: the one chosen, for a question with
/// options. `None` for anything else, which is answered as it always was.
pub(crate) fn chosen_option(read: &Request, pick: Pick) -> Option<String> {
    (pick == Pick::Allow && !read.options.is_empty())
        .then(|| read.approve.clone())
        .flatten()
}

/// Where the agent works, its middle cut short to fit.
fn folder_line(ui: &mut Ui, folder: &str) {
    let p = colors(ui);
    compact_row(ui, &mut |ui| {
        icons::show(ui, Icon::Folder, 14.0, p.text_tertiary);
        let short = truncate_middle(folder, FOLDER_CHARS);
        ui.label(Text::MonoSmall.color(short, p.text_secondary))
            .on_hover_text(folder);
    });
}

/// One quiet line for a one-way door: saying yes can't be taken back.
fn one_way(ui: &mut Ui) {
    let p = colors(ui);
    let warning = p.tone(Tone::Warning);
    compact_row(ui, &mut |ui| {
        ui.spacing_mut().item_spacing.x = space::S4 + 2.0;
        icons::show(ui, Icon::Warning, 13.0, warning);
        ui.label(Text::Caption.color(ONE_WAY, warning));
    });
}

/// A row as tall as what is in it, not a control's height, with a small
/// gap between its pieces.
fn compact_row(ui: &mut Ui, add: &mut dyn FnMut(&mut Ui)) {
    ui.scope(|ui| {
        ui.spacing_mut().interact_size.y = 0.0;
        ui.spacing_mut().item_spacing.x = space::S8;
        ui.horizontal(|ui| add(ui));
    });
}

/// The technical details: which task runner asked, and its words as sent.
fn details(ui: &mut Ui, shown: &Shown<'_>) {
    let p = colors(ui);
    let source = format!(
        "Sent by Leviath, the task runner, as request {} for task {}:",
        shown.request.interaction, shown.task.0
    );
    ui.add(egui::Label::new(Text::Caption.color(source, p.text_tertiary)).wrap());
    ui.add_space(space::S4);
    let raw = Text::MonoSmall.color(&shown.request.prompt, p.text_secondary);
    ui.add(egui::Label::new(raw).wrap());
}

/// The note for Deny, why an answer was refused, and the buttons; or,
/// once the answer is sent, that it is. Then, for a tool, the quiet way to
/// let agents run commands without asking.
fn footer(ui: &mut Ui, shown: &Shown<'_>, state: &mut PermissionUi, act: &mut Option<Act>) {
    let p = colors(ui);
    let id = &shown.request.interaction;
    if let Some(refused) = shown.refusal {
        refusal(ui, refused);
        ui.add_space(space::S12);
    }
    if state.confirming && !shown.answering {
        return confirm_all(ui, state, act);
    }
    let telling = state.telling.contains(id) && !shown.answering;
    // A question asking for words takes them here, and Allow sends them.
    let words = shown.read.words && !shown.answering;
    if telling || words {
        let (label, name, hint) = if telling {
            (NOTE_LABEL, NOTE, NOTE_HINT)
        } else {
            (ANSWER_LABEL, ANSWER, ANSWER_HINT)
        };
        ui.label(Text::Callout.color(label, p.text_secondary));
        ui.add_space(space::S8);
        let focus = std::mem::take(&mut state.focus_note);
        let note = state.notes.entry(id.clone()).or_default();
        TextArea::new(note, name)
            .placeholder(hint)
            .rows(2, 4)
            .focus(focus)
            .show(ui);
        ui.add_space(space::S16);
    }
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = space::S8;
        if shown.answering {
            // The button pressed here turns; an answer sent from the drawer
            // gets its own spinner.
            if shown.answered.is_none() {
                spinner(ui, 14.0);
            }
            ui.label(Text::Callout.color(SENT, p.text_secondary));
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if telling {
                if Button::primary(DENY).show(ui).clicked() {
                    *act = Some(Act::Answer(Pick::Deny));
                }
                if Button::secondary(CANCEL).show(ui).clicked() {
                    state.telling.remove(id);
                }
                return;
            }
            let scopes = answers::scopes(shown.request);
            let allow = match answers::allows_once(shown.request, &scopes) {
                true => ALLOW_ONCE.to_string(),
                false => approve_label(shown.read.approve.as_deref()),
            };
            let drawn = answers::buttons(
                ui,
                &Buttons {
                    allow: &allow,
                    scopes: &scopes,
                    allow_all: false,
                    size: Size::Regular,
                    sending: shown.answered,
                    answering: shown.answering,
                },
            );
            if let Some(pick) = drawn.pick {
                *act = Some(Act::Answer(pick));
            }
        });
    });
    if shown.allow_all && !shown.answering && !telling {
        ui.add_space(space::S12);
        if warning_link(ui, ALLOW_ALL).clicked() {
            state.confirming = true;
        }
    }
}

/// The confirmation before letting agents run commands without asking, in
/// place of the buttons: Settings' words, on the warning tint.
fn confirm_all(ui: &mut Ui, state: &mut PermissionUi, act: &mut Option<Act>) {
    let p = colors(ui);
    let confirm = UNATTENDED_CONFIRM;
    egui::Frame::NONE
        .fill(p.tone_subtle(Tone::Warning))
        .corner_radius(radius::CARD)
        .inner_margin(Margin::same(space::S16 as i8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            compact_row(ui, &mut |ui| {
                icons::show(ui, Icon::Warning, 16.0, p.tone(Tone::Warning));
                ui.label(Text::Headline.color(confirm.title, p.text));
            });
            ui.add_space(space::S4);
            ui.add(egui::Label::new(Text::Callout.color(confirm.body, p.text_secondary)).wrap());
            ui.add_space(space::S12);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = space::S8;
                if Button::primary(confirm.confirm).show(ui).clicked() {
                    *act = Some(Act::Answer(Pick::AllowAll));
                    state.confirming = false;
                }
                if Button::secondary(CANCEL).show(ui).clicked() {
                    state.confirming = false;
                }
            });
        });
}

#[cfg(test)]
mod tests;
