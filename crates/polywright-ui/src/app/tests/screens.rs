//! The Project Creator's flows: a new project's interview and generation,
//! and setting up a folder that has no `.polywright/` yet.

use polywright_core::conversation::{ConversationKind, CreatorMode};
use polywright_core::worker::{CreationProgress, CreationStep, StepState};
use polywright_core::workspace::WorkspaceManifest;
use polywright_core::{Command, Event};
use polywright_testkit::tracing_guard;

use super::{LaunchConfig, Rig, Setup, config};
use crate::screens::creator::row_state;
use crate::screens::project::ProjectMode;
use crate::tests::fixtures::{conv, missing_report, ready_report};
use crate::widgets::ProgressState;

/// A window opened on a new project's Project Creator.
fn creating() -> Rig {
    let mut rig = Setup {
        config: LaunchConfig {
            creator: true,
            ..config()
        },
        ..Setup::default()
    }
    .build();
    rig.commands();
    rig.emit(Event::Setup(polywright_core::setup::SetupReport {
        project_state: false,
        ..ready_report()
    }));
    rig.emit(Event::ConversationOpened {
        conversation: conv(),
        messages: Vec::new(),
        kind: ConversationKind::Creator(CreatorMode::NewProject),
    });
    rig.harness.run();
    rig
}

fn progress(step: CreationStep, state: StepState, detail: Option<&str>) -> Event {
    Event::CreationProgress(CreationProgress {
        step,
        state,
        detail: detail.map(str::to_string),
    })
}

#[test]
fn a_new_project_interviews_then_generates_then_opens() {
    let _trace = tracing_guard();
    let mut rig = creating();
    assert!(rig.has_label("Create a project with an agent"));
    assert!(rig.has_label("Project Creator"));
    assert!(
        rig.has_label("Ask the Project Agent"),
        "the interview's composer"
    );
    assert!(matches!(
        rig.project_screen().mode,
        ProjectMode::Creating(_)
    ));

    rig.emit(progress(CreationStep::Panels, StepState::Pending, None));
    rig.emit(progress(CreationStep::SaveConfig, StepState::Done, None));
    rig.emit(progress(
        CreationStep::VersionControl,
        StepState::Skipped,
        None,
    ));
    rig.emit(progress(
        CreationStep::Scaffold,
        StepState::Running,
        Some("Installing packages"),
    ));
    rig.harness.step();
    rig.harness.step();
    assert!(rig.has_label("Building todo-web’s workspace"));
    assert!(rig.has_label("Step 3: Generate workspace (current)"));
    assert!(rig.has_label("Save project configuration: done"));
    assert!(rig.has_label("Set up version control: skipped"));
    assert!(rig.has_label("Scaffold the project: running"));
    assert!(rig.has_label("Generate the workspace panels: pending"));
    assert!(!rig.has_label("Open todo-web"), "not before it is ready");

    rig.emit(progress(
        CreationStep::Scaffold,
        StepState::Done,
        Some("12 files"),
    ));
    rig.emit(progress(
        CreationStep::Panels,
        StepState::Failed("The Project Agent timed out.".to_string()),
        Some("timeout after 120 s"),
    ));
    rig.emit(Event::CreationFinished {
        conversation: conv(),
    });
    rig.emit(Event::Workspace(WorkspaceManifest::default()));
    rig.harness.run();
    assert!(rig.has_label("Generate the workspace panels: failed"));
    assert!(rig.has_label_containing("Some steps didn’t finish."));
    assert!(rig.has_label("todo-web is ready in its own project window."));
    rig.click("Open todo-web");
    rig.harness.run();
    assert_eq!(rig.project_screen().mode, ProjectMode::Workspace);
    assert!(rig.has_label("Project start"));
}

#[test]
fn a_clean_generation_says_nothing_about_failures() {
    let _trace = tracing_guard();
    let mut rig = creating();
    rig.emit(progress(
        CreationStep::Panels,
        StepState::Done,
        Some("3 panels"),
    ));
    rig.emit(Event::CreationFinished {
        conversation: conv(),
    });
    rig.harness.run();
    assert!(!rig.has_label_containing("Some steps didn’t finish."));
    assert!(rig.has_label("Open todo-web"));
}

#[test]
fn the_breadcrumb_goes_back_to_the_projects() {
    let _trace = tracing_guard();
    let mut rig = creating();
    rig.click("Projects");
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

/// A window on a folder without `.polywright/`.
fn setting_up() -> Rig {
    let mut rig = Rig::new();
    rig.commands();
    rig.answer_startup(missing_report(), Vec::new());
    rig.harness.run();
    rig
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
    assert!(rig.has_label("Step 2: Confirm the details (current)"));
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
