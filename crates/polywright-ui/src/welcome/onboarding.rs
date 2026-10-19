//! First-run setup: a short, calm walk through a few questions that set
//! PolyWright up the way the user works, then what it needs to run.
//!
//! ```text
//! Welcome → Desk → Hands-on → Watching → Look → Sound → Summary → Connect → Done
//!           └──────────── Make PolyWright yours ──────────┘  Get connected
//! ```
//!
//! Each question is one choice, made with a click, the arrow keys or a
//! number, and Enter goes on. The summary says what each answer means in
//! plain words, with Change beside each, and flags a risky one (agents
//! running commands without asking) in the warning tone; Keep these
//! settings saves them. View all settings saves them too, without
//! finishing, and opens Settings over setup to show and fine-tune exactly
//! what they set; the summary reads back whatever was changed there.
//! The look applies the moment it is picked, so the user sees it. The
//! window's frame: a header with the progress, the step in a centered
//! column, and Back and Continue at the foot.

use eframe::egui::{self, Align, Key, Layout, Margin, Ui};
use polywright_core::decision::AutonomyLevel;
use polywright_core::launcher::{LauncherCommand, UserSetup};
use polywright_core::settings::ONBOARDING_VERSION;

use super::connect::{ConnectUi, runner_ready};
use super::steps;
use crate::detail::{AgentView, DetailLevel};
use crate::icons::{self, Icon};
use crate::prefs::Prefs;
use crate::screens::creator::frame;
use crate::theme::{Appearance, Text, colors, shell, space};
use crate::widgets::{Button, Size};

/// How wide the step's column grows.
pub(crate) const COLUMN: f32 = 760.0;

/// The foot's height.
const FOOT: f32 = 76.0;

/// What the summary's button that opens Settings says.
pub(crate) const VIEW_ALL: &str = "View all settings";

/// A step of first-run setup.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Step {
    /// Hello, and what is about to happen.
    Welcome,
    /// Which desk feels most like yours: how much to show at once.
    Desk,
    /// How much the Project Agent checks with the user.
    Hands,
    /// What to see while agents work.
    Watch,
    /// Light, dark, or the system's.
    Look,
    /// The background chime.
    Sound,
    /// What was decided, to keep or change.
    Summary,
    /// The model's key and the task runner.
    Connect,
    /// All set.
    Done,
}

impl Step {
    /// The steps the progress shows, in order.
    pub(crate) const PROGRESS: [Self; 7] = [
        Self::Desk,
        Self::Hands,
        Self::Watch,
        Self::Look,
        Self::Sound,
        Self::Summary,
        Self::Connect,
    ];

    /// The questions, in order.
    pub(crate) const QUESTIONS: [Self; 5] = [
        Self::Desk,
        Self::Hands,
        Self::Watch,
        Self::Look,
        Self::Sound,
    ];

    /// The step after this one.
    pub(crate) fn next(self) -> Self {
        match self {
            Self::Welcome => Self::Desk,
            Self::Desk => Self::Hands,
            Self::Hands => Self::Watch,
            Self::Watch => Self::Look,
            Self::Look => Self::Sound,
            Self::Sound => Self::Summary,
            Self::Summary => Self::Connect,
            Self::Connect | Self::Done => Self::Done,
        }
    }

    /// The step before this one, where Back goes.
    pub(crate) fn back(self) -> Option<Self> {
        match self {
            Self::Welcome | Self::Done => None,
            Self::Desk => Some(Self::Welcome),
            Self::Hands => Some(Self::Desk),
            Self::Watch => Some(Self::Hands),
            Self::Look => Some(Self::Watch),
            Self::Sound => Some(Self::Look),
            Self::Summary => Some(Self::Sound),
            Self::Connect => Some(Self::Summary),
        }
    }

    /// Where the step sits in the progress, if it shows there.
    pub(crate) fn progress(self) -> Option<usize> {
        Self::PROGRESS.iter().position(|step| *step == self)
    }
}

/// What the user answered so far.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Answers {
    /// The desk: how much to show at once.
    pub(crate) desk: Option<DetailLevel>,
    /// How much the Project Agent checks with the user.
    pub(crate) hands: Option<AutonomyLevel>,
    /// Whether agents run commands without asking: set with the hands-on
    /// answer (on for Autonomous alone), or in Settings.
    pub(crate) run_without_asking: Option<bool>,
    /// What to see while agents work.
    pub(crate) watch: Option<AgentView>,
    /// How PolyWright looks.
    pub(crate) look: Option<Appearance>,
    /// Whether the background chime plays.
    pub(crate) sound: Option<bool>,
}

