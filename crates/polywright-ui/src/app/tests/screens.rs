//! How a project starts and is set up, in the Project Agent's chat: what a
//! blank project is asked, what a look through a folder found, the Project
//! Creator's plan as a card among the messages, and the setting-up card at
//! the top of the chat.

use eframe::App as _;
use eframe::egui;
use egui::accesskit::Role as AccessRole;
use egui_kittest::kittest::{NodeT, Queryable};
use polywright_core::conversation::{
    Answer, ConversationKind, CreatorMode, MessageContent, Question, QuestionOption, Role,
};
use polywright_core::manifest::ProjectManifest;
use polywright_core::setup::SetupReport;
use polywright_core::suggestion::{Found, Reading, Suggestion};
use polywright_core::worker::{
    CreationProgress, CreationStep, ProposalCommand, SetupPause, StepState,
};
use polywright_core::workspace::WorkspaceManifest;
use polywright_core::{Command, Event, QuestionId, Subject, TurnId};
use polywright_testkit::{FakeStorage, tracing_guard};

use super::{LaunchConfig, ROOT, Rig, Setup, config, sample_entries, summary};
use crate::screens::creator::generation::{
    self, CONTINUE, DETAILS, DISMISS, PAUSED, READY_WITH_GAPS, RETRY_PANELS, SOME_FAILED,
    WORKSPACE_READY, doing,
};
use crate::screens::creator::row_state;
use crate::tests::fixtures::{TODO_VIEW, conv, message, question, ready_report, text, view};
use crate::views::DrawerTab;
use crate::views::conversation::empty::STARTERS;
use crate::views::conversation::start::{
    LOOK_DEEPER, LOOK_DEEPER_NOTE, OFFER_TITLE, PLAN, PLANNING_BODY, PLANNING_TITLE, READING,
    SUGGEST_AS_I_GO, SUGGESTIONS, WELCOME_BODY, WELCOME_TITLE,
};
use crate::widgets::ProgressState;

/// What heads the lines saying what the Project Agent can help with.
const HELP: &str = "WHAT I CAN HELP WITH";

/// A report for a folder PolyWright never saw, with a model connected.
pub(super) fn fresh() -> SetupReport {
    SetupReport {
        project_state: false,
        ..ready_report()
    }
}

/// Answer `rig`'s first requests with `report` and what a look through
/// the folder `found`, and let it settle.
pub(super) fn answered(mut rig: Rig, report: SetupReport, found: Option<Found>) -> Rig {
    rig.commands();
    rig.answer_startup(report, Vec::new());
    if let Some(found) = found {
        rig.emit(Event::Found(found));
    }
    rig.load(Ok(summary(sample_entries(), false)));
    rig
}

/// A window on a project that is set up, its chat open and empty.
pub(super) fn workspace() -> Rig {
    answered(Rig::new(), ready_report(), None)
}

/// A window that was launched on a project made a moment ago.
fn made_now(storage: Option<FakeStorage>) -> Rig {
    Setup {
        config: LaunchConfig {
            creator: true,
            ..config()
        },
        storage,
        ..Setup::default()
    }
    .build()
}

/// A window on a project made a moment ago, with nothing in it.
fn blank() -> Rig {
    answered(made_now(None), ready_report(), Some(Found::default()))
}

/// What a look through a folder with a game in it says.
pub(super) fn game() -> Found {
    Found {
        headline: "This looks like a game project.".to_string(),
        facts: vec!["42 files in 1 folder".to_string(), "Uses git".to_string()],
        suggestions: vec![
            Suggestion {
                id: "game/level-editor".to_string(),
                title: "Level editor".to_string(),
                why: "The levels, laid out.".to_string(),
                request: "Add a panel for this project: Level editor.".to_string(),
            },
            Suggestion {
                id: "game/sprite-board".to_string(),
                title: "Sprite board".to_string(),
                why: "Every sprite, by sheet.".to_string(),
                request: "Add a panel for this project: Sprite board.".to_string(),
            },
        ],
        reading: Reading::NotAsked,
    }
}

/// A window on a folder PolyWright never saw, with a game in it.
pub(super) fn found_game() -> Rig {
    answered(Rig::new(), fresh(), Some(game()))
}

/// A window whose chat is the Project Creator's interview in `mode`, with
/// `messages`.
pub(super) fn planning_in(
    mode: CreatorMode,
    messages: Vec<polywright_core::conversation::Message>,
) -> Rig {
    let report = match mode {
        CreatorMode::NewProject => ready_report(),
        CreatorMode::ExistingProject => fresh(),
    };
    let mut rig = answered(Rig::new(), report, None);
    rig.emit(Event::ConversationOpened {
        conversation: conv(),
        messages,
        kind: ConversationKind::Creator(mode),
    });
    rig.harness.run();
    rig.commands();
    rig
}

