//! The Project Creator's flows: a new project's interview and generation
//! (`ProjectMode::Creating`), and setting up an existing folder
//! (`ProjectMode::SettingUp`).
//!
//! Both live in the same [`frame`]: a bar with the way back, the rail of
//! steps, and the step in a centered column. Where a flow stands decides
//! the step:
//!
//! | Stage | When | Shows |
//! |---|---|---|
//! | blocked | no model is connected | "Connect a model to continue" |
//! | starting | the Project Creator has not said anything yet | what it is doing |
//! | talking | the interview | the shared conversation and its composer |
//! | reviewing | its proposal is open | the proposal card ([`proposal`]) |
//! | generating | the proposal was accepted | the progress rows ([`generation`]) |
//!
//! A new project's brief, written on the start page, is sent as the
//! interview's first message once the conversation opens and a model is
//! connected. Setting up an existing folder also offers "Skip the
//! interview" (a basic configuration) and "Not now" (nothing saved).

pub(crate) mod frame;
pub(crate) mod generation;
pub(crate) mod proposal;

use eframe::egui::{self, Ui};
use polywright_core::conversation::{MessageContent, Question, Role};
use polywright_core::worker::StepState;
use polywright_core::{Command, ConversationId};

use super::ShellRequest;
use super::project::Ctx;
use super::settings::SettingsSection;
use crate::icons::{self, Icon};
use crate::model::Model;
use crate::theme::{Text, Tone, colors, space};
use crate::views::{Out, Unsent, conversation, messages};
use crate::widgets::{Button, CardOpts, Confirm, Size, card, confirm_popover_keep_start, spinner};
use frame::{Bar, Heading, Part};
use proposal::{Choice, Proposal, Review};

/// Which flow it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FlowKind {
    /// A new project.
    NewProject,
    /// An existing folder without `.polywright/`.
    ExistingFolder,
}

/// A creator flow's state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CreatorFlow {
    /// Which flow.
    pub(crate) kind: FlowKind,
    /// The brief written on the start page, until it is sent as the
    /// interview's first message.
    pub(crate) brief: Option<String>,
    /// Whether "Back" waits for the user to confirm leaving the interview.
    pub(crate) confirm_back: bool,
    /// What to change about the proposal, while the user writes it.
    pub(crate) change: Option<String>,
}

impl CreatorFlow {
    /// The flow for a new project.
    pub(crate) fn new_project() -> Self {
        Self::of(FlowKind::NewProject)
    }

    /// The flow for an existing folder.
    pub(crate) fn existing_folder() -> Self {
        Self::of(FlowKind::ExistingFolder)
    }

    fn of(kind: FlowKind) -> Self {
        Self {
            kind,
            brief: None,
            confirm_back: false,
            change: None,
        }
    }
}

/// How a flow ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FlowOutcome {
    /// Show the project's workspace.
    OpenWorkspace,
}

/// The new project flow's steps.
pub(crate) const NEW_STEPS: [&str; 3] = [
    "Describe the project",
    "Shape the approach",
    "Generate workspace",
];

/// The set-up flow's steps.
pub(crate) const SETUP_STEPS: [&str; 3] = [
    "Read the project",
    "Confirm the details",
    "Generate workspace",
];

/// The new project flow's title.
pub(crate) const NEW_TITLE: &str = "Create a project with an agent";

/// What a new project's flow says about itself.
pub(crate) const NEW_NOTE: &str = "Start with intent, not a template. The creator turns the \
    conversation into the initial project model, agents, and panels.";

/// What setting up an existing folder does, in plain words.
pub(crate) const SETUP_NOTE: &str = "PolyWright keeps a small configuration with your project, \
    like an editor’s workspace settings, so the project’s panels and preferences travel with it. \
    Nothing else in your project changes.";

/// What the flow says when no model is connected.
pub(crate) const CONNECT_TITLE: &str = "Connect a model to continue";

/// Why it needs one, and what happens next.
pub(crate) const CONNECT_BODY: &str = "The Project Creator talks with you through a model. \
    Connect one in Settings, and the interview starts right away.";

/// What leaving the interview asks.
pub(crate) const LEAVE_TITLE: &str = "Leave the interview?";

/// What leaving it means, honestly: it waits while PolyWright runs, and
/// quitting ends it.
pub(crate) const LEAVE_BODY: &str = "The interview stays open while PolyWright is running: open \
    the project from Recent to pick it up. Quitting PolyWright ends it.";

/// What staying in the interview says.
pub(crate) const KEEP_GOING: &str = "Keep going";