impl Answers {
    /// Whether agents will run commands without asking: off until an answer
    /// turns it on.
    pub(crate) fn runs_without_asking(&self) -> bool {
        self.run_without_asking.unwrap_or_default()
    }
}

/// First-run setup's state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Onboarding {
    /// The step shown.
    pub(crate) step: Step,
    /// What the user answered.
    pub(crate) answers: Answers,
    /// Whether the question shown was reached from the summary's Change,
    /// so Continue goes back there.
    pub(crate) changing: bool,
    /// Whether this is the user's first time, rather than setup run again
    /// from Settings.
    pub(crate) first_run: bool,
    /// Whether the user opened Settings from the summary, so the summary
    /// reads the answers back from the settings until they move on.
    pub(crate) reviewing: bool,
}

impl Onboarding {
    /// The first time: nothing answered yet.
    pub(crate) fn first_run() -> Self {
        Self {
            step: Step::Welcome,
            answers: Answers::default(),
            changing: false,
            first_run: true,
            reviewing: false,
        }
    }

    /// Setup run again from Settings: the user's current choices already
    /// picked, starting at the first question.
    pub(crate) fn again(prefs: &Prefs, setup: Option<&UserSetup>) -> Self {
        Self {
            step: Step::Desk,
            answers: Answers {
                desk: Some(prefs.detail),
                hands: setup.map(|setup| setup.autonomy),
                run_without_asking: setup.map(|setup| setup.run_without_asking),
                watch: Some(prefs.agents),
                look: Some(prefs.appearance),
                sound: Some(prefs.background_chime),
            },
            changing: false,
            first_run: false,
            reviewing: false,
        }
    }

    /// Go on from the step shown: back to the summary after a change.
    pub(crate) fn advance(&mut self) {
        self.step = if self.changing {
            Step::Summary
        } else {
            self.step.next()
        };
        self.changing = false;
        self.reviewing = false;
    }

    /// Go back a step, if there is one.
    pub(crate) fn retreat(&mut self) {
        if let Some(back) = self.step.back() {
            self.step = back;
            self.changing = false;
            self.reviewing = false;
        }
    }

    /// Change one answer from the summary.
    pub(crate) fn change(&mut self, step: Step) {
        self.step = step;
        self.changing = true;
        self.reviewing = false;
    }

    /// Keep the answers ([`Onboarding::apply`]), record that setup is done,
    /// and go on.
    pub(crate) fn keep(&mut self, prefs: &mut Prefs, launcher: &mut Vec<LauncherCommand>) {
        self.apply(prefs, launcher);
        launcher.push(LauncherCommand::SetOnboarding(ONBOARDING_VERSION));
        self.advance();
    }

    /// Save the answers without finishing: the look, detail and sound in
    /// the preferences, and the autonomy level and whether agents run
    /// commands without asking through the launcher.
    pub(crate) fn apply(&self, prefs: &mut Prefs, launcher: &mut Vec<LauncherCommand>) {
        let answers = &self.answers;
        prefs.detail = answers.desk.unwrap_or_default();
        prefs.agents = answers.watch.unwrap_or_default();
        prefs.appearance = answers.look.unwrap_or_default();
        prefs.background_chime = answers.sound.unwrap_or_default();
        launcher.push(LauncherCommand::SetAutonomy(
            answers.hands.unwrap_or_default(),
        ));
        launcher.push(LauncherCommand::SetRunWithoutAsking(
            answers.runs_without_asking(),
        ));
    }

    /// View all settings: save the answers and show them in Settings. The
    /// launcher's copy of the user's setup, `setup`, takes the answers at
    /// once, so Settings shows them before the launcher replies.
    pub(crate) fn review(
        &mut self,
        prefs: &mut Prefs,
        launcher: &mut Vec<LauncherCommand>,
        setup: Option<&mut UserSetup>,
    ) {
        self.apply(prefs, launcher);
        if let Some(setup) = setup {
            setup.autonomy = self.answers.hands.unwrap_or_default();
            setup.run_without_asking = self.answers.runs_without_asking();
        }
        self.reviewing = true;
    }

