//! The Project Creator's flows: a new project's interview, proposal and
//! generation, and setting up a folder that has no `.polywright/` yet.

use eframe::egui;
use egui::accesskit::Role as AccessRole;
use egui_kittest::kittest::Queryable;
use polywright_core::conversation::{
    Answer, ConversationKind, CreatorMode, MessageContent, Question, QuestionOption, Role,
};
use polywright_core::manifest::ProjectManifest;
use polywright_core::setup::SetupReport;
use polywright_core::worker::{CreationProgress, CreationStep, StepState};
use polywright_core::workspace::WorkspaceManifest;
use polywright_core::{Command, Event, QuestionId, Subject, TurnId};
use polywright_testkit::tracing_guard;

use super::{LaunchConfig, Rig, Setup, config};
use crate::screens::Screen;
use crate::screens::creator::generation::{RETRY_PANELS, SOME_FAILED, doing};
use crate::screens::creator::{CONNECT_TITLE, LEAVE_TITLE, generating_status, row_state};
use crate::screens::project::ProjectMode;
use crate::screens::settings::SettingsSection;
use crate::tests::fixtures::{conv, message, missing_report, question, ready_report, text};
use crate::views::DrawerTab;
use crate::widgets::ProgressState;

/// A report for a folder that is not set up, with a model connected.
fn fresh() -> SetupReport {
    SetupReport {
        project_state: false,
        ..ready_report()
    }
}

/// A window opened on a new project's Project Creator, its conversation
/// open with `messages`.
fn creating_with(messages: Vec<polywright_core::conversation::Message>) -> Rig {
    let mut rig = Setup {
        config: LaunchConfig {
            creator: true,
            ..config()
        },
        ..Setup::default()
    }
    .build();
    rig.commands();
    rig.emit(Event::Setup(fresh()));
    rig.emit(Event::ConversationOpened {
        conversation: conv(),
        messages,
        kind: ConversationKind::Creator(CreatorMode::NewProject),
    });
    rig.harness.run();
    rig
}

/// A new project's Project Creator, before it has said anything.
fn creating() -> Rig {
    creating_with(Vec::new())
}

fn progress(step: CreationStep, state: StepState, detail: Option<&str>) -> Event {
    Event::CreationProgress(CreationProgress {
        step,
        state,
        detail: detail.map(str::to_string),
        retries: Vec::new(),
    })
}

