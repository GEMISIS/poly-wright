//! The project window's pure rules: what the toolbar, status bar, nav and
//! panel container show for a given model.

use std::path::PathBuf;

use polywright_core::conversation::{MessageContent, Role};
use polywright_core::manifest::ProjectManifest;
use polywright_core::workspace::{ViewSpec, WorkspaceManifest};
use polywright_core::{
    ActivityId, ActivityKind, ActivityOutcome, Event, Project, Subject, TaskId, TurnId,
};

use polywright_core::TaskStatus;
use polywright_core::task::TaskRecord;

use super::nav::{REMOVE_NOTE, drop_index, panel_state, remove_confirm};
use super::panel::{HISTORY_ABOUT, PANEL_GONE, UPDATED_SECS, page_frame, updated_opacity};
use super::status_bar::{background, pace_text, summary};
use super::toolbar::{Pill, agent_status, breakdown, caption, pill};
use crate::model::Model;
use crate::model::tasks::{PanelsProgress, Tasks};
use crate::model::workspace::Workspace;
use crate::tests::fixtures::{
    TODO_VIEW, conv, message, missing_report, question, ready_report, task, view,
};
use crate::theme::{Tone, motion, shell};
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
fn the_toolbar_caption_comes_from_the_kind_and_tools() {
    assert_eq!(caption(None), None);
    let bare = ProjectManifest::named("demo");
    assert_eq!(caption(Some(&bare)), None);
    let kind = ProjectManifest {
        kind: Some("web app".to_string()),
        ..bare.clone()
    };
    assert_eq!(caption(Some(&kind)).as_deref(), Some("web app"));
    let both = ProjectManifest {
        tools: vec!["Tauri".to_string(), "TypeScript".to_string()],
        ..kind
    };
    assert_eq!(
        caption(Some(&both)).as_deref(),
        Some("web app · Tauri, TypeScript")
    );
    let tools = ProjectManifest {
        tools: vec!["Rust".to_string()],
        ..bare.clone()
    };
    assert_eq!(caption(Some(&tools)).as_deref(), Some("Rust"));
    let channel = ProjectManifest {
        kind: Some("a weekly YouTube channel".to_string()),
        tools: vec!["DaVinci Resolve".to_string(), "YouTube Studio".to_string()],
        ..bare
    };
    assert_eq!(
        caption(Some(&channel)).as_deref(),
        Some("a weekly YouTube channel · DaVinci Resolve, YouTube Studio"),
        "any kind of project, in the user's words"
    );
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
            ViewSpec {
                error: Some("broken".to_string()),
                ..view("c", "C", TODO_VIEW, true)
            },
            view("d", "D", TODO_VIEW, true),
        ],
    });
    let states: Vec<NavState> = workspace
        .views
        .iter()
        .map(|view| panel_state(view, &workspace, view.spec.id == "d", false))
        .collect();
    assert_eq!(
        states,
        [
            NavState::Idle,
            NavState::Proposed,
            NavState::Failed,
            NavState::Failed
        ]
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
    let history = page_frame(&Page::History, &project(), &workspace);
    assert_eq!(history.description.as_deref(), Some(HISTORY_ABOUT));
    assert_eq!(history.ask_about, None);
    let todos = page_frame(&Page::Panel("todos".to_string()), &project(), &workspace);
    assert_eq!(todos.tag, Some(("proposed", Tone::Warning)));
    assert_eq!(todos.panel.as_deref(), Some("todos"));
    let bare = page_frame(&Page::Panel("bare".to_string()), &project(), &workspace);
    assert_eq!(bare.description, None);
    assert_eq!(bare.tag, None);
    let gone = page_frame(&Page::Panel("gone".to_string()), &project(), &workspace);
    assert_eq!(gone.description.as_deref(), Some(PANEL_GONE));
    assert_eq!(gone.ask_about, None);
    workspace.loading = true;
    let coming = page_frame(&Page::Panel("gone".to_string()), &project(), &workspace);
    assert_eq!(coming.title, None, "a panel on its way has no header yet");
    assert_eq!(coming.ask_about, None);
}

/// A running task by `specialist` with `sub_agents` helpers.
fn running(id: &str, specialist: &str, sub_agents: u32) -> TaskRecord {
    let mut record = task(id, id, TaskStatus::Running { stage: None });
    record.specialist = specialist.to_string();
    record.sub_agents = sub_agents;
    record
}

#[test]
fn the_pill_counts_agents_and_breathes_with_their_pace() {
    let mut model = Model::default();
    model.apply(Event::Setup(ready_report()), 1.0);
    assert_eq!(
        pill(&model, 1.0),
        Pill {
            label: "Ready".to_string(),
            count: None,
            tone: Tone::Success,
            pulse: None,
        }
    );
    // An agent's activity without its task yet: working, calmly.
    started(&mut model, 1, "Coder", ActivityKind::Agent);
    let working = pill(&model, 1.0);
    assert_eq!(working.label, "Working");
    assert_eq!(working.pulse, Some(motion::PULSE));

    model.apply(Event::Tasks(vec![running("t1", "coder", 0)]), 1.0);
    let one = pill(&model, 1.0);
    assert_eq!((one.label.as_str(), one.count), ("agent", Some(1)));
    assert_eq!(one.tone, Tone::Accent);
    assert_eq!(one.pulse, Some(motion::PULSE), "idle hands, a calm breath");

    model.apply(
        Event::Tasks(vec![running("t1", "coder", 2), running("t2", "tester", 0)]),
        1.0,
    );
    model.apply(Event::Actions(120), 1.0);
    let many = pill(&model, 1.5);
    assert_eq!((many.label.as_str(), many.count), ("agents", Some(4)));
    assert_eq!(
        many.pulse,
        Some(motion::PULSE / 2.0),
        "busy, a quick breath"
    );

    // A question for the user comes first, whatever runs.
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
    assert_eq!(pill(&model, 1.0).label, "Waiting for you");
    assert_eq!(pill(&model, 1.0).count, None);
}

