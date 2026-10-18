//! The project window's pure rules: what the toolbar, status bar, nav and
//! panel container show for a given model.

use std::path::PathBuf;

use polywright_core::conversation::{MessageContent, Role};
use polywright_core::manifest::ProjectManifest;
use polywright_core::workspace::WorkspaceManifest;
use polywright_core::{ActivityId, ActivityKind, ActivityOutcome, Event, Project, Subject, TurnId};

use super::nav::panel_state;
use super::panel::{CHANGES_ABOUT, PANEL_GONE, page_frame};
use super::status_bar::{background, summary};
use super::toolbar::{agent_status, caption};
use crate::model::Model;
use crate::model::workspace::Workspace;
use crate::tests::fixtures::{
    TODO_VIEW, conv, message, missing_report, question, ready_report, view,
};
use crate::theme::{Tone, shell};
use crate::views::Page;
use crate::widgets::{AgentStatus, NavState};

fn project() -> Project {
    Project {
        root: PathBuf::from("/work/demo"),
        name: "demo".to_string(),
    }
}

fn started(model: &mut Model, id: u64, label: &str, kind: ActivityKind) {
    model.apply(
        Event::ActivityStarted {
            id: ActivityId(id),
            label: label.to_string(),
            kind,
            cancellable: false,
        },
        1.0,
    );
}

#[test]
fn the_agent_s_status_puts_the_user_first() {
    let mut model = Model::default();
    assert_eq!(
        agent_status(&model),
        AgentStatus::Ready,
        "nothing reported yet"
    );
    model.apply(Event::Setup(missing_report()), 1.0);
    assert_eq!(agent_status(&model), AgentStatus::NeedsSetup);
    model.apply(Event::Setup(ready_report()), 1.0);
    assert_eq!(agent_status(&model), AgentStatus::Ready);
    let not_set_up = polywright_core::setup::SetupReport {
        project_state: false,
        ..ready_report()
    };
    model.apply(Event::Setup(not_set_up), 1.0);
    assert_eq!(agent_status(&model), AgentStatus::NeedsSetup);
    model.apply(Event::Setup(ready_report()), 1.0);

    model.apply(
        Event::Refused {
            subject: Subject::Conversation(conv()),
            message: "The model refused.".to_string(),
        },
        1.0,
    );
    assert_eq!(agent_status(&model), AgentStatus::Error);
    started(&mut model, 1, "Coder", ActivityKind::Agent);
    assert_eq!(agent_status(&model), AgentStatus::Working);
    model.apply(
        Event::ConversationOpened {
            conversation: conv(),
            messages: vec![message(
                Role::Agent,
                MessageContent::Question(question("q1")),
            )],
            kind: Default::default(),
        },
        1.0,
    );
    assert_eq!(agent_status(&model), AgentStatus::Waiting);
}

#[test]
fn a_running_turn_counts_as_working() {
    let mut model = Model::default();
    model.apply(
        Event::ConversationOpened {
            conversation: conv(),
            messages: Vec::new(),
            kind: Default::default(),
        },
        1.0,
    );
    model.apply(
        Event::TurnStarted {
            conversation: conv(),
            turn: TurnId("t".to_string()),
        },
        1.0,
    );
    assert_eq!(agent_status(&model), AgentStatus::Working);
}

#[test]
fn the_toolbar_caption_comes_from_the_kind_and_stack() {
    assert_eq!(caption(None), None);
    let bare = ProjectManifest::named("demo");
    assert_eq!(caption(Some(&bare)), None);
    let kind = ProjectManifest {
        kind: Some("web app".to_string()),
        ..bare.clone()
    };
    assert_eq!(caption(Some(&kind)).as_deref(), Some("web app"));
    let both = ProjectManifest {
        stack: vec!["Tauri".to_string(), "TypeScript".to_string()],
        ..kind
    };
    assert_eq!(
        caption(Some(&both)).as_deref(),
        Some("web app · Tauri, TypeScript")
    );
    let stack = ProjectManifest {
        stack: vec!["Rust".to_string()],
        ..bare
    };
    assert_eq!(caption(Some(&stack)).as_deref(), Some("Rust"));
}

#[test]
fn the_status_bar_summarizes_by_what_matters_most() {
    let mut model = Model::default();
    assert_eq!(
        summary(&model),
        ("Project Agent ready".to_string(), Tone::Success)
    );
    started(&mut model, 1, "Scanning demo", ActivityKind::Background);
    assert_eq!(
        background(&model.activities).as_deref(),
        Some("Scanning demo…")
    );
    started(&mut model, 2, "Indexing", ActivityKind::Background);
    assert_eq!(
        background(&model.activities).as_deref(),
        Some("2 background jobs…")
    );
    model.apply(
        Event::ActivityFinished {
            id: ActivityId(1),
            outcome: ActivityOutcome::Failed {
                message: "denied".to_string(),
            },
        },
        2.0,
    );
    assert_eq!(
        summary(&model),
        ("Failed: Scanning demo".to_string(), Tone::Danger)
    );
    started(&mut model, 3, "Coder", ActivityKind::Agent);
    assert_eq!(
        summary(&model),
        ("1 task running".to_string(), Tone::Accent)
    );
    model.apply(
        Event::ActivityFinished {
            id: ActivityId(2),
            outcome: ActivityOutcome::Succeeded,
        },
        2.0,
    );
    assert_eq!(background(&model.activities), None);
}

#[test]
fn panels_show_their_state_in_the_nav() {
    let mut workspace = Workspace::default();
    workspace.loaded(WorkspaceManifest {
        views: vec![
            view("a", "A", TODO_VIEW, true),
            view("b", "B", TODO_VIEW, false),
            view("c", "C", r#"{"components": []}"#, true),
        ],
    });
    let states: Vec<NavState> = workspace.views.iter().map(panel_state).collect();
    assert_eq!(
        states,
        [NavState::Idle, NavState::Proposed, NavState::Failed]
    );
}

#[test]
fn each_page_has_its_frame() {
    let mut workspace = Workspace::default();
    workspace.loaded(WorkspaceManifest {
        views: vec![
            view("todos", "Todos", TODO_VIEW, false),
            polywright_core::workspace::ViewSpec {
                description: String::new(),
                ..view("bare", "Bare", TODO_VIEW, true)
            },
        ],
    });
    let start = page_frame(&Page::ProjectStart, &project(), &workspace);
    assert_eq!(start.title, None, "Project start draws its own hero");
    assert_eq!(start.ask_about.as_deref(), Some("demo"));
    assert_eq!(start.max_width, shell::GRID_WIDTH);
    let changes = page_frame(&Page::Changes, &project(), &workspace);
    assert_eq!(changes.description.as_deref(), Some(CHANGES_ABOUT));
    assert_eq!(changes.ask_about, None);
    let todos = page_frame(&Page::Panel("todos".to_string()), &project(), &workspace);
    assert_eq!(todos.tag, Some(("proposed", Tone::Warning)));
    assert_eq!(todos.panel.as_deref(), Some("todos"));
    let bare = page_frame(&Page::Panel("bare".to_string()), &project(), &workspace);
    assert_eq!(bare.description, None);
    assert_eq!(bare.tag, None);
    let gone = page_frame(&Page::Panel("gone".to_string()), &project(), &workspace);
    assert_eq!(gone.description.as_deref(), Some(PANEL_GONE));
    assert_eq!(gone.ask_about, None);
}