/// A window whose chat is the interview that plans a new project.
pub(super) fn planning() -> Rig {
    planning_in(CreatorMode::NewProject, Vec::new())
}

fn progress(step: CreationStep, state: StepState, detail: Option<&str>) -> Event {
    Event::CreationProgress(CreationProgress {
        step,
        state,
        detail: detail.map(str::to_string),
        retries: Vec::new(),
    })
}

fn finished() -> Event {
    Event::CreationFinished {
        conversation: conv(),
        made: Vec::new(),
    }
}

/// The Project Creator's proposal, as it asks it.
pub(super) fn proposal(new: bool) -> Question {
    let (verb, accept) = if new {
        ("Create", "Create it")
    } else {
        ("Set up", "Set it up")
    };
    Question {
        id: QuestionId("proposal".to_string()),
        prompt: format!(
            "{verb} \"Northstar\"?\n\nA planning app.\n\nKind: desktop app\nTools: Tauri, \
             TypeScript\nWhy: Offline first.\n\nThis saves the configuration."
        ),
        options: vec![
            QuestionOption {
                label: accept.to_string(),
                description: String::new(),
            },
            QuestionOption {
                label: "Change something".to_string(),
                description: String::new(),
            },
        ],
        ..question("proposal")
    }
}

pub(super) fn asked(question: Question) -> Event {
    Event::MessageAdded {
        conversation: conv(),
        message: message(Role::Agent, MessageContent::Question(question)),
    }
}

/// How far down the window `node` is drawn.
fn top(node: &egui_kittest::Node<'_>) -> f32 {
    node.rect().top()
}

/// Click the lowest control named `label`: the card's, where the window's
/// frame has one so named too.
pub(super) fn click_lowest(rig: &mut Rig, label: &str) {
    rig.harness
        .query_all_by_label(label)
        .filter(|node| node.accesskit_node().role() != AccessRole::Label)
        .max_by(|a, b| top(a).total_cmp(&top(b)))
        .expect("a control so named")
        .click_accesskit();
    rig.harness.step();
    rig.harness.step();
}

/// Write `text` in the field for what to change about the plan, which is
/// above the chat's own.
pub(super) fn write_change(rig: &mut Rig, text: &str) {
    let field = rig
        .harness
        .query_all_by_role_and_label(AccessRole::MultilineTextInput, "Message")
        .min_by(|a, b| top(a).total_cmp(&top(b)))
        .expect("the field for the change");
    field.focus();
    field.type_text(text);
    rig.harness.step();
    rig.harness.step();
}

/// Click Send beside the field for what to change about the plan.
pub(super) fn send_change(rig: &mut Rig) {
    rig.harness
        .query_all_by_label("Send")
        .min_by(|a, b| top(a).total_cmp(&top(b)))
        .expect("the change's Send")
        .click_accesskit();
    rig.harness.step();
    rig.harness.step();
}

/// The answer `answer` to the plan, as the service is sent it.
pub(super) fn answer(answer: Answer) -> Command {
    Command::AnswerQuestion {
        conversation: conv(),
        question: QuestionId("proposal".to_string()),
        answer,
    }
}

/// `text` sent to the Project Agent.
fn said(text: &str) -> Command {
    Command::SendMessage {
        conversation: conv(),
        text: text.to_string(),
        panel: None,
        attachments: Vec::new(),
    }
}

#[test]
fn a_new_project_opens_on_its_workspace_and_is_asked_what_it_is() {
    let _trace = tracing_guard();
    let rig = made_now(None);
    let first = rig.commands();
    assert_eq!(
        first[..3],
        [
            Command::InitProjectState,
            Command::SaveProjectConfig(ProjectManifest::named("todo-web")),
            Command::LoadSummary,
        ],
        "creating it asked for its state"
    );
    let starts_work = |command: &Command| {
        matches!(
            command,
            Command::StartCreator(_) | Command::SendMessage { .. } | Command::LookDeeper
        )
    };
    assert!(!first.iter().any(starts_work), "opening it runs no model");

    let rig = answered(rig, ready_report(), Some(Found::default()));
    assert!(rig.project_screen().ui_state.drawer_open);
    assert!(rig.has_label("Project start"), "the workspace");
    assert!(rig.has_label(WELCOME_TITLE));
    assert!(rig.has_label(WELCOME_BODY));
    assert!(rig.has_label(PLAN));
    assert!(!rig.has_label(HELP), "nothing else yet");
    assert!(!rig.has_label(STARTERS[0]));
    assert!(rig.commands().is_empty(), "the card starts nothing");
}

