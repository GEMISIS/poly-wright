//! The last step, "Generate workspace": two phases (design, workspace),
//! one bar and one line saying what is happening now, driven
//! by `CreationProgress`; then the way into the project. Every step still
//! has its row behind "All steps", and a step that failed or waits for the
//! user's OK shows its row at once.
//!
//! A failed row says what happened in plain words, keeps the technical
//! detail behind "Details", and offers Retry where trying again can help:
//! saving the configuration goes back to the interview, and a scaffold or
//! panels that didn't come together are asked of the Project Agent once the
//! project opens. The agents step lists each agent that could not be made
//! with its own Try again, which has the agent creator design it again
//! from the proposal's brief (the live setup run of 2026-11-10 lost three
//! agents, and the card said nothing of them).
//!
//! Each step that ran tasks says what they cost once they have ended, and
//! the card's foot sums them: "Setup so far" while one still runs, the
//! live view client's coder included. The live setup run of 2026-11-10
//! cost $13.50, $4.90 of it that coder, and the card said nothing of it.
//!
//! A setup picked back up after a restart that comes to a step which had
//! not started is paused there: opening a project starts nothing. The
//! card says so, how far it came, and has one action, Continue setting
//! up, which starts that step; from there it carries on as it always did.

use eframe::egui::{self, Ui};
use polywright_core::Command;
use polywright_core::spend::{CallSpend, cost_words};
use polywright_core::worker::{CreationProgress, CreationStep, SetupSpend, StepSpend, StepState};

use super::frame::{self, Heading};
use super::{FlowKind, FlowOutcome, row_state};
use polywright_core::TaskId;

use crate::doing::step_words;
use crate::model::creation::{Creation, PhaseState, phase_label, step_label};
use crate::model::tasks::Tasks;
use crate::screens::project::Ctx;
use crate::screens::project::permission::PermissionUi;
use crate::theme::{Text, Tone, colors, space};
use crate::widgets::{
    Button, CardOpts, ProgressRow, ProgressState, Size, card, disclosure, divider, progress_bar,
    progress_row,
};

/// What the subtitle says while a new project is set up.
pub(crate) const NEW_BUILDING: &str = "The creator is turning the interview into a project model, \
    a starting setup, and a focused set of editable panels.";

/// What the subtitle says while an existing folder is set up.
pub(crate) const SETUP_BUILDING: &str = "The creator is saving what it learned about your project \
    and making a focused set of editable panels for it.";

/// What the subtitle says once the workspace is ready.
pub(crate) const READY: &str = "Everything the interview settled is saved with the project. \
    Open it to start working with the Project Agent.";

/// What the subtitle says when some steps failed or while setting up is
/// paused, and the tags once it is over: shared with `polywright chat`.
pub(crate) use crate::views::setup_text::{
    READY_WITH_GAPS, SOME_FAILED, WORKSPACE_READY, paused_note,
};

/// The tag, and the bar's status, while setting up is paused.
pub(crate) const PAUSED: &str = "paused";

/// A paused setup's one action: it starts the next step.
pub(crate) const CONTINUE: &str = "Continue setting up";

/// How far a paused setup came, beside its Continue: "2 of 5 steps done".
/// A step that was not needed counts; one that failed says so on its row.
pub(crate) fn steps_done(rows: &[CreationProgress]) -> String {
    let done = |row: &&CreationProgress| matches!(row.state, StepState::Done | StepState::Skipped);
    let count = rows.iter().filter(done).count();
    format!("{count} of {} steps done", rows.len())
}

/// What opens the steps behind the phases. Not "Details", which a failed
/// step already has for its technical text.
pub(crate) const DETAILS: &str = "All steps";

/// How a phase shows as a progress row.
fn phase_row_state(state: PhaseState) -> ProgressState {
    match state {
        PhaseState::Waiting => ProgressState::Pending,
        PhaseState::Running => ProgressState::Running,
        PhaseState::Done => ProgressState::Done,
        PhaseState::Failed => ProgressState::Failed,
    }
}