/// A generation step's state as a progress row shows it, with the words
/// beside it.
pub(crate) fn row_state(state: &StepState) -> (crate::widgets::ProgressState, Option<&str>) {
    use crate::widgets::ProgressState;
    match state {
        StepState::Pending => (ProgressState::Pending, None),
        StepState::Running => (ProgressState::Running, None),
        StepState::Done => (ProgressState::Done, None),
        StepState::Failed(message) => (ProgressState::Failed, Some(message.as_str())),
        StepState::Skipped => (ProgressState::Skipped, None),
    }
}

/// Where a flow stands.
enum Stage {
    /// No model is connected, so the interview cannot run.
    Blocked,
    /// The Project Creator has not said anything yet.
    Starting,
    /// The interview.
    Talking,
    /// The Project Creator's proposal is open.
    Reviewing(Box<(ConversationId, Question, Proposal)>),
    /// Setting the project up.
    Generating,
}

/// Where the flow stands, from what the shell knows.
fn stage(flow: &CreatorFlow, ctx: &Ctx<'_>) -> Stage {
    let model = &*ctx.model;
    let conversation = &model.conversation;
    let creation = &model.creation;
    let no_model = model
        .setup
        .report
        .as_ref()
        .is_some_and(|report| !report.connected);
    if !creation.steps.is_empty() || creation.finished {
        Stage::Generating
    } else if no_model {
        Stage::Blocked
    } else if let Some((id, question, proposal)) = proposal::open(conversation) {
        Stage::Reviewing(Box::new((id.clone(), question.clone(), proposal)))
    } else if conversation.id.is_none()
        || (conversation.messages.is_empty()
            && conversation.turn.is_none()
            && conversation.outgoing.is_empty()
            && ctx.ui_state.unsent.is_empty()
            && flow.brief.is_none())
    {
        Stage::Starting
    } else {
        Stage::Talking
    }
}

/// The project's name as the flow says it: its configuration's, once
/// there is one, or its folder's.
pub(crate) fn project_name(ctx: &Ctx<'_>) -> String {
    match &ctx.model.project_config {
        Some(config) if !config.name.trim().is_empty() => config.name.clone(),
        _ => ctx.project.name.clone(),
    }
}

/// Send the brief as the interview's first message, once the Project
/// Creator's conversation is open and a model is connected: it shows at
/// once as the user's first message, and goes out with the frame.
fn send_brief(flow: &mut CreatorFlow, ctx: &mut Ctx<'_>) {
    let ready = ctx
        .model
        .setup
        .report
        .as_ref()
        .is_some_and(|report| report.connected);
    if ready
        && ctx.model.conversation.id.is_some()
        && let Some(text) = flow.brief.take()
    {
        ctx.ui_state.unsent.push(Unsent {
            text,
            panel: None,
            file: None,
            attachments: Vec::new(),
        });
    }
}

/// What the bar says while setting up runs: how many agents are at it, the
/// specialists and their sub-agents, such as `generating · 4 agents` while
/// the panel designer's three builders run.
pub(crate) fn generating_status(agents: u32) -> String {
    match agents {
        0 => "generating".to_string(),
        1 => "generating · 1 agent".to_string(),
        agents => format!("generating · {agents} agents"),
    }
}

/// Whether the interview has begun, so leaving it asks first and keeps it
/// running in the background.
pub(crate) fn begun(flow: &CreatorFlow, model: &Model) -> bool {
    let conversation = &model.conversation;
    flow.brief.is_some() || !conversation.messages.is_empty() || !conversation.outgoing.is_empty()
}

