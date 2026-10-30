use polywright_core::{Command, Entry, EntryKind, TaskId};

use super::project_start::{entry_count, entry_text};
use super::*;

#[test]
fn pages_have_labels_and_project_start_comes_first() {
    assert_eq!(Page::default(), Page::ProjectStart);
    let labels: Vec<&str> = [
        Page::ProjectStart,
        Page::History,
        Page::Inbox,
        Page::Decisions,
        Page::Agents,
        Page::Panel("roadmap".to_string()),
    ]
    .iter()
    .map(Page::label)
    .collect();
    assert_eq!(
        labels,
        [
            "Project start",
            "History",
            "Inbox",
            "Decisions",
            "Agents",
            "Panel"
        ]
    );
}

#[test]
fn pages_are_remembered_by_key() {
    for page in [
        Page::ProjectStart,
        Page::History,
        Page::Inbox,
        Page::Decisions,
        Page::Agents,
        Page::Panel("roadmap".to_string()),
        Page::Agent("video-maker".to_string()),
        Page::File("src/main.rs".to_string()),
    ] {
        assert_eq!(Page::from_key(&page.key()), page);
    }
    assert_eq!(Page::Agent("a".to_string()).key(), "agent:a");
    assert_eq!(Page::History.key(), "history");
    assert_eq!(
        Page::from_key("changes"),
        Page::History,
        "History replaced Changes"
    );
    assert_eq!(Page::Panel("a".to_string()).key(), "panel:a");
    assert_eq!(Page::from_key("something else"), Page::ProjectStart);
}

#[test]
fn an_agent_s_page_shows_as_the_agents_page_in_the_nav() {
    let agent = Page::Agent("video-maker".to_string());
    assert_eq!(agent.in_nav(), &Page::Agents);
    assert_eq!(agent.label(), "Agent");
    assert_eq!(Page::History.in_nav(), &Page::History);
}

#[test]
fn opening_history_selects_the_task_and_asks_for_its_diff() {
    let mut ui_state = UiState {
        confirm: Some(Confirm::InitGit),
        ..UiState::default()
    };
    let mut outbox = Vec::new();
    let task = TaskId("t1".to_string());
    ui_state.open_history(&task, &mut outbox);
    assert_eq!(ui_state.page, Page::History);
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