/// What the way into the project says while its panels are still coming.
pub(crate) const OPEN_EARLY: &str = "Open the project";

/// What is said beside it.
pub(crate) const EARLY_NOTE: &str =
    "The panels keep arriving as they're built; the toolbar counts them down.";

/// Whether the project can be opened before setting it up is over: its
/// scaffold has landed (or it had none), and another step is running: its
/// agents, panels or jobs, whose questions are answered in the project's
/// conversation. Not while setting up is paused: the card then has one
/// action, Continue setting up, and the way past it comes back once that
/// was pressed. (A pause that comes after the project was opened is
/// continued from the workspace: [`crate::screens::project::setup_strip`].)
pub(crate) fn open_early(creation: &Creation) -> bool {
    let state = |step: CreationStep| {
        let known = creation.steps.iter().find(|known| known.step == step);
        known.map(|known| known.state.clone())
    };
    let scaffolded = matches!(
        state(CreationStep::Scaffold),
        Some(StepState::Done | StepState::Skipped)
    );
    // Any step but the scaffold: the agents run beside it, before it in
    // order, and are as much a reason to open early as the panels.
    let later = creation
        .steps
        .iter()
        .any(|known| known.step != CreationStep::Scaffold && known.state == StepState::Running);
    !creation.finished && !creation.paused && scaffolded && later
}

/// What the Project Agent is asked when the user retries the live view's
/// client.
pub(crate) const RETRY_LIVE_VIEW: &str = "Add the live view client as we planned.";

/// What the Project Agent is asked when the user retries the panels.
pub(crate) const RETRY_PANELS: &str = "Suggest 2–4 starting panels for this project.";

/// The steps a flow shows, in order: every setup's three, and the steps a
/// jobs-first setup reports; an existing folder has nothing to scaffold. Version control is never one of them:
/// the Project Creator asks about it in the interview, and only when the
/// project needs it.
fn steps(kind: FlowKind, creation: &Creation) -> Vec<CreationProgress> {
    creation
        .shown()
        .into_iter()
        .map(|step| {
            creation
                .steps
                .iter()
                .find(|known| known.step == step)
                .cloned()
                .unwrap_or(CreationProgress {
                    step,
                    state: StepState::Pending,
                    detail: None,
                    retries: Vec::new(),
                })
        })
        .filter(|progress| kind == FlowKind::NewProject || progress.step != CreationStep::Scaffold)
        .collect()
}

/// What a running step is doing, when nothing more is known.
pub(crate) fn doing(step: CreationStep) -> &'static str {
    match step {
        CreationStep::SaveConfig => "Writing the configuration",
        CreationStep::DesignModel => "Designing each kind and its parts' specs",
        CreationStep::ReviewModel => "Checking the model against your request",
        CreationStep::Agents => "Setting up the project's agents",
        CreationStep::Scaffold => "Starting the setup",
        CreationStep::SlicePlan => "Planning the smallest working version",
        CreationStep::ApproveSlice => "Waiting for your OK to spend",
        CreationStep::SliceBuild => "Building the slice",
        CreationStep::Jobs => "Working out the jobs that recur",
        CreationStep::Panels => "Choosing the panels",
        CreationStep::GapReview => "Checking every kind, agent and job has a place",
        CreationStep::LiveView => "Writing the app's live view client",
    }
}

/// What a step's tasks cost, once none of them runs, as every cost reads
/// ([`cost_words`]): "$1.41", a floor when one ended with no cost
/// reported, and nothing when they cost nothing.
pub(crate) fn step_cost(spend: &StepSpend) -> Option<String> {
    if spend.running {
        return None;
    }
    cost_words(spend.micros, spend.unknown)
}

/// The row the setup conversation's turns have on the card, beside the
/// steps: they are no step, and no task.
pub(crate) const TURNS_ROW: &str = "Project Agent";