#[test]
fn plan_it_with_me_starts_the_interview_in_the_chat() {
    let _trace = tracing_guard();
    let mut rig = blank();
    rig.click(PLAN);
    assert_eq!(
        rig.commands(),
        [Command::StartCreator(CreatorMode::NewProject)]
    );
    rig.emit(Event::ConversationOpened {
        conversation: conv(),
        messages: Vec::new(),
        kind: ConversationKind::Creator(CreatorMode::NewProject),
    });
    rig.harness.run();
    assert!(rig.has_label(PLANNING_TITLE));
    assert!(rig.has_label(PLANNING_BODY));
    assert!(!rig.has_label(WELCOME_TITLE));
    assert!(!rig.has_label(HELP));
    assert!(rig.has_label("Project start"), "the workspace stays");
}

#[test]
fn without_a_model_the_welcome_does_not_offer_to_plan() {
    let _trace = tracing_guard();
    let report = SetupReport {
        connected: false,
        ..ready_report()
    };
    let rig = answered(made_now(None), report, Some(Found::default()));
    assert!(rig.has_label(WELCOME_TITLE));
    assert!(!rig.has_label(PLAN));
}

#[test]
fn a_blank_project_is_offered_a_plan_after_what_was_said() {
    let _trace = tracing_guard();
    let mut rig = blank();
    rig.emit(Event::MessageAdded {
        conversation: conv(),
        message: text(Role::User, "A puzzle game about tides."),
    });
    rig.emit(Event::TurnStarted {
        conversation: conv(),
        turn: TurnId("t1".to_string()),
    });
    rig.harness.run();
    assert!(!rig.has_label(WELCOME_TITLE), "the conversation began");
    assert!(!rig.has_label(OFFER_TITLE), "not while the agent answers");
    rig.emit(Event::MessageAdded {
        conversation: conv(),
        message: text(Role::Agent, "A level editor would help."),
    });
    rig.emit(Event::TurnFinished {
        conversation: conv(),
        turn: TurnId("t1".to_string()),
    });
    rig.harness.run();
    assert!(rig.has_label(OFFER_TITLE));
    assert!(rig.has_label(SUGGEST_AS_I_GO));
    rig.commands();
    click_lowest(&mut rig, PLAN);
    assert_eq!(
        rig.commands(),
        [Command::StartCreator(CreatorMode::NewProject)]
    );
}

#[test]
fn declining_the_plan_is_remembered() {
    let _trace = tracing_guard();
    let said_so = vec![text(Role::User, "A puzzle game about tides.")];
    let mut rig = made_now(Some(FakeStorage::default()));
    rig.commands();
    rig.answer_startup(ready_report(), said_so.clone());
    rig.emit(Event::Found(Found::default()));
    rig.load(Ok(summary(sample_entries(), false)));
    assert!(rig.has_label(OFFER_TITLE));
    rig.commands();
    click_lowest(&mut rig, SUGGEST_AS_I_GO);
    rig.harness.run();
    assert!(!rig.has_label(OFFER_TITLE));
    assert!(rig.commands().is_empty(), "declining starts nothing");
    assert!(rig.app().prefs.projects[ROOT].plan_declined);

    // The next time the project opens, it is not offered again.
    let mut storage = FakeStorage::default();
    rig.harness.state_mut().save(&mut storage);
    let mut again = made_now(Some(storage));
    again.commands();
    again.answer_startup(ready_report(), said_so);
    again.emit(Event::Found(Found::default()));
    again.load(Ok(summary(sample_entries(), false)));
    assert!(again.has_label("A puzzle game about tides."));
    assert!(!again.has_label(OFFER_TITLE));
}

#[test]
fn a_folder_polywright_never_saw_opens_on_its_workspace_and_says_what_it_found() {
    let _trace = tracing_guard();
    let rig = found_game();
    assert!(rig.has_label("Project start"), "the workspace");
    assert!(rig.has_label("This looks like a game project."));
    assert!(rig.has_label("42 files in 1 folder · Uses git"));
    assert!(rig.has_label(&SUGGESTIONS.to_uppercase()));
    assert!(rig.has_label("Level editor"));
    assert!(rig.has_label("The levels, laid out."));
    assert!(rig.has_label("Sprite board"));
    assert!(rig.has_label(LOOK_DEEPER));
    assert!(rig.has_label(LOOK_DEEPER_NOTE));
    assert!(rig.has_label(HELP), "and what the agent can do");
    assert!(rig.has_label(STARTERS[0]));
    assert!(!rig.has_label(WELCOME_TITLE));
    assert!(
        rig.commands().is_empty(),
        "looking at it writes nothing and runs no model"
    );
}

