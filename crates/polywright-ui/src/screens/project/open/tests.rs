//! Opening what panels ask for: each target, and the toast for what isn't
//! there.

use polywright_core::worker::{HostedPanel, PanelEvent};
use polywright_core::{Project, TaskStatus};
use polywright_testkit::TempProject;
use serde_json::json;

use super::*;
use crate::tests::fixtures::{Parts, decision, task};

/// The request `value` describes.
fn asked(value: serde_json::Value) -> OpenRequest {
    serde_json::from_value(value).expect("a request")
}

/// Open each of `requests` as panel `tests` asked, in `project`; what the
/// toasts say.
fn open_all(parts: &mut Parts, project: &Project, requests: &[serde_json::Value]) -> Vec<String> {
    let egui = Context::default();
    for request in requests {
        super::request(&egui, &mut parts.ctx(project), &asked(request.clone()));
    }
    let alerts = parts.model.take_alerts().into_iter();
    alerts
        .map(|alert| match alert {
            Alert::CantOpen { why } => why,
            other => panic!("{other:?}"),
        })
        .collect()
}

#[test]
fn a_file_opens_at_its_line_and_a_refused_path_is_toasted() {
    let here = TempProject::new().with_file("src/a.rs", "fn a() {}\n");
    let project = Project {
        root: here.path().to_path_buf(),
        name: "here".to_owned(),
    };
    let mut parts = Parts::default();
    let said = open_all(
        &mut parts,
        &project,
        &[json!({"target": "file", "path": "src/a.rs", "line": 2})],
    );
    assert!(said.is_empty(), "{said:?}");
    assert_eq!(parts.ui_state.page, Page::File("src/a.rs".to_owned()));
    let to = parts.ui_state.editor.go_to.clone().expect("a place");
    assert_eq!((to.line, to.column), (2, 1));
    parts.ui_state.editor.go_to = None;
    let said = open_all(
        &mut parts,
        &project,
        &[
            json!({"target": "file", "path": "src/a.rs"}),
            json!({"target": "file", "path": "src/gone.rs", "line": 1}),
            json!({"target": "file"}),
        ],
    );
    // A file that isn't there opens in the editor, which says so once the
    // worker refuses to read it; only a path with none is refused here.
    assert_eq!(parts.ui_state.page, Page::File("src/gone.rs".to_owned()));
    assert!(parts.ui_state.editor.go_to.is_some(), "its line");
    assert_eq!(said.len(), 1, "{said:?}");
}

#[test]
fn panels_tasks_and_pages_open_and_what_isn_t_there_is_toasted() {
    let project = Project {
        root: "/nowhere".into(),
        name: "nowhere".to_owned(),
    };
    let mut parts = Parts::default();
    let todos = HostedPanel {
        id: "todos".to_owned(),
        title: "Todos".to_owned(),
        spec: None,
        errors: Vec::new(),
        saved: None,
        can_update: false,
    };
    parts.model.panels.apply(PanelEvent::Listed(vec![todos]));
    parts
        .model
        .tasks
        .loaded(vec![task("t1", "Add auth", TaskStatus::Succeeded)]);
    parts.model.ledger.records = vec![decision("d1", "Use Postgres", 1)];
    let mut check = |request: serde_json::Value, page: Page| {
        let said = open_all(&mut parts, &project, std::slice::from_ref(&request));
        assert!(said.is_empty(), "{request}: {said:?}");
        assert_eq!(parts.ui_state.page, page, "{request}");
    };
    check(
        json!({"target": "panel", "id": "todos"}),
        Page::Panel("todos".to_owned()),
    );
    check(json!({"target": "history"}), Page::History);
    check(json!({"target": "history", "id": "t1"}), Page::History);
    check(json!({"target": "decision"}), Page::Decisions);
    check(json!({"target": "decision", "id": "d1"}), Page::Decisions);
    check(json!({"target": "agents"}), Page::Agents);
    check(json!({"target": "start"}), Page::ProjectStart);
    check(json!({"target": "task", "id": "t1"}), Page::ProjectStart);
    assert_eq!(parts.ui_state.selected_task, Some(TaskId("t1".to_owned())));
    assert_eq!(
        parts.ui_state.reveal_decision,
        Some(DecisionId("d1".to_owned()))
    );
    assert!(parts.ui_state.drawer_open);
    assert_eq!(parts.ui_state.drawer_tab, DrawerTab::Tasks);
    assert_eq!(parts.ui_state.chat.task, Some(TaskId("t1".to_owned())));
    let said = open_all(
        &mut parts,
        &project,
        &[
            json!({"target": "panel", "id": "gone"}),
            json!({"target": "task", "id": "t9"}),
            json!({"target": "history", "id": "t9"}),
            json!({"target": "decision", "id": "d9"}),
            json!({"target": "colors"}),
        ],
    );
    assert_eq!(
        said,
        [
            missing("panel", "gone"),
            missing("task", "t9"),
            missing("task", "t9"),
            missing("decision", "d9"),
            "PolyWright can't open \u{201c}colors\u{201d}.".to_owned(),
        ]
    );
    assert_eq!(parts.ui_state.page, Page::ProjectStart, "nothing moved");
}

#[test]
fn settings_open_at_the_section_named() {
    let project = Project {
        root: "/nowhere".into(),
        name: "nowhere".to_owned(),
    };
    let mut parts = Parts::default();
    open_all(
        &mut parts,
        &project,
        &[json!({"target": "settings", "section": "model"})],
    );
    assert_eq!(parts.ui_state.open_settings, Some(SettingsSection::Model));
    open_all(&mut parts, &project, &[json!({"target": "settings"})]);
    assert_eq!(parts.ui_state.open_settings, Some(SettingsSection::General));
    let slugs: Vec<&str> = SettingsSection::ALL.iter().map(|s| s.slug()).collect();
    assert_eq!(slugs, polywright_core::open_targets::SETTINGS_SECTIONS);
    for section in SettingsSection::ALL {
        assert_eq!(SettingsSection::from_slug(section.slug()), Some(section));
    }
}

#[test]
fn a_clicked_item_opens_where_polywright_keeps_it() {
    // Live run 11's Build Progress: a task's row clicked did nothing.
    let at = |key: &str| item_request(key).map(|request| serde_json::to_value(request).unwrap());
    assert_eq!(at("task/t1"), Some(json!({"target": "task", "id": "t1"})));
    assert_eq!(
        at("decision/d1"),
        Some(json!({"target": "decision", "id": "d1"}))
    );
    assert_eq!(
        at("panel/todos"),
        Some(json!({"target": "panel", "id": "todos"}))
    );
    assert_eq!(at("agent/sprite-artist"), Some(json!({"target": "agents"})));
    assert_eq!(
        at("file/src/a.rs"),
        Some(json!({"target": "file", "path": "src/a.rs"}))
    );
    // Nothing PolyWright has a place for, and no key at all.
    assert_eq!(at("hero/hop"), None);
    assert_eq!(at("file/../etc/passwd"), None);
    assert_eq!(at("loose"), None);
}
