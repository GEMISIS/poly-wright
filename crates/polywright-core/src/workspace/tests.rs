use serde_json::json;

use super::*;

fn workspace() -> WorkspaceManifest {
    WorkspaceManifest {
        views: vec![
            ViewSpec {
                id: "open-todos".to_string(),
                title: "Open todos".to_string(),
                description: "What is left to do".to_string(),
                a2ui: json!({
                    "components": [
                        {"id": "root", "type": "Column", "children": ["title"]},
                        {"id": "title", "type": "Text", "text": {"path": "/title"}},
                    ],
                    "data": {"title": "Todos", "count": 2, "ratio": 0.5},
                }),
                accepted: true,
                storage: PanelStorage::Committed,
                error: None,
            },
            ViewSpec {
                id: "proposed".to_string(),
                title: "Proposed".to_string(),
                description: String::new(),
                a2ui: json!({"components": []}),
                accepted: false,
                storage: PanelStorage::Local,
                error: Some("broken".to_string()),
            },
        ],
    }
}

fn panel(id: &str) -> PanelFile {
    PanelFile {
        id: id.to_string(),
        title: format!("Panel {id}"),
        description: format!("About {id}"),
        a2ui: json!({"components": [{"id": "root", "component": "Text", "text": id}]}),
    }
}

fn found(id: &str, storage: PanelStorage) -> FoundPanel {
    (id.to_string(), storage, Ok(panel(id)))
}

fn entry(id: &str, accepted: bool) -> PanelEntry {
    PanelEntry {
        id: id.to_string(),
        accepted,
    }
}

/// Each view's id, whether it is accepted, and where it is kept.
fn summary(workspace: &WorkspaceManifest) -> Vec<(&str, bool, PanelStorage)> {
    workspace
        .views
        .iter()
        .map(|view| (view.id.as_str(), view.accepted, view.storage))
        .collect()
}

#[test]
fn a_workspace_starts_empty() {
    assert_eq!(WorkspaceManifest::default().views, vec![]);
    let empty: WorkspaceManifest = toml::from_str("").unwrap();
    assert_eq!(empty, WorkspaceManifest::default());
}

#[test]
fn a_workspace_round_trips_through_toml_and_json() {
    let workspace = workspace();
    let toml_back: WorkspaceManifest =
        toml::from_str(&toml::to_string_pretty(&workspace).unwrap()).unwrap();
    assert_eq!(toml_back, workspace);
    let json_back: WorkspaceManifest =
        serde_json::from_str(&serde_json::to_string(&workspace).unwrap()).unwrap();
    assert_eq!(json_back, workspace);
}