    /// Read the answers back from the settings, as Settings left them,
    /// while the user is reviewing them.
    pub(crate) fn reread(&mut self, prefs: &Prefs, setup: Option<&UserSetup>) {
        if !self.reviewing {
            return;
        }
        let answers = &mut self.answers;
        answers.desk = Some(prefs.detail);
        answers.watch = Some(prefs.agents);
        answers.look = Some(prefs.appearance);
        answers.sound = Some(prefs.background_chime);
        if let Some(setup) = setup {
            answers.hands = Some(setup.autonomy);
            answers.run_without_asking = Some(setup.run_without_asking);
        }
    }
}

/// What first-run setup reads and changes this frame.
pub(crate) struct Ctx<'a> {
    /// What the launcher last said the user has set up.
    pub(crate) setup: Option<&'a UserSetup>,
    /// The connection cards' state.
    pub(crate) connect: &'a mut ConnectUi,
    /// Why a chosen setting could not be saved.
    pub(crate) refusal: Option<&'a str>,
    /// The user's preferences.
    pub(crate) prefs: &'a mut Prefs,
    /// Commands for the launcher.
    pub(crate) launcher: &'a mut Vec<LauncherCommand>,
    /// egui's input time, in seconds.
    pub(crate) now: f64,
    /// Whether a dialog (Settings) is open over setup, which keeps the
    /// keyboard to itself.
    pub(crate) covered: bool,
}

/// What first-run setup asks of the shell this frame.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Out {
    /// The user finished: show the window.
    pub(crate) finished: bool,
    /// Play the chime, as the sound question's preview.
    pub(crate) preview: bool,
    /// Open Settings over setup: the user asked to view all settings.
    pub(crate) view_settings: bool,
}

/// Whether the step's primary action can go ahead.
pub(crate) fn can_continue(flow: &Onboarding, ctx: &Ctx<'_>) -> bool {
    match flow.step {
        Step::Desk | Step::Hands | Step::Watch | Step::Look | Step::Sound => {
            steps::chosen(&flow.answers, flow.step).is_some()
        }
        Step::Connect => ctx.connect.key_ready(ctx.setup) && runner_ready(ctx.setup, ctx.prefs),
        Step::Welcome | Step::Summary | Step::Done => true,
    }
}

/// Draw first-run setup over the whole window.
pub(crate) fn show(ui: &mut Ui, flow: &mut Onboarding, ctx: &mut Ctx<'_>) -> Out {
    let mut out = Out::default();
    keys(ui, flow, ctx, &mut out);
    let p = colors(ui);
    egui::Panel::top("polywright-setup-header")
        .frame(
            egui::Frame::NONE
                .fill(p.canvas)
                .inner_margin(Margin::symmetric(space::S24 as i8, 0)),
        )
        .exact_size(shell::TOOLBAR)
        .show_separator_line(false)
        .show(ui, |ui| header(ui, flow.step));
    if flow.step != Step::Welcome && flow.step != Step::Done {
        egui::Panel::bottom("polywright-setup-foot")
            .frame(
                egui::Frame::NONE
                    .fill(p.canvas)
                    .inner_margin(Margin::symmetric(space::S32 as i8, 0)),
            )
            .exact_size(FOOT)
            .show_separator_line(false)
            .show(ui, |ui| {
                frame::column(ui, COLUMN, &mut |ui| foot(ui, flow, ctx, &mut out));
            });
    }
    let body = egui::Frame::NONE
        .fill(p.canvas)
        .inner_margin(Margin::symmetric(space::S32 as i8, 0));
    egui::CentralPanel::default().frame(body).show(ui, |ui| {
        egui::ScrollArea::vertical()
            .id_salt(("polywright-setup", flow.step as u8))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                frame::column(ui, COLUMN, &mut |ui| {
                    steps::show(ui, flow, ctx, &mut out);
                });
            });
    });
    out
}