#[test]
fn adding_a_suggestion_opens_its_proposal_and_has_the_project_s_state_made_first() {
    let _trace = tracing_guard();
    let mut rig = found_game();
    rig.reveal_and_click("Add Level editor");
    assert_eq!(
        rig.commands(),
        [
            Command::InitProjectState,
            Command::Proposal(ProposalCommand::Start {
                words: "Add a panel for this project: Level editor.".to_string(),
                reworks: None,
            }),
        ]
    );
    rig.harness.run();
    assert!(!rig.has_label("Add Level editor"), "its row goes");
    assert!(rig.has_label("Add Sprite board"));

    // A project with its state already there is sent the proposal alone.
    let mut rig = answered(Rig::new(), ready_report(), Some(game()));
    rig.reveal_and_click("Add Sprite board");
    assert_eq!(
        rig.commands(),
        [Command::Proposal(ProposalCommand::Start {
            words: "Add a panel for this project: Sprite board.".to_string(),
            reworks: None,
        })]
    );
}

#[test]
fn not_now_sets_a_suggestion_aside_for_good() {
    let _trace = tracing_guard();
    let mut rig = found_game();
    rig.reveal_and_click("Not now: Level editor");
    rig.harness.run();
    assert!(!rig.has_label("Add Level editor"));
    assert!(rig.has_label("Add Sprite board"));
    assert!(rig.commands().is_empty(), "nothing is sent");
    rig.reveal_and_click("Not now: Sprite board");
    rig.harness.run();
    assert!(
        !rig.has_label(&SUGGESTIONS.to_uppercase()),
        "none left to head"
    );
    assert!(rig.has_label("This looks like a game project."));
    let settled = &rig.app().prefs.projects[ROOT].settled_suggestions;
    assert!(settled.contains("game/level-editor") && settled.contains("game/sprite-board"));
}

#[test]
fn look_deeper_has_the_project_read_and_says_so() {
    let _trace = tracing_guard();
    let mut rig = found_game();
    rig.reveal_and_click(LOOK_DEEPER);
    assert_eq!(rig.commands(), [Command::LookDeeper]);
    rig.harness.run();
    assert!(rig.has_label(READING), "at once");
    assert!(!rig.has_label(LOOK_DEEPER));
    rig.emit(Event::Found(Found {
        headline: "A platformer about a lighthouse keeper.".to_string(),
        reading: Reading::Read,
        ..game()
    }));
    rig.harness.run();
    assert!(rig.has_label("A platformer about a lighthouse keeper."));
    assert!(!rig.has_label(READING));
    assert!(!rig.has_label(LOOK_DEEPER), "it was read");

    // No model, no way to ask for one to read it.
    let report = SetupReport {
        connected: false,
        ..fresh()
    };
    let rig = answered(Rig::new(), report, Some(game()));
    assert!(rig.has_label("This looks like a game project."));
    assert!(!rig.has_label(LOOK_DEEPER));
}

#[test]
fn a_project_past_its_start_shows_neither_card() {
    let _trace = tracing_guard();
    // It has a panel.
    let mut rig = found_game();
    rig.emit(Event::Workspace(WorkspaceManifest {
        views: vec![view("todos", "Todos", TODO_VIEW, true)],
    }));
    rig.harness.run();
    assert!(!rig.has_label("This looks like a game project."));
    assert!(rig.has_label(HELP));

    // Setting it up has begun.
    let mut rig = blank();
    rig.emit(progress(CreationStep::SaveConfig, StepState::Running, None));
    rig.harness.run();
    assert!(!rig.has_label(WELCOME_TITLE));
    assert!(rig.has_label(HELP));

    // Nothing was said of the folder yet.
    let rig = workspace();
    assert!(!rig.has_label(WELCOME_TITLE));
    assert!(rig.has_label(HELP));
}

#[test]
fn the_plan_is_a_card_in_the_chat_that_creates_the_project() {
    let _trace = tracing_guard();
    let mut rig = planning_in(
        CreatorMode::NewProject,
        vec![text(Role::Agent, "Here is the plan.")],
    );
    rig.emit(asked(proposal(true)));
    rig.harness.run();
    assert!(rig.has_label("Here is the plan."));
    assert!(rig.has_label("Create Northstar"));
    assert!(rig.has_label("hard to change later"));
    assert!(rig.has_label("Offline first."));
    assert!(rig.has_label("TOOLS") && rig.has_label("TypeScript"));
    assert!(rig.has_label("This saves the configuration."));
    assert!(rig.has_label("Project start"), "the workspace stays usable");
    rig.commands();
    rig.reveal_and_click("Create Northstar");
    assert_eq!(rig.commands(), [answer(Answer::Option(0))]);
    assert!(rig.has_label("Create Northstar"), "until setting up starts");
    rig.emit(Event::Refused {
        subject: Subject::Question(QuestionId("proposal".to_string())),
        message: "That answer could not be sent.".to_string(),
    });
    rig.harness.run();
    assert!(rig.has_label("That answer could not be sent."));
}