#[test]
fn a_view_without_a_description_takes_an_empty_one() {
    let view: ViewSpec =
        serde_json::from_str(r#"{"id":"v","title":"V","a2ui":"{}","accepted":false}"#).unwrap();
    assert_eq!(view.description, "");
    assert_eq!(view.a2ui, json!({}));
    assert_eq!(
        view.storage,
        PanelStorage::Committed,
        "kept with the project"
    );
    assert_eq!(view.error, None);
}

#[test]
fn a2ui_must_be_json_text() {
    let not_text =
        serde_json::from_str::<ViewSpec>(r#"{"id":"v","title":"V","a2ui":{},"accepted":false}"#);
    assert!(not_text.is_err());
    let not_json = serde_json::from_str::<ViewSpec>(
        r#"{"id":"v","title":"V","a2ui":"{nope","accepted":false}"#,
    );
    assert!(not_json.is_err());
}

#[test]
fn a_view_is_its_panel_file_and_back() {
    let view = ViewSpec::from_panel(panel("arch"), PanelStorage::Local, false);
    assert_eq!(view.title, "Panel arch");
    assert_eq!(view.description, "About arch");
    assert_eq!((view.accepted, view.storage), (false, PanelStorage::Local));
    assert_eq!(view.error, None);
    assert_eq!(view.panel_file(), panel("arch"));
}

#[test]
fn a_broken_panel_is_named_after_its_file_and_says_why() {
    let error = PanelError::Format("expected value at line 1".to_string());
    let view = ViewSpec::broken("arch", PanelStorage::Committed, &error, true);
    assert_eq!((view.id.as_str(), view.title.as_str()), ("arch", "arch"));
    assert_eq!(view.a2ui, serde_json::Value::Null);
    assert_eq!(
        view.error.as_deref(),
        Some("not a panel file: expected value at line 1")
    );
}

#[test]
fn the_workspace_file_keeps_only_order_and_acceptance() {
    let file = WorkspaceFile::of(&workspace());
    assert_eq!(
        file.panels,
        [entry("open-todos", true), entry("proposed", false)]
    );
    let text = toml::to_string_pretty(&file).unwrap();
    assert_eq!(
        text,
        "[[panels]]\nid = \"open-todos\"\naccepted = true\n\n[[panels]]\nid = \"proposed\"\naccepted = false\n"
    );
    let back: WorkspaceFile = toml::from_str(&text).unwrap();
    assert_eq!(back, file);
}

#[test]
fn listed_panels_come_in_order_then_the_rest_by_name_accepted() {
    let file = WorkspaceFile {
        panels: vec![entry("c", false), entry("a", true), entry("gone", true)],
        views: vec![],
    };
    let workspace = file.assemble(vec![
        found("a", PanelStorage::Committed),
        found("b", PanelStorage::Local),
        found("c", PanelStorage::Committed),
        found("d", PanelStorage::Committed),
    ]);
    assert_eq!(
        summary(&workspace),
        [
            ("c", false, PanelStorage::Committed),
            ("a", true, PanelStorage::Committed),
            ("b", true, PanelStorage::Local),
            ("d", true, PanelStorage::Committed),
        ],
        "a listed panel without a file is gone"
    );
    assert_eq!(workspace.views[0].title, "Panel c");
}

#[test]
fn a_name_found_twice_or_listed_twice_is_one_panel() {
    let file = WorkspaceFile {
        panels: vec![entry("a", true), entry("a", false)],
        views: vec![],
    };
    let workspace = file.assemble(vec![
        found("a", PanelStorage::Committed),
        found("a", PanelStorage::Local),
        found("b", PanelStorage::Committed),
        found("b", PanelStorage::Local),
    ]);
    assert_eq!(
        summary(&workspace),
        [
            ("a", true, PanelStorage::Committed),
            ("b", true, PanelStorage::Committed),
        ]
    );
}

#[test]
fn a_panel_file_that_cannot_be_read_stays_in_the_list() {
    let file = WorkspaceFile {
        panels: vec![entry("broken", false)],
        views: vec![],
    };
    let error = PanelError::Mismatch {
        file: "broken".to_string(),
        id: "other".to_string(),
    };
    let workspace = file.assemble(vec![(
        "broken".to_string(),
        PanelStorage::Local,
        Err(error.clone()),
    )]);
    assert_eq!(
        workspace.views,
        [ViewSpec::broken(
            "broken",
            PanelStorage::Local,
            &error,
            false
        )]
    );
}

#[test]
fn inline_views_are_still_read_after_the_listed_panels() {
    let inline = |id: &str, accepted: bool| ViewSpec {
        accepted,
        ..ViewSpec::from_panel(panel(id), PanelStorage::Committed, accepted)
    };
    let file = WorkspaceFile {
        panels: vec![entry("listed", true)],
        views: vec![
            inline("Open Todos", false),
            inline("listed", false),
            inline("moved", false),
            inline("open-todos", true),
        ],
    };
    let workspace = file.assemble(vec![
        found("listed", PanelStorage::Committed),
        found("moved", PanelStorage::Local),
        found("zz", PanelStorage::Committed),
    ]);
    assert_eq!(
        summary(&workspace),
        [
            ("listed", true, PanelStorage::Committed),
            ("open-todos", false, PanelStorage::Committed),
            ("moved", false, PanelStorage::Local),
            ("zz", true, PanelStorage::Committed),
        ],
        "an inline view takes a file's name, a file is the newer copy, and a \
         name is used once"
    );
    assert_eq!(workspace.views[1].title, "Panel Open Todos");
}

#[test]
fn an_old_workspace_file_reads_its_inline_views() {
    let text = "[[views]]\nid = \"v\"\ntitle = \"V\"\na2ui = \"{}\"\naccepted = true\n";
    let file: WorkspaceFile = toml::from_str(text).unwrap();
    assert_eq!(file.panels, []);
    let workspace = file.assemble(vec![]);
    assert_eq!(summary(&workspace), [("v", true, PanelStorage::Committed)]);
    let written = toml::to_string_pretty(&WorkspaceFile::of(&workspace)).unwrap();
    assert!(!written.contains("views"), "{written}");
}

#[test]
fn a_committed_panels_file_is_under_polywright_panels() {
    assert_eq!(panel_file("arch"), ".polywright/panels/arch.json");
    assert_eq!(
        std::path::PathBuf::from(panel_file("arch")),
        crate::panel::panel_path(std::path::Path::new(""), PanelStorage::Committed, "arch")
    );
}

#[test]
fn docs_and_panel_data_move_with_a_panel_and_back() {
    let local = PanelStorage::Local;
    let committed = PanelStorage::Committed;
    for (path, there) in [
        (
            "docs/architecture.md",
            ".polywright/local/docs/architecture.md",
        ),
        (
            ".polywright/data/roadmap.json",
            ".polywright/local/data/roadmap.json",
        ),
    ] {
        assert_eq!(moved_file(path, local).as_deref(), Some(there), "{path}");
        assert_eq!(
            moved_file(there, committed).as_deref(),
            Some(path),
            "{there}"
        );
        assert_eq!(moved_file(path, committed), None, "{path} is committed");
        assert_eq!(moved_file(there, local), None, "{there} is local");
    }
    for stays in [
        "README.md",
        "src/docs/a.md",
        ".polywright/project.toml",
        ".polywright/panels/arch.json",
        ".polywright/tasks/task_1.json",
        ".polywright/data/",
    ] {
        assert_eq!(moved_file(stays, local), None, "{stays}");
    }
    for stays in [
        ".polywright/local/panels/arch.json",
        ".polywright/local/notes.md",
    ] {
        assert_eq!(moved_file(stays, committed), None, "{stays}");
    }
}

#[test]
fn any_id_becomes_a_name_a_panel_file_can_take() {
    assert_eq!(file_id("open-todos"), "open-todos");
    assert_eq!(file_id(" Open Todos! "), "open-todos-");
    assert_eq!(file_id("état_v2"), "-tat-v2");
    assert_eq!(file_id("   "), "panel");
    assert_eq!(file_id(&"Long".repeat(30)), "long".repeat(16));
    for id in ["Open Todos", "", "état", &"x".repeat(100)] {
        assert!(valid_panel_id(&file_id(id)), "{id}");
    }
}
