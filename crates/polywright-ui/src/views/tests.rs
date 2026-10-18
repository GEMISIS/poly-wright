use polywright_core::setup::BackendStatus;
use polywright_core::{Command, Entry, EntryKind, TaskId};

use super::project_start::{entry_count, entry_text, status_rows};
use super::*;
use crate::tests::fixtures::{missing_report, ready_report};
use crate::theme::Tone;

#[test]
fn pages_have_labels_and_project_start_comes_first() {
    assert_eq!(Page::default(), Page::ProjectStart);
    let labels: Vec<&str> = [
        Page::ProjectStart,
        Page::Changes,
        Page::Decisions,
        Page::Settings,
        Page::Panel("roadmap".to_string()),
    ]
    .iter()
    .map(Page::label)
    .collect();
    assert_eq!(
        labels,
        ["Project start", "Changes", "Decisions", "Settings", "Panel"]
    );
}

#[test]
fn pages_are_remembered_by_key() {
    for page in [
        Page::ProjectStart,
        Page::Changes,
        Page::Decisions,
        Page::Settings,
        Page::Panel("roadmap".to_string()),
    ] {
        assert_eq!(Page::from_key(&page.key()), page);
    }
    assert_eq!(Page::Panel("a".to_string()).key(), "panel:a");
    assert_eq!(Page::from_key("something else"), Page::ProjectStart);
}

#[test]
fn opening_changes_selects_the_task_and_asks_for_its_diff() {
    let mut ui_state = UiState {
        confirm: Some(Confirm::InitGit),
        ..UiState::default()
    };
    let mut outbox = Vec::new();
    let task = TaskId("t1".to_string());
    ui_state.open_changes(&task, &mut outbox);
    assert_eq!(ui_state.page, Page::Changes);
    assert_eq!(ui_state.selected_task, Some(task.clone()));
    assert_eq!(ui_state.confirm, None);
    assert_eq!(outbox, [Command::LoadDiff(task)]);
}

#[test]
fn asking_the_agent_opens_the_drawer_on_chat_with_the_composer_focused() {
    let mut ui_state = UiState {
        drawer_tab: DrawerTab::Tasks,
        composer: "kept".to_string(),
        ..UiState::default()
    };
    ui_state.ask_agent(None);
    assert!(ui_state.drawer_open);
    assert_eq!(ui_state.drawer_tab, DrawerTab::Chat);
    assert!(ui_state.focus_composer);
    assert_eq!(ui_state.composer, "kept");
    ui_state.ask_agent(Some("Make a panel for "));
    assert_eq!(ui_state.composer, "Make a panel for ");
}

#[test]
fn entries_are_listed_by_kind_and_counted() {
    let entry = |name: &str, kind| Entry {
        name: name.to_string(),
        kind,
    };
    assert_eq!(entry_text(&entry("src", EntryKind::Dir)), "src/");
    assert_eq!(entry_text(&entry("a.md", EntryKind::File)), "a.md");
    assert_eq!(entry_text(&entry("pipe", EntryKind::Other)), "pipe (other)");
    assert_eq!(entry_count(1), "1 entry");
    assert_eq!(entry_count(3), "3 entries");
}

#[test]
fn the_status_card_says_what_is_ready_in_its_tone() {
    let ready = status_rows(&ready_report());
    assert!(ready.iter().all(|(_, _, tone)| *tone == Tone::Success));
    assert_eq!(ready[3].1, "Saved with the project");
    let missing = status_rows(&missing_report());
    assert_eq!(
        missing.map(|(what, value, _)| (what, value)),
        [
            ("Model connection", "Not connected"),
            ("Task runner", "Not installed"),
            ("Version control", "Not a repository"),
            ("Project configuration", "Not set up"),
        ]
    );
    let checking = SetupReportWith::backend(BackendStatus::Unknown);
    assert_eq!(status_rows(&checking)[1], ("Task runner", "Checking…", Tone::Neutral));
    let attention = SetupReportWith::backend(BackendStatus::NeedsAttention {
        problem: "p".to_string(),
        remedy: "r".to_string(),
    });
    assert_eq!(status_rows(&attention)[1].1, "Needs attention");
}

/// Reports that differ from the ready one in one way.
struct SetupReportWith;

impl SetupReportWith {
    fn backend(backend: BackendStatus) -> polywright_core::setup::SetupReport {
        polywright_core::setup::SetupReport {
            backend,
            ..ready_report()
        }
    }
}