/// The keyboard: arrows and numbers choose, Enter goes on, Escape goes
/// back. Only while no control has the keyboard, so typing and a focused
/// button keep their keys.
fn keys(ui: &Ui, flow: &mut Onboarding, ctx: &mut Ctx<'_>, out: &mut Out) {
    if ctx.covered || ui.memory(|memory| memory.focused().is_some()) {
        return;
    }
    let count = steps::choices(flow.step);
    let pressed = |key: Key| ui.input(|input| input.key_pressed(key));
    if count > 0 {
        let current = steps::chosen(&flow.answers, flow.step);
        let moved = if pressed(Key::ArrowRight) || pressed(Key::ArrowDown) {
            Some(current.map_or(0, |at| (at + 1).min(count - 1)))
        } else if pressed(Key::ArrowLeft) || pressed(Key::ArrowUp) {
            Some(current.map_or(0, |at| at.saturating_sub(1)))
        } else {
            [Key::Num1, Key::Num2, Key::Num3]
                .into_iter()
                .take(count)
                .position(pressed)
        };
        if let Some(index) = moved {
            steps::choose(flow, ctx.prefs, index);
        }
    }
    if pressed(Key::Enter) && can_continue(flow, ctx) {
        primary(flow, ctx, out);
    } else if pressed(Key::Escape) {
        flow.retreat();
    }
}

/// The step's primary action: go on, keep the settings, or finish.
pub(crate) fn primary(flow: &mut Onboarding, ctx: &mut Ctx<'_>, out: &mut Out) {
    match flow.step {
        Step::Summary => flow.keep(ctx.prefs, ctx.launcher),
        Step::Done => out.finished = true,
        _ => flow.advance(),
    }
}

/// The header: the mark and name, the progress, and where the user is.
fn header(ui: &mut Ui, step: Step) {
    let p = colors(ui);
    ui.horizontal_centered(|ui| {
        ui.spacing_mut().item_spacing.x = space::S8;
        icons::logo(ui, 24.0);
        ui.label(Text::BodyStrong.color(crate::APP_NAME, p.text));
        let Some(at) = step.progress() else {
            return;
        };
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let total = Step::PROGRESS.len();
            let note = format!("Step {} of {total}", at + 1);
            ui.label(Text::Mono.color(note, p.text_tertiary));
            ui.add_space(space::S16);
            progress(ui, at, total);
        });
    });
}

/// The progress: a short bar per step, the current one longer, those done
/// in the accent.
fn progress(ui: &mut Ui, at: usize, total: usize) {
    let p = colors(ui);
    let (dot, wide, gap) = (6.0, 22.0, 5.0);
    let width = wide + (total - 1) as f32 * (dot + gap);
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, dot), egui::Sense::hover());
    response.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::accesskit::Role::ProgressIndicator,
            true,
            format!("Step {} of {total}", at + 1),
        )
    });
    let mut x = rect.left();
    for index in 0..total {
        let w = if index == at { wide } else { dot };
        let color = if index <= at {
            p.accent
        } else {
            p.border_strong
        };
        let bar = egui::Rect::from_min_size(egui::pos2(x, rect.top()), egui::vec2(w, dot));
        ui.painter().rect_filled(bar, dot / 2.0, color);
        x += w + gap;
    }
}

/// The foot: Back on the left; the hint and the primary action on the
/// right.
fn foot(ui: &mut Ui, flow: &mut Onboarding, ctx: &mut Ctx<'_>, out: &mut Out) {
    let p = colors(ui);
    let ready = can_continue(flow, ctx);
    ui.horizontal_centered(|ui| {
        if Button::ghost("Back")
            .icon(Icon::ArrowLeft)
            .show(ui)
            .clicked()
        {
            flow.retreat();
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let label = match flow.step {
                Step::Summary => "Keep these settings",
                _ => "Continue",
            };
            let go = Button::primary(label)
                .trailing_icon(Icon::ArrowRight)
                .size(Size::Large)
                .enabled(ready)
                .min_width(140.0)
                .show(ui);
            if go.clicked() {
                primary(flow, ctx, out);
            }
            ui.add_space(space::S12);
            if flow.step == Step::Summary {
                let view = Button::secondary(VIEW_ALL).size(Size::Large).show(ui);
                if view.clicked() {
                    out.view_settings = true;
                }
                return;
            }
            let hint = if steps::choices(flow.step) > 0 {
                "← → to choose · Enter to continue"
            } else {
                "Enter to continue"
            };
            ui.label(Text::Caption.color(hint, p.text_tertiary));
        });
    });
}