#[test]
fn the_pill_s_tooltip_names_who_is_running() {
    let none = Tasks::default();
    assert_eq!(breakdown(false, &none), "No agents are running.");
    let mut tasks = Tasks {
        records: vec![
            running("a", "coder", 2),
            running("b", "investigator", 0),
            running("c", "tester", 1),
            task("d", "done", TaskStatus::Succeeded),
        ],
        ..Tasks::default()
    };
    assert_eq!(
        breakdown(true, &tasks),
        "Project Agent · coder (+2 sub-agents) · investigator · tester (+1 sub-agent)"
    );
    assert_eq!(breakdown(true, &none), "Project Agent");
    // A panel designer counts its panels down, while some are left.
    let progress = |built: usize| PanelsProgress {
        planned: 4,
        built,
        failed: 1,
        ..PanelsProgress::default()
    };
    tasks.panels.insert(TaskId("a".to_string()), progress(1));
    assert_eq!(
        breakdown(false, &tasks),
        "coder (+2 sub-agents), 2 of 4 panels left · investigator · tester (+1 sub-agent)"
    );
    tasks.panels.insert(TaskId("a".to_string()), progress(3));
    assert!(breakdown(false, &tasks).starts_with("coder (+2 sub-agents) · "));
}

#[test]
fn the_pace_is_said_only_when_there_is_one() {
    assert_eq!(pace_text(0), None);
    assert_eq!(pace_text(1).as_deref(), Some("1 action/min"));
    assert_eq!(pace_text(42).as_deref(), Some("42 actions/min"));
}

#[test]
fn running_tasks_count_in_the_summary_before_their_activity_arrives() {
    let mut model = Model::default();
    model.apply(
        Event::Tasks(vec![running("t1", "coder", 0), running("t2", "tester", 3)]),
        1.0,
    );
    assert_eq!(
        summary(&model),
        ("2 tasks running".to_string(), Tone::Accent)
    );
}

#[test]
fn a_dragged_row_lands_where_it_is_dropped() {
    // Dropped on the upper half of a later row, it lands before it.
    assert_eq!(drop_index(0, 2, true), Some(1));
    assert_eq!(drop_index(0, 2, false), Some(2));
    assert_eq!(drop_index(2, 0, true), Some(0));
    assert_eq!(drop_index(2, 0, false), Some(1));
    // Dropped on itself, or just after itself, it stays.
    assert_eq!(drop_index(1, 1, true), None);
    assert_eq!(drop_index(1, 1, false), None);
    assert_eq!(drop_index(1, 2, true), None);
    assert_eq!(drop_index(1, 0, false), None);
}

#[test]
fn removing_a_panel_asks_in_plain_words() {
    let (question, confirm) = remove_confirm("Roadmap");
    assert_eq!(question, "Remove “Roadmap”?");
    assert_eq!(confirm.body, REMOVE_NOTE);
    assert!(confirm.destructive);
}

#[test]
fn the_updated_tag_fades_after_a_while() {
    assert_eq!(updated_opacity(0.0), 1.0);
    assert_eq!(updated_opacity(UPDATED_SECS - 2.0), 1.0);
    assert_eq!(updated_opacity(UPDATED_SECS - 1.0), 0.5);
    assert_eq!(updated_opacity(UPDATED_SECS), 0.0);
    assert_eq!(updated_opacity(60.0), 0.0);
}

#[test]
fn every_panel_state_shows_in_the_nav_most_urgent_first() {
    let other = r#"{"pipeui": 1, "ui": {"kind": "text", "text": "Hi"}}"#;
    let mut workspace = Workspace::default();
    workspace.loaded(WorkspaceManifest {
        views: vec![
            view("a", "A", TODO_VIEW, true),
            view("b", "B", TODO_VIEW, false),
        ],
    });
    workspace.loaded(WorkspaceManifest {
        views: vec![view("a", "A", other, true), view("b", "B", other, false)],
    });
    let a = workspace.get("a").expect("a").clone();
    let b = workspace.get("b").expect("b").clone();
    assert_eq!(panel_state(&a, &workspace, false, false), NavState::Updated);
    assert_eq!(
        panel_state(&a, &workspace, false, true),
        NavState::Idle,
        "seen as it is shown"
    );
    assert_eq!(
        panel_state(&b, &workspace, false, false),
        NavState::Proposed
    );
    workspace.pending.insert("b".to_string());
    assert_eq!(
        panel_state(&b, &workspace, false, false),
        NavState::Generating
    );
    // New comes before updated, until it is seen.
    workspace.arrived(&["a".to_string()]);
    assert_eq!(panel_state(&a, &workspace, false, false), NavState::New);
    assert_eq!(panel_state(&a, &workspace, false, true), NavState::Idle);
}