/// What the setup conversation's model calls cost, as their row says it:
/// "6 calls · $0.42"; none before one was made. It counts calls, what is
/// billed, not turns: one message the agent answers in six tool rounds
/// is six calls.
pub(crate) fn turns_cost(turns: &CallSpend) -> Option<String> {
    if turns.is_empty() {
        return None;
    }
    let counted = match turns.calls {
        1 => "1 call".to_string(),
        calls => format!("{calls} calls"),
    };
    Some(match cost_words(turns.priced_micros, turns.unpriced) {
        Some(cost) => format!("{counted} · {cost}"),
        None => counted,
    })
}

/// The card's foot: what setting up has cost, "so far" while it is not
/// `finished` or one of its tasks still runs ([`SetupSpend::said`]).
pub(crate) fn spend_line(spend: &SetupSpend, finished: bool) -> Option<String> {
    spend.said(finished)
}

/// How the user can try a failed step again, if they can.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Retry {
    /// Go back to the interview, which can propose again.
    Interview,
    /// Open the project and ask the Project Agent for this.
    Ask(CreationStep),
    /// Have the agent creator design this agent, which setting up could
    /// not make, again: its Try again.
    Agent(String),
    /// Open the project's conversation, where a design waiting for the
    /// user's OK is proposed: its Review.
    Proposal,
}

/// What a design waiting for the user's OK says after its agent's name.
pub(crate) const AWAITING: &str = ": its design waits for your OK";

/// What each failed agent's button says.
pub(crate) const TRY_AGAIN: &str = "Try again";

/// How `step` can be tried again once it failed, given whether setting up
/// is over.
fn retry(step: CreationStep, finished: bool) -> Option<Retry> {
    match step {
        CreationStep::SaveConfig => Some(Retry::Interview),
        CreationStep::Scaffold | CreationStep::Panels if finished => Some(Retry::Ask(step)),
        // The live view's client runs past "is set up": asking for it again
        // never waits for setting up to end.
        CreationStep::LiveView => Some(Retry::Ask(step)),
        _ => None,
    }
}