/// Draw `flow` over the whole window.
pub(crate) fn show(ui: &mut Ui, flow: &mut CreatorFlow, ctx: &mut Ctx<'_>) -> Option<FlowOutcome> {
    send_brief(flow, ctx);
    let setup = flow.kind == FlowKind::ExistingFolder;
    let (steps, here) = match flow.kind {
        FlowKind::NewProject => (&NEW_STEPS, "New project"),
        FlowKind::ExistingFolder => (&SETUP_STEPS, "Set up"),
    };
    let stage = stage(flow, ctx);
    let busy = ctx.model.conversation.turn.is_some();
    let finished = ctx.model.creation.finished;
    // An agent waits for the user's OK before setting up can go on.
    let waiting = !ctx.model.tasks.needs_input.is_empty();
    // It was picked back up with a step left to start, and waits for the
    // user to continue it.
    let paused = ctx.model.creation.paused;
    let generating_now = generating_status(super::project::toolbar::agents(ctx.model));
    let (status, tone, working) = match (&stage, setup) {
        (Stage::Blocked, _) => ("needs a model", Tone::Warning, false),
        (Stage::Starting, false) => ("starting", Tone::Accent, true),
        (Stage::Starting, true) => ("reading", Tone::Accent, true),
        (Stage::Talking, _) if busy => ("thinking", Tone::Accent, true),
        (Stage::Talking, _) => ("interview", Tone::Success, false),
        (Stage::Reviewing(..), _) => ("review", Tone::Warning, false),
        (Stage::Generating, _) if finished => (generation::WORKSPACE_READY, Tone::Success, false),
        (Stage::Generating, _) if waiting => ("waiting for you", Tone::Warning, false),
        (Stage::Generating, _) if paused => (generation::PAUSED, Tone::Warning, false),
        (Stage::Generating, _) => (generating_now.as_str(), Tone::Accent, true),
    };
    let current = match (&stage, setup) {
        (Stage::Generating, _) if finished => 3,
        (Stage::Generating, _) => 2,
        (Stage::Reviewing(..), true) => 1,
        (_, true) => 0,
        (_, false) => 1,
    };
    let generating = matches!(stage, Stage::Generating);
    let bar = frame::bar(
        ui,
        &Bar {
            here,
            status,
            tone,
            working,
            aside: (setup && !generating).then_some("Not now"),
        },
    );
    let mut outcome = None;
    if bar.aside {
        ctx.ui_state.consent_dismissed = true;
        outcome = Some(FlowOutcome::OpenWorkspace);
    }
    back(&bar, flow, ctx);
    frame::rail(ui, steps, current);
    let scroll = !matches!(stage, Stage::Talking);
    let pinned = matches!(stage, Stage::Reviewing(..));
    frame::content(ui, scroll, pinned, &mut |ui, part| {
        let next = match (&stage, part) {
            (Stage::Generating, _) => generation::show(ui, flow.kind, ctx),
            (Stage::Blocked, _) => {
                intro(ui, flow, ctx, Intro::Full);
                connect(ui, ctx);
                None
            }
            (Stage::Starting, _) => {
                intro(ui, flow, ctx, Intro::Full);
                starting(ui, flow, ctx);
                None
            }
            (Stage::Talking, _) => {
                intro(ui, flow, ctx, Intro::Compact);
                let mut out = Out { outbox: ctx.outbox };
                conversation::show(
                    ui,
                    crate::theme::colors(ui).base,
                    ctx.model,
                    ctx.ui_state,
                    &mut out,
                    ctx.wall,
                );
                None
            }
            (Stage::Reviewing(open), Part::Footer) => {
                let (id, question, proposal) = &**open;
                let review = Review {
                    conversation: &ctx.model.conversation,
                    id,
                    change: &mut flow.change,
                    outbox: ctx.outbox,
                    skip: flow.kind == FlowKind::ExistingFolder,
                    skipping: ctx.model.setup.initializing_state,
                };
                if proposal::actions(ui, question, proposal, review) == Some(Choice::Skip) {
                    skip_interview(ctx);
                }
                None
            }
            (Stage::Reviewing(open), Part::Body) => {
                intro(ui, flow, ctx, Intro::Review);
                let (_, question, proposal) = &**open;
                review(ui, question, proposal, ctx);
                None
            }
        };
        outcome = outcome.or(next);
    });
    outcome
}

/// Leave for the start page when the user goes back. Setting up goes on in
/// the background (the shell says so); an interview that has begun asks
/// first, and stays open in the background too.
fn back(bar: &frame::BarOut, flow: &mut CreatorFlow, ctx: &mut Ctx<'_>) {
    if bar.back_clicked {
        let creation = &ctx.model.creation;
        if !creation.under_way() && !creation.finished && begun(flow, ctx.model) {
            flow.confirm_back = true;
        } else {
            ctx.requests.push(ShellRequest::CloseProject);
        }
    }
    let confirm = Confirm {
        title: LEAVE_TITLE,
        body: LEAVE_BODY,
        confirm: "Leave",
        destructive: false,
    };
    if confirm_popover_keep_start(&bar.back, &mut flow.confirm_back, confirm, KEEP_GOING)
        == Some(true)
    {
        ctx.requests.push(ShellRequest::CloseProject);
    }
}

/// How much of the flow's heading a stage shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Intro {
    /// The tag, the title, the line under it and, for an existing folder,
    /// the way to skip the interview.
    Full,
    /// Only the tag and the title, and the way to skip: the conversation
    /// needs the room.
    Compact,
    /// The full heading without the way to skip, which the proposal card
    /// offers itself.
    Review,
}