#[test]
fn change_something_sends_what_to_change_back_to_the_interview() {
    let _trace = tracing_guard();
    let mut rig = planning();
    rig.emit(asked(proposal(true)));
    rig.harness.run();
    rig.commands();
    rig.reveal_and_click("Change something");
    rig.harness.run();
    assert!(rig.has_label("What should change?"));
    rig.reveal_and_click("Cancel");
    rig.harness.run();
    assert!(!rig.has_label("What should change?"));

    rig.reveal_and_click("Change something");
    rig.harness.run();
    write_change(&mut rig, "Use SQLite");
    send_change(&mut rig);
    rig.harness.run();
    assert_eq!(
        rig.commands(),
        [answer(Answer::Text("Use SQLite".to_string()))]
    );
    assert!(!rig.has_label("Create Northstar"), "back to the interview");
    assert!(!rig.has_label("What should change?"));
}

#[test]
fn enter_sends_the_change_too() {
    let _trace = tracing_guard();
    let mut rig = planning();
    rig.emit(asked(proposal(true)));
    rig.harness.run();
    rig.reveal_and_click("Change something");
    rig.harness.run();
    rig.commands();
    write_change(&mut rig, "Smaller");
    rig.harness.key_press(egui::Key::Enter);
    rig.harness.run();
    assert_eq!(
        rig.commands(),
        [answer(Answer::Text("Smaller".to_string()))]
    );
}

#[test]
fn a_folder_s_plan_sets_it_up() {
    let _trace = tracing_guard();
    let mut rig = planning_in(CreatorMode::ExistingProject, Vec::new());
    assert!(rig.has_label(PLANNING_TITLE));
    rig.emit(asked(proposal(false)));
    rig.harness.run();
    assert!(!rig.has_label(PLANNING_TITLE));
    rig.commands();
    rig.reveal_and_click("Set up Northstar");
    assert_eq!(rig.commands(), [answer(Answer::Option(0))]);
}

#[test]
fn a_proposal_without_its_facts_still_reads() {
    let _trace = tracing_guard();
    let mut rig = planning_in(CreatorMode::ExistingProject, Vec::new());
    rig.emit(asked(Question {
        prompt: "Set up \"todo\"?\n\nKind: \n\nNothing else changes.".to_string(),
        ..proposal(false)
    }));
    rig.harness.run();
    assert!(rig.has_label("Set up todo"));
    assert!(rig.has_label("Nothing else changes."));
    assert!(!rig.has_label("TOOLS"));
    assert!(!rig.has_label("WHY"));
}

#[test]
fn setting_up_shows_as_a_card_in_the_chat_and_is_dismissed_once_it_is_over() {
    let _trace = tracing_guard();
    let mut rig = workspace();
    assert!(!rig.has_label("Setting up todo-web"), "nothing began");
    rig.emit(progress(CreationStep::Panels, StepState::Pending, None));
    rig.emit(progress(CreationStep::SaveConfig, StepState::Done, None));
    rig.emit(progress(
        CreationStep::Scaffold,
        StepState::Running,
        Some("Installing packages"),
    ));
    rig.harness.run();
    assert!(rig.has_label("Setting up todo-web"));
    assert!(rig.has_label("setting up"));
    assert!(rig.has_label("Project start"), "the workspace stays usable");
    assert!(rig.has_label("Design: running"));
    assert!(rig.has_label("Workspace: pending"));
    assert!(!rig.has_label(DISMISS), "not while it runs");
    assert!(
        !rig.has_label("Save project configuration: done"),
        "behind All steps"
    );
    rig.reveal_and_click(DETAILS);
    assert!(rig.has_label("Save project configuration: done"));
    assert!(
        !rig.has_label("Set up version control: skipped"),
        "never a step"
    );
    assert!(rig.has_label("Set up the project: running"));
    assert!(rig.has_label("Generate the workspace panels: pending"));

    rig.emit(progress(CreationStep::Scaffold, StepState::Done, None));
    rig.emit(progress(
        CreationStep::Panels,
        StepState::Running,
        Some("Building 3 panels"),
    ));
    rig.harness.run();
    let row = rig
        .harness
        .get_by_label("Generate the workspace panels: running");
    assert_eq!(row.value().as_deref(), Some("Building 3 panels"));

    rig.emit(progress(
        CreationStep::Panels,
        StepState::Done,
        Some("3 panels"),
    ));
    rig.emit(finished());
    rig.harness.run();
    assert!(rig.has_label("todo-web’s workspace is ready"));
    assert!(rig.has_label(WORKSPACE_READY));
    assert!(!rig.has_label(SOME_FAILED));
    rig.reveal_and_click(DISMISS);
    rig.harness.run();
    assert!(!rig.has_label("todo-web’s workspace is ready"));
    assert!(rig.project_screen().ui_state.setup_seen);
}