/// Draw the step, and return how it ends. Once it is over, the way into
/// the project comes first, above how each step went.
pub(crate) fn show(ui: &mut Ui, kind: FlowKind, ctx: &mut Ctx<'_>) -> Option<FlowOutcome> {
    let name = super::project_name(ctx);
    let creation = &ctx.model.creation;
    let (finished, failed) = (creation.finished, creation.failed());
    let (paused, running) = (creation.paused && !finished, creation.running());
    let (tag, tone, title) = match (finished, failed) {
        (true, false) => (
            WORKSPACE_READY,
            Tone::Success,
            format!("{name}’s workspace is ready"),
        ),
        (true, true) => (
            READY_WITH_GAPS,
            Tone::Warning,
            format!("{name}’s workspace is ready"),
        ),
        (false, _) if paused => (
            PAUSED,
            Tone::Warning,
            format!("Setting up {name} is paused"),
        ),
        (false, _) => (
            "generating",
            Tone::Accent,
            format!("Building {name}’s workspace"),
        ),
    };
    // Paused while an agent waits for the user's OK.
    let (tag, tone) = if !finished && !ctx.model.tasks.needs_input.is_empty() {
        ("waiting for you", Tone::Warning)
    } else {
        (tag, tone)
    };
    let note = paused_note(creation.pause, running);
    let subtitle = match (finished, failed, kind) {
        (true, true, _) => SOME_FAILED,
        (true, false, _) => READY,
        (false, _, _) if paused => note.as_str(),
        (false, _, FlowKind::NewProject) => NEW_BUILDING,
        (false, _, FlowKind::ExistingFolder) => SETUP_BUILDING,
    };
    frame::heading(
        ui,
        &Heading {
            tag,
            tone,
            title: &title,
            subtitle,
        },
    );
    let mut outcome = None;
    if paused {
        let p = colors(ui);
        let came = steps_done(&steps(kind, &ctx.model.creation));
        let mut go = false;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = space::S16;
            let carry_on = Button::primary(CONTINUE)
                .trailing_icon(crate::icons::Icon::ArrowRight)
                .size(Size::Large);
            go = carry_on.show(ui).clicked();
            ui.label(Text::Callout.color(came, p.text_secondary));
        });
        ui.add_space(space::S24);
        if go {
            ctx.outbox.push(Command::ContinueSetup);
        }
    }
    if open_early(&ctx.model.creation) {
        let p = colors(ui);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = space::S16;
            let open = Button::secondary(OPEN_EARLY)
                .trailing_icon(crate::icons::Icon::ArrowRight)
                .size(Size::Large);
            if open.show(ui).clicked() {
                outcome = Some(FlowOutcome::OpenWorkspace);
            }
            ui.label(Text::Callout.color(EARLY_NOTE, p.text_secondary));
        });
        ui.add_space(space::S24);
    }
    if finished {
        let p = colors(ui);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = space::S16;
            let open = Button::primary(format!("Open {name}"))
                .trailing_icon(crate::icons::Icon::ArrowRight)
                .size(Size::Large);
            if open.show(ui).clicked() {
                outcome = Some(FlowOutcome::OpenWorkspace);
            }
            let ready = format!("{name} is ready in its own project window.");
            ui.label(Text::Callout.color(ready, p.text_secondary));
        });
        ui.add_space(space::S24);
    }
    let rows = steps(kind, &ctx.model.creation);
    let mut chosen = None;
    let opts = CardOpts {
        padding: space::S20,
        ..CardOpts::default()
    };
    let tasks = &ctx.model.tasks;
    let creation = &ctx.model.creation;
    let view = ctx.prefs.agents;
    let permission = &mut ctx.ui_state.permission;
    card(ui, opts, |ui| {
        for phase in creation.phases() {
            let state = phase_row_state(creation.phase_state(phase));
            let said = (state == ProgressState::Failed).then_some("failed");
            progress_row(ui, phase_label(phase), state, said);
        }
        ui.add_space(space::S12);
        progress_bar(ui, creation.fraction(), "Setting up");
        let p = colors(ui);
        // Paused, a step that says why it waits shows at once, by the
        // action that carries it on.
        let says_why = |progress: &CreationProgress| {
            creation.paused && progress.state == StepState::Pending && progress.detail.is_some()
        };
        let (inline, rest): (Vec<_>, Vec<_>) = rows.iter().partition(|progress| {
            matches!(progress.state, StepState::Failed(_))
                || !progress.retries.is_empty()
                || waiting_on(progress, tasks, &creation.spend).is_some()
                || says_why(progress)
        });
        let running = |progress: &CreationProgress| {
            if says_waiting(progress) {
                return ANSWERED.to_string();
            }
            step_words(
                view,
                progress.detail.as_deref(),
                creation.doing_in(progress.step),
                doing(progress.step),
            )
        };
        let now = creation.current().and_then(|step| {
            rows.iter()
                .find(|progress| progress.step == step && progress.state == StepState::Running)
        });
        if let Some(progress) = now.filter(|progress| !inline.contains(progress)) {
            ui.add_space(space::S8);
            ui.label(Text::Callout.color(running(progress), p.text_secondary));
        }
        let cost = |progress: &CreationProgress| {
            let spend = creation.spend.step(progress.step);
            spend
                .and_then(step_cost)
                .filter(|_| progress.state != StepState::Running)
        };
        for progress in inline {
            divider(ui);
            let waiting = waiting_on(progress, tasks, &creation.spend);
            if let Some(again) = row(
                ui,
                progress,
                (finished, &running(progress), cost(progress)),
                waiting,
                permission,
            ) {
                chosen = Some(again);
            }
        }
        divider(ui);
        disclosure(ui, DETAILS, |ui| {
            for progress in rest {
                // Nothing behind All steps failed, so nothing here retries.
                row(
                    ui,
                    progress,
                    (finished, &running(progress), cost(progress)),
                    None,
                    permission,
                );
            }
            if let Some(cost) = turns_cost(&creation.spend.turns) {
                progress_row(ui, TURNS_ROW, ProgressState::Done, Some(&cost));
            }
        });
        if let Some(line) = spend_line(&creation.spend, finished) {
            divider(ui);
            ui.label(Text::Callout.color(line, p.text_secondary));
        }
    });
    match chosen {
        Some(Retry::Interview) => ctx.model.creation = Creation::default(),
        Some(Retry::Ask(step)) => {
            ask(ctx, step, &name);
            outcome = Some(FlowOutcome::OpenWorkspace);
        }
        Some(Retry::Agent(id)) => ctx.outbox.push(Command::RetrySetupAgent(id)),
        Some(Retry::Proposal) => {
            ctx.ui_state.ask_agent(None);
            outcome = Some(FlowOutcome::OpenWorkspace);
        }
        None => {}
    }
    outcome
}