/// The flow's heading, as much of it as `intro` asks for.
fn intro(ui: &mut Ui, flow: &CreatorFlow, ctx: &mut Ctx<'_>, intro: Intro) {
    let setup_title = format!("Set up {} for PolyWright", ctx.project.name);
    let heading = match flow.kind {
        FlowKind::NewProject => Heading {
            tag: "baked into PolyWright",
            tone: Tone::Accent,
            title: NEW_TITLE,
            subtitle: NEW_NOTE,
        },
        FlowKind::ExistingFolder => Heading {
            tag: "set up in place",
            tone: Tone::Secondary,
            title: &setup_title,
            subtitle: SETUP_NOTE,
        },
    };
    let subtitle = match intro {
        Intro::Compact => "",
        Intro::Full | Intro::Review => heading.subtitle,
    };
    frame::heading(
        ui,
        &Heading {
            subtitle,
            ..heading
        },
    );
    if intro != Intro::Review && flow.kind == FlowKind::ExistingFolder {
        skip_row(ui, ctx);
    }
}

/// "Skip the interview": save a basic configuration with the defaults, then
/// open the workspace.
fn skip_row(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    let p = colors(ui);
    if let Some(refusal) = ctx.model.setup.refusal.as_ref() {
        frame::problem(ui, refusal);
        ui.add_space(space::S8);
    }
    let mut skip = false;
    ui.horizontal(|ui| {
        let button = Button::secondary("Skip the interview")
            .size(Size::Small)
            .loading(ctx.model.setup.initializing_state);
        skip = button.show(ui).clicked();
        let hint = "Saves a basic configuration with the defaults.";
        ui.label(Text::Caption.color(hint, p.text_tertiary));
    });
    ui.add_space(space::S20);
    if skip {
        skip_interview(ctx);
    }
}

/// Save a basic configuration; the workspace opens once it is saved.
fn skip_interview(ctx: &mut Ctx<'_>) {
    ctx.ui_state.skip_setup = true;
    ctx.outbox.push(Command::InitProjectState);
}

/// What shows before the Project Creator says anything: what it is doing.
fn starting(ui: &mut Ui, flow: &CreatorFlow, ctx: &Ctx<'_>) {
    let p = colors(ui);
    let (line, hint) = match flow.kind {
        FlowKind::NewProject => (
            "Starting the Project Creator…".to_string(),
            "It reads your brief, then asks only what it needs to know.",
        ),
        FlowKind::ExistingFolder => (
            format!("Reading {}…", ctx.project.name),
            "It looks through your files first, so it only asks what it can’t tell.",
        ),
    };
    let opts = CardOpts {
        padding: space::S20,
        ..CardOpts::default()
    };
    card(ui, opts, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = space::S12;
            spinner(ui, 18.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = space::S2;
                ui.label(Text::BodyStrong.color(line, p.text));
                ui.label(Text::Callout.color(hint, p.text_secondary));
            });
        });
    });
}

/// "Connect a model to continue": the interview needs one, and Settings is
/// where it is connected.
fn connect(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    let p = colors(ui);
    let opts = CardOpts {
        padding: space::S24,
        name: CONNECT_TITLE,
        ..CardOpts::default()
    };
    let mut open = false;
    card(ui, opts, |ui| {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = space::S16;
            let (tile, _) = ui.allocate_exact_size(egui::Vec2::splat(40.0), egui::Sense::hover());
            ui.painter().rect_filled(tile, 10, p.warning_subtle);
            icons::paint(ui.painter(), tile.shrink(11.0), Icon::Sparkle, p.warning);
            ui.vertical(|ui| {
                ui.label(Text::Headline.color(CONNECT_TITLE, p.text));
                ui.add_space(space::S4);
                ui.add(
                    egui::Label::new(Text::Callout.color(CONNECT_BODY, p.text_secondary)).wrap(),
                );
                ui.add_space(space::S16);
                open = Button::primary("Connect").show(ui).clicked();
            });
        });
    });
    if open {
        ctx.ui_state.open_settings = Some(SettingsSection::Model);
    }
}

/// The proposal, after what the Project Creator said with it.
fn review(ui: &mut Ui, question: &Question, proposal: &Proposal, ctx: &Ctx<'_>) {
    let model = &*ctx.model;
    let said = model
        .conversation
        .messages
        .iter()
        .rev()
        .find_map(|message| match (&message.role, &message.content) {
            (Role::Agent, MessageContent::Text { text }) => Some(text.as_str()),
            _ => None,
        });
    if let Some(text) = said {
        let who = messages::agent_name(model.conversation.kind);
        messages::agent_message(ui, who, &mut |ui| messages::markdown(ui, text));
        ui.add_space(space::S16);
    }
    proposal::show(ui, question, proposal, &model.conversation);
}