#[test]
fn a_paused_setup_says_so_on_the_card_and_continues_from_the_strip() {
    let _trace = tracing_guard();
    let mut rig = workspace();
    rig.emit(progress(CreationStep::SaveConfig, StepState::Done, None));
    rig.emit(progress(
        CreationStep::Panels,
        StepState::Pending,
        Some("Waits for you to continue."),
    ));
    rig.emit(Event::CreationPaused(SetupPause::ReadBack));
    rig.harness.run();
    assert!(rig.has_label("Setting up todo-web is paused"));
    assert!(rig.has_label(PAUSED));
    assert!(rig.has_label("1 of 3 steps done"));
    // A step that says why it waits shows at once, in a whole sentence.
    assert!(rig.has_label("Generate the workspace panels: pending"));
    assert!(rig.has_label("Waits for you to continue."));
    assert_eq!(
        rig.label_count(CONTINUE),
        1,
        "the strip's: one in the window"
    );
    rig.commands();
    rig.click(CONTINUE);
    assert_eq!(rig.commands(), [Command::ContinueSetup]);
    rig.harness.run();
    assert!(!rig.has_label(CONTINUE));
    assert!(rig.has_label("Setting up todo-web"));
}

#[test]
fn the_card_uses_the_configured_name_once_there_is_one() {
    let _trace = tracing_guard();
    let mut rig = workspace();
    rig.emit(progress(CreationStep::SaveConfig, StepState::Running, None));
    rig.emit(Event::ProjectConfig(Some(ProjectManifest::named(
        "Northstar",
    ))));
    rig.harness.run();
    assert!(rig.has_label("Setting up Northstar"));
    rig.emit(Event::ProjectConfig(Some(ProjectManifest::named(" "))));
    rig.harness.run();
    assert!(rig.has_label("Setting up todo-web"));
}

#[test]
fn running_steps_say_what_they_are_doing() {
    assert_eq!(doing(CreationStep::SaveConfig), "Writing the configuration");
    assert_eq!(doing(CreationStep::Scaffold), "Starting the setup");
    assert_eq!(doing(CreationStep::Panels), "Choosing the panels");
    for step in [
        CreationStep::DesignModel,
        CreationStep::ReviewModel,
        CreationStep::SlicePlan,
        CreationStep::ApproveSlice,
        CreationStep::SliceBuild,
        CreationStep::Jobs,
        CreationStep::GapReview,
    ] {
        assert!(doing(step).len() > 10, "{step:?}");
    }
    // The model's own stages are named, now and as they run.
    use crate::model::creation::{Phase, phase_of, step_label, step_now};
    assert_eq!(phase_of(CreationStep::DesignModel), Phase::Design);
    assert_eq!(step_label(CreationStep::DesignModel), "Design the model");
    assert_eq!(step_label(CreationStep::ReviewModel), "Review the model");
    assert_eq!(step_now(CreationStep::DesignModel), "Designing the model");
    assert_eq!(step_now(CreationStep::ReviewModel), "Reviewing the model");
    assert_eq!(phase_of(CreationStep::ReviewModel), Phase::Design);
}

#[test]
fn a_step_says_what_its_tasks_cost_once_they_have_ended() {
    use crate::screens::creator::generation::{spend_line, step_cost, turns_cost};
    use polywright_core::worker::{SetupSpend, StepSpend};
    let spent = |micros, unknown, running| StepSpend {
        step: CreationStep::LiveView,
        micros,
        unknown,
        running,
        tasks: Vec::new(),
    };
    assert_eq!(
        step_cost(&spent(4_900_000, false, true)),
        None,
        "still running"
    );
    assert_eq!(
        step_cost(&spent(4_900_000, false, false)).as_deref(),
        Some("$4.90")
    );
    assert_eq!(
        step_cost(&spent(1_000_000, true, false)).as_deref(),
        Some("at least $1.00")
    );
    assert_eq!(
        step_cost(&spent(0, true, false)).as_deref(),
        Some("cost unknown")
    );
    assert_eq!(
        spend_line(&SetupSpend::default(), false),
        None,
        "nothing ran yet"
    );
    let over = SetupSpend {
        steps: vec![spent(4_900_000, false, false)],
        turns: Default::default(),
    };
    assert_eq!(spend_line(&over, true).as_deref(), Some("Setup: $4.90"));
    assert_eq!(
        spend_line(&over, false).as_deref(),
        Some("Setup so far: $4.90")
    );
    // The setup conversation's turns alone are worth a line, and a row.
    use crate::tests::fixtures::call;
    let turns = polywright_core::spend::CallSpend::default();
    assert_eq!(turns_cost(&turns), None, "no call made");
    let turns = turns.and(call(Some(150_000)));
    assert_eq!(turns_cost(&turns).as_deref(), Some("1 call · $0.15"));
    // One message's six tool rounds are six calls, and say so.
    let six = (0..6).fold(polywright_core::spend::CallSpend::default(), |sum, _| {
        sum.and(call(Some(10_000)))
    });
    assert_eq!(turns_cost(&six).as_deref(), Some("6 calls · $0.06"));
    // Calls that cost nothing say how many, and no "$0.00".
    assert_eq!(turns_cost(&call(Some(0))).as_deref(), Some("1 call"));
    let turns = turns.and(call(None));
    let talked = SetupSpend {
        steps: Vec::new(),
        turns,
    };
    assert_eq!(
        spend_line(&talked, false).as_deref(),
        Some("Setup so far: at least $0.15")
    );
    assert_eq!(
        turns_cost(&turns).as_deref(),
        Some("2 calls · at least $0.15")
    );
    assert!(doing(CreationStep::LiveView).contains("live view"));
}