/// The request a running step waits on the user for, by interaction id:
/// one from the step's own task (the scaffolder's, for the scaffold; the
/// coder `spend` lists, for the live view), or any while the step says it
/// waits for the user. None once the user has answered.
pub(crate) fn waiting_on<'a>(
    progress: &CreationProgress,
    tasks: &'a Tasks,
    spend: &SetupSpend,
) -> Option<&'a str> {
    if progress.state != StepState::Running {
        return None;
    }
    let says = says_waiting(progress);
    tasks
        .needs_input
        .iter()
        .filter(|(task, _)| !tasks.answering.contains(*task))
        .find(|(task, _)| says || owns(progress.step, task, tasks, spend))
        .map(|(_, request)| request.interaction.as_str())
}

/// Whether a step's own words say it waits for the user, as the project
/// service writes them while a task's request is open.
fn says_waiting(progress: &CreationProgress) -> bool {
    progress
        .detail
        .as_deref()
        .is_some_and(|detail| detail.starts_with(WAITING_PREFIX))
}

/// How the project service starts a step's detail while its task waits
/// for the user.
pub(crate) const WAITING_PREFIX: &str = "Waiting for you";

/// What a step waiting for the user's OK says.
pub(crate) const WAITING_OK: &str = "Waiting for your OK";

/// What a step says once the user has answered its request, until it
/// reports again.
pub(crate) const ANSWERED: &str = "Carrying on with your answer";

/// The link that opens the request a step waits on.
pub(crate) const REVIEW: &str = "Review";

/// The tag of a step that waits and says why beneath its row.
pub(crate) const WAITING: &str = "waiting";

/// Whether `task` is one `step` runs: the Project Creator's scaffolder
/// runs the scaffold, and the live view's coder is the task setting up
/// recorded for it (`spend`), so its row waits on its command requests.
fn owns(step: CreationStep, task: &TaskId, tasks: &Tasks, spend: &SetupSpend) -> bool {
    match step {
        CreationStep::Scaffold => tasks
            .get(task)
            .is_some_and(|record| record.specialist == SCAFFOLDER),
        CreationStep::LiveView => spend
            .step(step)
            .is_some_and(|spent| spent.tasks.contains(task)),
        _ => false,
    }
}

/// The specialist the Project Creator scaffolds a new project with.
pub(crate) const SCAFFOLDER: &str = "scaffolder";

