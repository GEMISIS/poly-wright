use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use polywright_core::manifest::ProjectManifest;
use polywright_core::store::{FsStateStore, StateStore};
use polywright_core::workspace::{ViewSpec, WorkspaceManifest};
use polywright_testkit::{TempProject, tracing_guard};

use super::*;

fn opened() -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000)
}

fn entry(path: PathBuf, name: &str) -> RecentEntry {
    RecentEntry {
        path,
        name: name.to_string(),
        last_opened: opened().into(),
    }
}

fn view(id: &str) -> ViewSpec {
    ViewSpec {
        id: id.to_string(),
        title: id.to_string(),
        description: String::new(),
        a2ui: serde_json::json!({"components": []}),
        accepted: true,
        storage: Default::default(),
        error: None,
    }
}

/// A folder set up the way the Project Creator leaves it.
fn set_up(name: &str, panels: &[&str]) -> TempProject {
    let temp = TempProject::named(name);
    let store = FsStateStore::new(temp.path());
    let manifest = ProjectManifest {
        description: "A todo list".to_string(),
        kind: Some("static web app".to_string()),
        tools: vec!["html".to_string(), "css".to_string()],
        ..ProjectManifest::named("Todo Web")
    };
    store.init(&manifest).unwrap();
    store
        .save_workspace(&WorkspaceManifest {
            views: panels.iter().map(|id| view(id)).collect(),
        })
        .unwrap();
    temp
}

#[test]
fn a_set_up_project_shows_its_configuration() {
    let temp = set_up("todo-web", &["roadmap", "ideas", "bugs"]);
    let card = card_for(&entry(temp.path().to_path_buf(), "todo-web"));
    assert_eq!(card.status, CardStatus::Ready);
    assert_eq!(card.path, temp.path());
    assert_eq!(card.name, "Todo Web", "the product's name wins");
    assert_eq!(card.description, "A todo list");
    assert_eq!(card.kind.as_deref(), Some("static web app"));
    assert_eq!(card.tools, ["html", "css"]);
    assert_eq!(card.panels, 3);
    assert_eq!(card.last_opened, opened());
}

#[test]
fn a_project_with_no_panels_yet_counts_none() {
    let temp = set_up("todo-web", &[]);
    let card = card_for(&entry(temp.path().to_path_buf(), "todo-web"));
    assert_eq!(card.status, CardStatus::Ready);
    assert_eq!(card.panels, 0);
}

#[test]
fn a_blank_product_name_falls_back_to_the_folder_name() {
    let temp = TempProject::named("todo-web");
    FsStateStore::new(temp.path())
        .init(&ProjectManifest::named("  "))
        .unwrap();
    let card = card_for(&entry(temp.path().to_path_buf(), "todo-web"));
    assert_eq!(card.status, CardStatus::Ready);
    assert_eq!(card.name, "todo-web");
}

#[test]
fn a_folder_without_polywright_state_is_not_set_up() {
    let temp = TempProject::named("legacy").with_file("index.html", "");
    let card = card_for(&entry(temp.path().to_path_buf(), "legacy"));
    assert_eq!(card.status, CardStatus::NotSetUp);
    assert_eq!(card.name, "legacy");
    assert_eq!(card.panels, 0);
    assert!(
        !temp.path().join(".polywright").exists(),
        "reading a card never sets a project up"
    );
}

#[test]
fn a_state_folder_without_a_manifest_is_not_set_up() {
    let temp = TempProject::new().with_marker();
    let card = card_for(&entry(temp.path().to_path_buf(), "half"));
    assert_eq!(card.status, CardStatus::NotSetUp);
}

#[test]
fn a_folder_that_is_gone_is_missing() {
    let temp = TempProject::new();
    let card = card_for(&entry(temp.path().join("deleted"), "todo-web"));
    assert_eq!(card.status, CardStatus::Missing);
    assert_eq!(card.name, "todo-web");
}

#[test]
fn a_file_where_a_folder_was_is_unreadable() {
    let temp = TempProject::new().with_file("todo-web", "oops");
    let card = card_for(&entry(temp.path().join("todo-web"), "todo-web"));
    assert_eq!(
        card.status,
        CardStatus::Unreadable(NOT_A_FOLDER.to_string())
    );
}

#[test]
fn a_path_the_system_refuses_to_inspect_is_unreadable() {
    let _trace = tracing_guard();
    // A NUL byte is an invalid path on every system, and not a "not found".
    let card = card_for(&entry(PathBuf::from("bad\0path"), "todo-web"));
    assert_eq!(card.status, CardStatus::Unreadable(CANNOT_LOOK.to_string()));
}

#[test]
fn a_damaged_manifest_is_unreadable() {
    let _trace = tracing_guard();
    let temp = TempProject::new().with_file(".polywright/project.toml", "name = [");
    let card = card_for(&entry(temp.path().to_path_buf(), "todo-web"));
    assert_eq!(
        card.status,
        CardStatus::Unreadable(CANNOT_READ_CONFIG.to_string())
    );
    assert_eq!(card.description, "");
}

#[test]
fn damaged_panels_are_unreadable() {
    let _trace = tracing_guard();
    let temp = set_up("todo-web", &["roadmap"]);
    std::fs::write(temp.path().join(".polywright/workspace.toml"), "views = 3").unwrap();
    let card = card_for(&entry(temp.path().to_path_buf(), "todo-web"));
    assert_eq!(
        card.status,
        CardStatus::Unreadable(CANNOT_READ_PANELS.to_string())
    );
    assert_eq!(card.panels, 0);
    assert_eq!(
        card.description, "",
        "nothing is shown from a half-read project"
    );
}