/// The Project Creator's proposal, as it asks it.
fn proposal(new: bool) -> Question {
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

fn asked(question: Question) -> Event {
    Event::MessageAdded {
        conversation: conv(),
        message: message(Role::Agent, MessageContent::Question(question)),
    }
}

#[test]
fn the_creator_says_what_it_is_doing_before_it_speaks() {
    let _trace = tracing_guard();
    let mut rig = creating();
    assert!(rig.has_label("Starting the Project Creator…"));
    assert!(rig.has_label("Project Creator · starting"));
    assert!(rig.has_label("Step 2: Shape the approach (current)"));
    rig.emit(Event::MessageAdded {
        conversation: conv(),
        message: text(Role::Agent, "Tell me about it."),
    });
    rig.harness.run();
    assert!(rig.has_label("Project Creator · interview"));
    assert!(rig.has_label("Tell me about it."));
    rig.emit(Event::TurnStarted {
        conversation: conv(),
        turn: TurnId("t1".to_string()),
    });
    rig.harness.run();
    assert!(rig.has_label("Project Creator · thinking"));
}

#[test]
fn without_a_model_the_creator_asks_to_connect_one_and_then_starts() {
    let _trace = tracing_guard();
    let mut rig = creating();
    if let Screen::Project(project) = &mut rig.harness.state_mut().screen
        && let ProjectMode::Creating(flow) = &mut project.mode
    {
        flow.brief = Some("A planning app.".to_string());
    }
    rig.emit(Event::Setup(SetupReport {
        project_state: false,
        ..missing_report()
    }));
    rig.harness.run();
    assert!(rig.has_label(CONNECT_TITLE));
    assert!(rig.has_label("Project Creator · needs a model"));
    assert!(rig.commands().is_empty(), "the brief waits for a model");
    rig.click("Connect");
    rig.harness.run();
    assert_eq!(rig.app().settings_section(), Some(SettingsSection::Model));
    rig.emit(Event::Setup(fresh()));
    rig.harness.run();
    assert_eq!(
        rig.commands(),
        [Command::SendMessage {
            conversation: conv(),
            text: "A planning app.".to_string(),
            panel: None,
            attachments: Vec::new(),
        }]
    );
}

#[test]
fn the_proposal_is_a_summary_card_that_creates_the_project() {
    let _trace = tracing_guard();
    let mut rig = creating_with(vec![text(Role::Agent, "Here is the plan.")]);
    rig.emit(asked(proposal(true)));
    rig.harness.run();
    assert!(rig.has_label("Project Creator · review"));
    assert!(rig.has_label("Here is the plan."));
    assert!(rig.has_label("Create Northstar"));
    assert!(rig.has_label("Offline first."));
    assert!(rig.has_label("TypeScript"));
    assert!(rig.has_label("This saves the configuration."));
    rig.commands();
    rig.click("Create Northstar");
    assert_eq!(
        rig.commands(),
        [Command::AnswerQuestion {
            conversation: conv(),
            question: QuestionId("proposal".to_string()),
            answer: Answer::Option(0),
        }]
    );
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
    let mut rig = creating();
    rig.emit(asked(proposal(true)));
    rig.harness.run();
    rig.commands();
    rig.click("Change something");
    rig.harness.run();
    assert!(rig.has_label("What should change?"));
    rig.click("Cancel");
    rig.harness.run();
    assert!(!rig.has_label("What should change?"));

    rig.click("Change something");
    rig.harness.run();
    rig.type_into(AccessRole::MultilineTextInput, "Message", "Use SQLite");
    rig.click("Send");
    rig.harness.run();
    assert_eq!(
        rig.commands(),
        [Command::AnswerQuestion {
            conversation: conv(),
            question: QuestionId("proposal".to_string()),
            answer: Answer::Text("Use SQLite".to_string()),
        }]
    );
    assert!(!rig.has_label("Create Northstar"), "back to the interview");
}

#[test]
fn enter_sends_the_change_too() {
    let _trace = tracing_guard();
    let mut rig = creating();
    rig.emit(asked(proposal(true)));
    rig.harness.run();
    rig.click("Change something");
    rig.harness.run();
    rig.commands();
    rig.type_into(AccessRole::MultilineTextInput, "Message", "Smaller");
    rig.harness.key_press(egui::Key::Enter);
    rig.harness.run();
    assert_eq!(
        rig.commands(),
        [Command::AnswerQuestion {
            conversation: conv(),
            question: QuestionId("proposal".to_string()),
            answer: Answer::Text("Smaller".to_string()),
        }]
    );
}

#[test]
fn the_bar_counts_the_agents_setting_up() {
    assert_eq!(generating_status(0), "generating");
    assert_eq!(generating_status(1), "generating · 1 agent");
    assert_eq!(generating_status(4), "generating · 4 agents");
}

#[test]
fn a_new_project_generates_then_opens() {
    let _trace = tracing_guard();
    let mut rig = creating();
    assert!(matches!(
        rig.project_screen().mode,
        ProjectMode::Creating(_)
    ));
    rig.emit(progress(CreationStep::Panels, StepState::Pending, None));
    rig.emit(progress(CreationStep::SaveConfig, StepState::Done, None));
    rig.emit(progress(
        CreationStep::Scaffold,
        StepState::Running,
        Some("Installing packages"),
    ));
    rig.harness.run();
    assert!(rig.has_label("Building todo-web’s workspace"));
    assert!(rig.has_label("Project Creator · generating"));
    assert!(rig.has_label("Step 3: Generate workspace (current)"));
    assert!(rig.has_label("Design: running"));
    assert!(rig.has_label("Workspace: pending"));
    assert!(
        !rig.has_label("Save project configuration: done"),
        "behind All steps"
    );
    rig.click(crate::screens::creator::generation::DETAILS);
    assert!(rig.has_label("Save project configuration: done"));
    assert!(
        !rig.has_label("Set up version control: skipped"),
        "never a step"
    );
    assert!(rig.has_label("Set up the project: running"));
    assert!(rig.has_label("Generate the workspace panels: pending"));
    assert!(!rig.has_label("Open todo-web"), "not before it is ready");

    // The panel designer fans out: the bar counts it and its builders.
    rig.emit(progress(CreationStep::Scaffold, StepState::Done, None));
    let mut designer = crate::tests::fixtures::task(
        "t_panels",
        "Design the starting panels",
        polywright_core::TaskStatus::Running {
            stage: Some("build".to_string()),
        },
    );
    designer.specialist = "panel_designer".to_string();
    designer.sub_agents = 3;
    rig.emit(Event::TaskUpdated(Box::new(designer)));
    rig.emit(progress(
        CreationStep::Panels,
        StepState::Running,
        Some("Building 3 panels"),
    ));
    rig.harness.run();
    assert!(rig.has_label("Project Creator · generating · 4 agents"));
    let row = rig
        .harness
        .get_by_label("Generate the workspace panels: running");
    assert_eq!(row.value().as_deref(), Some("Building 3 panels"));

    rig.emit(progress(
        CreationStep::Panels,
        StepState::Done,
        Some("3 panels"),
    ));
    rig.emit(Event::CreationFinished {
        conversation: conv(),
        made: Vec::new(),
    });
    rig.emit(Event::Workspace(WorkspaceManifest::default()));
    rig.harness.run();
    assert!(rig.has_label("todo-web’s workspace is ready"));
    assert!(rig.has_label("Project Creator · workspace ready"));
    assert!(rig.has_label("Step 3: Generate workspace (done)"));
    assert!(!rig.has_label(SOME_FAILED));
    assert!(rig.has_label("todo-web is ready in its own project window."));
    rig.click("Open todo-web");
    rig.harness.run();
    assert_eq!(rig.project_screen().mode, ProjectMode::Workspace);
    assert!(rig.has_label("Project start"));
}

#[test]
fn the_flow_uses_the_configured_name_once_there_is_one() {
    let _trace = tracing_guard();
    let mut rig = creating();
    rig.emit(progress(CreationStep::SaveConfig, StepState::Running, None));
    rig.emit(Event::ProjectConfig(Some(ProjectManifest::named(
        "Northstar",
    ))));
    rig.harness.run();
    assert!(rig.has_label("Building Northstar’s workspace"));
    rig.emit(Event::ProjectConfig(Some(ProjectManifest::named(" "))));
    rig.harness.run();
    assert!(rig.has_label("Building todo-web’s workspace"));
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
fn a_failed_save_goes_back_to_the_interview() {
    let _trace = tracing_guard();
    let mut rig = creating();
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
    assert!(
        !rig.has_label("Retry set up the project"),
        "no retry before the project opens"
    );
    rig.click("Details");
    rig.harness.run();
    assert!(rig.has_label("permission denied: .polywright/project.toml"));
    rig.click("Retry save project configuration");
    rig.harness.run();
    assert!(rig.project_screen().model.creation.steps.is_empty());
    assert!(rig.has_label("Starting the Project Creator…"));
}

#[test]
fn failed_steps_are_retried_by_the_project_agent_once_the_project_opens() {
    let _trace = tracing_guard();
    for (step, expected) in [
        (CreationStep::Scaffold, "Set todo-web up as we planned."),
        (CreationStep::Panels, RETRY_PANELS),
    ] {
        let mut rig = creating();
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
        rig.emit(Event::CreationFinished {
            conversation: conv(),
            made: Vec::new(),
        });
        rig.harness.run();
        assert!(rig.has_label("ready, with gaps"));
        assert!(rig.has_label(SOME_FAILED));
        rig.commands();
        rig.click(&name);
        rig.harness.run();
        let screen = rig.project_screen();
        assert_eq!(screen.mode, ProjectMode::Workspace);
        assert!(screen.ui_state.drawer_open);
        assert_eq!(screen.ui_state.drawer_tab, DrawerTab::Chat);
        assert!(
            rig.commands().contains(&Command::SendMessage {
                conversation: conv(),
                text: expected.to_string(),
                panel: None,
                attachments: Vec::new(),
            }),
            "{expected}"
        );
    }
}

#[test]
fn a_failed_live_view_is_asked_of_the_project_agent_again() {
    let _trace = tracing_guard();
    let mut rig = creating();
    rig.emit(progress(
        CreationStep::LiveView,
        StepState::Failed("The live view's client wasn't added.".to_string()),
        None,
    ));
    rig.harness.run();
    // Its coder runs past "is set up", so it can be asked for at once.
    let name = "Retry add the live view client";
    assert!(rig.has_label(name));
    rig.emit(Event::CreationFinished {
        conversation: conv(),
        made: Vec::new(),
    });
    rig.harness.run();
    rig.commands();
    rig.click(name);
    rig.harness.run();
    assert_eq!(rig.project_screen().mode, ProjectMode::Workspace);
    assert!(rig.commands().contains(&Command::SendMessage {
        conversation: conv(),
        text: crate::screens::creator::generation::RETRY_LIVE_VIEW.to_string(),
        panel: None,
        attachments: Vec::new(),
    }));
}

#[test]
fn each_agent_setting_up_could_not_make_can_be_tried_again_from_the_card() {
    // The live setup run of 2026-11-10 lost three agents, and the card
    // showed every step done.
    let _trace = tracing_guard();
    let mut rig = creating();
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
    rig.click("Try again Sprite Artist");
    rig.harness.run();
    assert!(
        rig.commands()
            .contains(&Command::RetrySetupAgent("sprite-artist".to_string()))
    );
    // Its button goes until the step reports again; the other stays.
    assert!(!rig.has_label("Try again Sprite Artist"));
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
fn going_back_before_the_interview_starts_asks_nothing() {
    let _trace = tracing_guard();
    let mut rig = creating();
    rig.click("Projects");
    rig.harness.run();
    assert!(rig.has_label(crate::screens::start::TITLE));
}

#[test]
fn going_back_during_the_interview_asks_first() {
    let _trace = tracing_guard();
    let mut rig = creating_with(vec![text(Role::User, "A planning app.")]);
    rig.click("Back to projects");
    rig.harness.run();
    assert!(rig.has_label(LEAVE_TITLE));
    rig.click(crate::screens::creator::KEEP_GOING);
    rig.harness.run();
    assert!(!rig.has_label(LEAVE_TITLE));
    assert!(matches!(
        rig.project_screen().mode,
        ProjectMode::Creating(_)
    ));
    rig.click("Back to projects");
    rig.harness.run();
    rig.click("Leave");
    rig.harness.run();
    assert!(rig.has_label(crate::screens::start::TITLE));
}

#[test]
fn going_back_once_it_is_ready_asks_nothing() {
    let _trace = tracing_guard();
    let mut rig = creating_with(vec![text(Role::User, "A planning app.")]);
    rig.emit(Event::CreationFinished {
        conversation: conv(),
        made: Vec::new(),
    });
    rig.harness.run();
    rig.click("Back to projects");
    rig.harness.run();
    assert!(rig.has_label(crate::screens::start::TITLE));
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

/// A window on a folder without `.polywright/`, with `report`.
fn setting_up_with(report: SetupReport) -> Rig {
    let mut rig = Rig::new();
    rig.commands();
    rig.answer_startup(report, Vec::new());
    rig.harness.run();
    rig
}

/// A window on a folder without `.polywright/` and no model connected.
fn setting_up() -> Rig {
    setting_up_with(missing_report())
}

#[test]
fn a_folder_without_configuration_is_set_up_by_the_creator() {
    let _trace = tracing_guard();
    let rig = setting_up();
    assert!(matches!(
        rig.project_screen().mode,
        ProjectMode::SettingUp(_)
    ));
    assert_eq!(
        rig.commands(),
        [Command::StartCreator(CreatorMode::ExistingProject)],
        "asked once"
    );
    assert!(rig.has_label("Set up todo-web for PolyWright"));
    assert!(rig.has_label("Step 1: Read the project (current)"));
    assert!(rig.has_label(CONNECT_TITLE));
}

#[test]
fn the_creator_reads_the_folder_then_proposes() {
    let _trace = tracing_guard();
    let mut rig = setting_up_with(fresh());
    rig.emit(Event::ConversationOpened {
        conversation: conv(),
        messages: Vec::new(),
        kind: ConversationKind::Creator(CreatorMode::ExistingProject),
    });
    rig.harness.run();
    assert!(rig.has_label("Reading todo-web…"));
    assert!(rig.has_label("Project Creator · reading"));
    rig.emit(asked(proposal(false)));
    rig.harness.run();
    assert!(rig.has_label("Step 2: Confirm the details (current)"));
    rig.commands();
    rig.click("Set up Northstar");
    assert_eq!(
        rig.commands(),
        [Command::AnswerQuestion {
            conversation: conv(),
            question: QuestionId("proposal".to_string()),
            answer: Answer::Option(0),
        }]
    );
}

#[test]
fn a_proposal_without_its_facts_still_reads() {
    let _trace = tracing_guard();
    let mut rig = setting_up_with(fresh());
    rig.emit(asked(Question {
        prompt: "Set up \"todo\"?\n\nKind: \n\nNothing else changes.".to_string(),
        ..proposal(false)
    }));
    rig.harness.run();
    assert!(rig.has_label("Set up todo"));
    assert!(rig.has_label("Nothing else changes."));
    assert!(!rig.has_label("Tools"));
}

#[test]
fn the_proposal_can_skip_the_interview_too() {
    let _trace = tracing_guard();
    let mut rig = setting_up_with(fresh());
    rig.emit(asked(proposal(false)));
    rig.harness.run();
    rig.commands();
    rig.click("Skip the interview");
    assert_eq!(rig.commands(), [Command::InitProjectState]);
}

#[test]
fn setting_up_shows_only_the_steps_it_needs() {
    let _trace = tracing_guard();
    let mut rig = setting_up_with(fresh());
    rig.emit(progress(CreationStep::SaveConfig, StepState::Running, None));
    rig.emit(progress(CreationStep::Scaffold, StepState::Skipped, None));
    rig.harness.run();
    rig.click(crate::screens::creator::generation::DETAILS);
    assert!(rig.has_label("Save project configuration: running"));
    assert!(!rig.has_label("Set up the project: skipped"));
    assert!(rig.has_label("Generate the workspace panels: pending"));
    assert!(
        !rig.has_label("Not now"),
        "no way out while it is generating"
    );
}

#[test]
fn skipping_the_interview_opens_the_workspace_once_the_configuration_is_saved() {
    let _trace = tracing_guard();
    let mut rig = setting_up();
    rig.commands();
    rig.click("Skip the interview");
    assert_eq!(rig.commands(), [Command::InitProjectState]);
    assert!(matches!(
        rig.project_screen().mode,
        ProjectMode::SettingUp(_)
    ));
    rig.emit(Event::ProjectStateReady);
    rig.harness.run();
    assert_eq!(rig.project_screen().mode, ProjectMode::Workspace);
}

#[test]
fn the_interview_s_configuration_does_not_cut_generation_short() {
    let _trace = tracing_guard();
    let mut rig = setting_up();
    rig.emit(Event::ProjectStateReady);
    rig.emit(progress(CreationStep::SaveConfig, StepState::Done, None));
    rig.harness.run();
    assert!(matches!(
        rig.project_screen().mode,
        ProjectMode::SettingUp(_)
    ));
    rig.click(crate::screens::creator::generation::DETAILS);
    assert!(rig.has_label("Save project configuration: done"));
}

#[test]
fn not_now_opens_the_workspace_without_saving_anything() {
    let _trace = tracing_guard();
    let mut rig = setting_up();
    rig.commands();
    rig.click("Not now");
    rig.harness.run();
    assert_eq!(rig.project_screen().mode, ProjectMode::Workspace);
    assert!(rig.project_screen().ui_state.consent_dismissed);
    assert!(rig.commands().is_empty());
}

#[test]
fn a_set_up_project_never_enters_the_creator() {
    let _trace = tracing_guard();
    let rig = Rig::new().loaded();
    assert_eq!(rig.project_screen().mode, ProjectMode::Workspace);
}

#[test]
fn a_new_project_opens_once_its_scaffold_lands_while_its_panels_count_down() {
    use crate::screens::creator::generation::{EARLY_NOTE, OPEN_EARLY, open_early};
    let _trace = tracing_guard();
    let mut rig = creating();
    rig.emit(progress(CreationStep::SaveConfig, StepState::Done, None));
    rig.emit(progress(CreationStep::Scaffold, StepState::Running, None));
    rig.emit(progress(
        CreationStep::Panels,
        StepState::Running,
        Some("4 panels planned"),
    ));
    rig.harness.run();
    assert!(!rig.has_label(OPEN_EARLY), "not before the scaffold lands");
    rig.emit(progress(CreationStep::Scaffold, StepState::Done, None));
    rig.emit(progress(
        CreationStep::Panels,
        StepState::Running,
        Some("Building panels · 2 of 4 left"),
    ));
    rig.harness.run();
    assert!(rig.has_label(EARLY_NOTE));
    rig.click(crate::screens::creator::generation::DETAILS);
    let row = rig
        .harness
        .get_by_label("Generate the workspace panels: running");
    assert_eq!(
        row.value().as_deref(),
        Some("Building panels · 2 of 4 left")
    );
    rig.click(OPEN_EARLY);
    rig.harness.run();
    assert_eq!(rig.project_screen().mode, ProjectMode::Workspace);
    // Setting up goes on: once it is over, the early way in is gone.
    let creation = &rig.project_screen().model.creation;
    assert!(open_early(creation));
    let mut over = creation.clone();
    over.finished = true;
    assert!(!open_early(&over));
    // Set up through its jobs, the project opens while its jobs are worked
    // out, and not while a later step only waits its turn.
    let mut sliced = crate::model::creation::Creation::default();
    for (step, state) in [
        (CreationStep::Scaffold, StepState::Done),
        (CreationStep::Panels, StepState::Pending),
    ] {
        sliced.progressed(CreationProgress {
            step,
            state,
            detail: None,
            retries: Vec::new(),
        });
    }
    assert!(!open_early(&sliced));
    sliced.progressed(CreationProgress {
        step: CreationStep::Jobs,
        state: StepState::Running,
        detail: None,
        retries: Vec::new(),
    });
    assert!(open_early(&sliced));
    // The agents, designed before the scaffold in order, open it as much.
    let mut agents = crate::model::creation::Creation::default();
    for (step, state) in [
        (CreationStep::Scaffold, StepState::Done),
        (CreationStep::Agents, StepState::Running),
    ] {
        agents.progressed(CreationProgress::new(step, state, None));
    }
    assert!(open_early(&agents));
}

#[test]
fn a_design_waiting_for_the_user_s_ok_is_reviewed_in_the_project_s_conversation() {
    use crate::screens::creator::generation::AWAITING;
    let _trace = tracing_guard();
    let mut rig = creating();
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
    rig.click("Review Composer");
    rig.harness.run();
    let screen = rig.project_screen();
    assert_eq!(screen.mode, ProjectMode::Workspace);
    assert!(screen.ui_state.drawer_open);
    assert_eq!(screen.ui_state.drawer_tab, DrawerTab::Chat);
}

#[test]
fn a_jobs_first_setup_shows_two_phases_one_line_and_the_failed_step_at_once() {
    let _trace = tracing_guard();
    let mut rig = creating();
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
    rig.click(crate::screens::creator::generation::DETAILS);
    assert_eq!(
        rig.label_count("Work out the recurring jobs: failed"),
        1,
        "shown once, not again behind All steps"
    );
    assert!(rig.has_label("Save project configuration: done"));
}