#[test]
fn a_failed_step_says_what_happened_and_keeps_the_detail_behind_details() {
    let _trace = tracing_guard();
    let mut rig = workspace();
    rig.emit(progress(
        CreationStep::SaveConfig,
        StepState::Failed("Couldn't save the configuration.".to_string()),
        Some("permission denied: .polywright/project.toml"),
    ));
    rig.emit(progress(
        CreationStep::Scaffold,
        StepState::Failed("Couldn't start the project setup.".to_string()),
        None,
    ));
    rig.harness.run();
    assert!(rig.has_label("Couldn't save the configuration."));
    assert!(rig.has_label("Couldn't start the project setup."));
    assert!(
        !rig.has_label("Retry set up the project"),
        "no retry before setting up is over"
    );
    assert!(
        !rig.has_label("Retry save project configuration"),
        "the interview says so, and proposes again"
    );
    assert!(!rig.has_label("permission denied: .polywright/project.toml"));
    rig.reveal_and_click("Details");
    rig.harness.run();
    assert!(rig.has_label("permission denied: .polywright/project.toml"));
}

#[test]
fn failed_steps_are_retried_by_the_project_agent_once_setting_up_is_over() {
    let _trace = tracing_guard();
    for (step, expected) in [
        (CreationStep::Scaffold, "Set todo-web up as we planned."),
        (CreationStep::Panels, RETRY_PANELS),
    ] {
        let mut rig = workspace();
        rig.emit(progress(
            step,
            StepState::Failed("It didn't work.".to_string()),
            None,
        ));
        rig.harness.run();
        let name = format!(
            "Retry {}",
            crate::model::creation::step_label(step).to_lowercase()
        );
        assert!(!rig.has_label(&name), "not before setting up is over");
        rig.emit(finished());
        rig.harness.run();
        assert!(rig.has_label(READY_WITH_GAPS));
        assert!(rig.has_label(SOME_FAILED));
        rig.commands();
        rig.reveal_and_click(&name);
        rig.harness.run();
        let screen = rig.project_screen();
        assert!(screen.ui_state.drawer_open);
        assert_eq!(screen.ui_state.drawer_tab, DrawerTab::Chat);
        assert!(rig.commands().contains(&said(expected)), "{expected}");
    }
}

#[test]
fn a_failed_live_view_is_asked_of_the_project_agent_again() {
    let _trace = tracing_guard();
    let mut rig = workspace();
    rig.emit(progress(
        CreationStep::LiveView,
        StepState::Failed("The live view's client wasn't added.".to_string()),
        None,
    ));
    rig.harness.run();
    // Its coder runs past "is set up", so it can be asked for at once.
    let name = "Retry add the live view client";
    assert!(rig.has_label(name));
    rig.commands();
    rig.reveal_and_click(name);
    rig.harness.run();
    assert!(rig.commands().contains(&said(generation::RETRY_LIVE_VIEW)));
}

#[test]
fn each_agent_setting_up_could_not_make_can_be_tried_again_from_the_card() {
    // The live setup run of 2026-11-10 lost three agents, and the card
    // showed every step done.
    let _trace = tracing_guard();
    let mut rig = workspace();
    let failed = "2 of 6 agents could not be made: Composer (its design was refused 3 times), \
                  Sprite Artist (Leviath cancelled the agent creator's run).";
    rig.emit(Event::CreationProgress(CreationProgress {
        step: CreationStep::Agents,
        state: StepState::Failed(failed.to_string()),
        detail: Some("Composer: its design was refused 3 times".to_string()),
        retries: vec![
            polywright_core::worker::StepRetry {
                id: "composer".to_string(),
                name: "Composer".to_string(),
                awaiting: false,
            },
            polywright_core::worker::StepRetry {
                id: "sprite-artist".to_string(),
                name: "Sprite Artist".to_string(),
                awaiting: false,
            },
        ],
    }));
    rig.harness.run();
    assert!(rig.has_label(failed));
    rig.commands();
    rig.reveal_and_click("Try again Sprite Artist");
    rig.harness.run();
    assert!(
        rig.commands()
            .contains(&Command::RetrySetupAgent("sprite-artist".to_string()))
    );
    // Its button goes until the step reports again; the other stays.
    assert!(!rig.has_label("Try again Sprite Artist"));
    assert!(rig.has_label("Try again Composer"));
    let screen = rig.project_screen();
    let step = screen
        .model
        .creation
        .steps
        .iter()
        .find(|known| known.step == CreationStep::Agents);
    assert_eq!(step.unwrap().retries.len(), 1);
    assert_eq!(
        doing(CreationStep::Agents),
        "Setting up the project's agents"
    );
    use crate::model::creation::{Phase, phase_of, step_label, step_now};
    assert_eq!(step_label(CreationStep::Agents), "Set up the agents");
    assert_eq!(step_now(CreationStep::Agents), "Setting up agents");
    assert_eq!(phase_of(CreationStep::Agents), Phase::Design);
}