/// One step's row: its progress, saying `running` while it runs (whether
/// setting up is `finished` decides its retry), and when it failed, what
/// happened, the details and Retry. Once it is over, what its tasks
/// `cost` follows what it came to. While it waits on the user's OK for
/// `waiting`, it says so and offers Review, which opens the permission
/// dialog on it. Returns the retry the user chose.
fn row(
    ui: &mut Ui,
    progress: &CreationProgress,
    (finished, running, cost): (bool, &str, Option<String>),
    waiting: Option<&str>,
    permission: &mut PermissionUi,
) -> Option<Retry> {
    let p = colors(ui);
    let (state, failure) = row_state(&progress.state);
    let label = step_label(progress.step);
    if let Some(interaction) = waiting {
        let shown = ProgressRow::new(label, ProgressState::Waiting)
            .detail(Some(WAITING_OK))
            .action(REVIEW)
            .show(ui);
        if shown.action.is_some_and(|link| link.clicked()) {
            permission.review(Some(interaction));
        }
        return None;
    }
    // A step that waits says why in a sentence: whole, beneath its row,
    // never cut to fit beside it.
    let waits = match (&progress.state, progress.detail.as_deref()) {
        (StepState::Pending, Some(why)) => Some(why),
        _ => None,
    };
    let detail = match (&progress.state, progress.detail.as_deref()) {
        (StepState::Failed(_), _) => Some("failed"),
        (StepState::Pending, Some(_)) => Some(WAITING),
        (StepState::Running, _) => Some(running),
        // A done row says "done", then what its tasks cost once they have.
        (StepState::Done, _) => cost.is_some().then_some("done"),
        (_, detail) => detail,
    };
    let detail = match (detail, cost) {
        (Some(detail), Some(cost)) => Some(format!("{detail} · {cost}")),
        (detail, cost) => cost.or(detail.map(str::to_string)),
    };
    progress_row(ui, label, state, detail.as_deref());
    if let Some(why) = waits {
        let indent = egui::Margin {
            left: 34,
            right: 0,
            top: 0,
            bottom: space::S12 as i8,
        };
        egui::Frame::NONE.inner_margin(indent).show(ui, |ui| {
            ui.add(egui::Label::new(Text::Callout.color(why, p.text_secondary)).wrap());
        });
    }
    if failure.is_none() && progress.retries.is_empty() {
        return None;
    }
    let mut again = None;
    egui::Frame::NONE
        .inner_margin(egui::Margin {
            left: 34,
            right: 0,
            top: 0,
            bottom: space::S12 as i8,
        })
        .show(ui, |ui| {
            if let Some(message) = &failure {
                ui.add(egui::Label::new(Text::Callout.color(*message, p.text_secondary)).wrap());
                ui.add_space(space::S8);
            }
            // Each agent that could not be made has its own Try again; one
            // whose design waits for the user's OK, a Review that opens the
            // conversation its proposal is in.
            for agent in &progress.retries {
                ui.horizontal(|ui| {
                    let (said, action, chosen) = match agent.awaiting {
                        true => (AWAITING, REVIEW, Retry::Proposal),
                        false => ("", TRY_AGAIN, Retry::Agent(agent.id.clone())),
                    };
                    let line = format!("{}{said}", agent.name);
                    ui.label(Text::Callout.color(line, p.text_secondary));
                    let name = format!("{action} {}", agent.name);
                    let button = Button::secondary(action).size(Size::Small).name(name);
                    if button.show(ui).clicked() {
                        again = Some(chosen);
                    }
                });
            }
            if failure.is_none() {
                return;
            }
            ui.horizontal(|ui| {
                if let Some(how) = retry(progress.step, finished) {
                    let name = format!("Retry {}", label.to_lowercase());
                    let button = Button::secondary("Retry").size(Size::Small).name(name);
                    if button.show(ui).clicked() {
                        again = Some(how);
                    }
                }
                if let Some(detail) = &progress.detail {
                    disclosure(ui, "Details", |ui| {
                        ui.add(egui::Label::new(Text::Mono.color(detail, p.text_tertiary)).wrap());
                    });
                }
            });
        });
    again
}

/// Ask the Project Agent to do what `step` didn't, in the conversation it
/// opened once setting up was over, and open the drawer to show it.
fn ask(ctx: &mut Ctx<'_>, step: CreationStep, name: &str) {
    let text = match step {
        CreationStep::Scaffold => format!("Set {name} up as we planned."),
        CreationStep::LiveView => RETRY_LIVE_VIEW.to_string(),
        _ => RETRY_PANELS.to_string(),
    };
    ctx.ui_state.ask_agent(None);
    ctx.ui_state.unsent.push(crate::views::Unsent {
        text,
        panel: None,
        file: None,
        attachments: Vec::new(),
    });
}