#[test]
fn every_step_state_has_a_row_state() {
    assert_eq!(
        row_state(&StepState::Pending),
        (ProgressState::Pending, None)
    );
    assert_eq!(
        row_state(&StepState::Running),
        (ProgressState::Running, None)
    );
    assert_eq!(row_state(&StepState::Done), (ProgressState::Done, None));
    assert_eq!(
        row_state(&StepState::Skipped),
        (ProgressState::Skipped, None)
    );
    assert_eq!(
        row_state(&StepState::Failed("x".to_string())),
        (ProgressState::Failed, Some("x"))
    );
}

#[test]
fn a_step_that_was_not_needed_says_it_was_skipped() {
    let _trace = tracing_guard();
    let mut rig = workspace();
    rig.emit(progress(CreationStep::SaveConfig, StepState::Running, None));
    rig.emit(progress(CreationStep::Scaffold, StepState::Skipped, None));
    rig.harness.run();
    rig.reveal_and_click(DETAILS);
    assert!(rig.has_label("Save project configuration: running"));
    assert!(rig.has_label("Set up the project: skipped"));
    assert!(rig.has_label("Generate the workspace panels: pending"));
    assert!(
        !rig.has_label_containing("Work out the recurring jobs"),
        "a step that never reported has no row"
    );
}

#[test]
fn a_project_that_is_set_up_shows_no_card() {
    let _trace = tracing_guard();
    let rig = workspace();
    assert!(!rig.has_label_containing("Setting up"));
    assert!(!rig.has_label(DISMISS));
}

#[test]
fn a_design_waiting_for_the_user_s_ok_is_reviewed_in_the_project_s_conversation() {
    use crate::screens::creator::generation::AWAITING;
    let _trace = tracing_guard();
    let mut rig = workspace();
    rig.emit(Event::CreationProgress(CreationProgress {
        retries: vec![polywright_core::worker::StepRetry {
            id: "composer".to_string(),
            name: "Composer".to_string(),
            awaiting: true,
        }],
        ..CreationProgress::new(
            CreationStep::Agents,
            StepState::Done,
            Some("1 of 2 made; waiting for your OK: Composer".to_string()),
        )
    }));
    rig.harness.run();
    assert!(rig.has_label(&format!("Composer{AWAITING}")));
    rig.commands();
    rig.reveal_and_click("Review Composer");
    let screen = rig.project_screen();
    assert!(screen.ui_state.drawer_open);
    assert_eq!(screen.ui_state.drawer_tab, DrawerTab::Chat);
    assert!(rig.commands().is_empty(), "its proposal is in the chat");
}

#[test]
fn a_jobs_first_setup_shows_two_phases_one_line_and_the_failed_step_at_once() {
    let _trace = tracing_guard();
    let mut rig = workspace();
    rig.emit(progress(CreationStep::SaveConfig, StepState::Done, None));
    rig.emit(progress(CreationStep::Scaffold, StepState::Done, None));
    rig.emit(progress(
        CreationStep::Jobs,
        StepState::Running,
        Some("Reading the kinds"),
    ));
    rig.emit(progress(CreationStep::Panels, StepState::Pending, None));
    rig.harness.run();
    assert!(rig.has_label("Design: done"));
    assert!(rig.has_label("Workspace: running"));
    assert!(rig.has_label_containing("Setting up: "), "the bar");
    assert!(rig.has_label("Reading the kinds"), "the line for now");
    assert!(!rig.has_label("Work out the recurring jobs: running"));

    rig.emit(progress(
        CreationStep::Jobs,
        StepState::Failed("The jobs didn't come together.".to_string()),
        None,
    ));
    rig.harness.run();
    assert!(rig.has_label("Workspace: failed"));
    assert!(rig.has_label("Work out the recurring jobs: failed"));
    assert!(rig.has_label("The jobs didn't come together."));
    assert!(!rig.has_label("Reading the kinds"));
    rig.reveal_and_click(DETAILS);
    assert_eq!(
        rig.label_count("Work out the recurring jobs: failed"),
        1,
        "shown once, not again behind All steps"
    );
    assert!(rig.has_label("Save project configuration: done"));
}
