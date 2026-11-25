use std::collections::BTreeMap;

use polywright_backend::tools::{PANEL_VERSIONS, READ_PANEL, RESTORE_PANEL};
use polywright_core::panel::PanelStorage;
use polywright_core::store::StateStore;
use polywright_core::workspace::{ViewSpec, WorkspaceManifest};
use serde_json::json;

use super::*;
use crate::tests::support::{Rig, call, calls, reply, result_of};

/// The panel `todos` saying `text`, kept with the project.
fn todos(text: &str) -> ViewSpec {
    ViewSpec {
        id: "todos".to_string(),
        title: "Todos".to_string(),
        description: String::new(),
        doc: json!({"pipeui": 1, "ui": {"kind": "text", "text": text}}),
        accepted: true,
        storage: PanelStorage::Committed,
        error: None,
    }
}

/// `view` as a version of it holds it, with no assets.
fn state_of(view: &ViewSpec) -> PanelState {
    PanelState {
        storage: view.storage,
        panel: polywright_core::panel::to_text(&view.panel_file()),
        assets: BTreeMap::new(),
    }
}

#[test]
fn a_panel_is_read_its_versions_listed_and_one_restored() {
    let rig = Rig::new(vec![
        calls(vec![
            call("read", READ_PANEL, json!({"id": "todos"})),
            call("ghost", READ_PANEL, json!({"id": "ghost"})),
            call("none", PANEL_VERSIONS, json!({"id": "ghost"})),
            call("listed", PANEL_VERSIONS, json!({"id": "todos"})),
            call("back", RESTORE_PANEL, json!({"id": "todos", "version": 1})),
            call(
                "missing",
                RESTORE_PANEL,
                json!({"id": "todos", "version": 9}),
            ),
        ]),
        reply("Done."),
    ]);
    let (one, two) = (todos("one"), todos("two"));
    let root = rig.project.root.clone();
    for (view, by) in [(&one, ChangedBy::Earlier), (&two, ChangedBy::You)] {
        rig.store
            .inner
            .save_workspace(&WorkspaceManifest {
                views: vec![view.clone()],
            })
            .unwrap();
        panel_versions::record_state(&root, "todos", &state_of(view), by, "").unwrap();
    }
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Go back on the todos");
    h.turn_finished();
    let requests = h.requests(2);
    let (one, two) = (state_of(&one).hash(), state_of(&two).hash());
    let (read, error) = result_of(&requests[1], "read");
    assert!(!error, "{read}");
    assert!(read.starts_with(&format!("The panel \"todos\", at version {two}.")));
    assert!(read.ends_with(
        "To change what it shows, call set_panel with `panel` \"todos\": write its arrangement, \
         or give a `request` for the panel builder."
    ));
    assert_eq!(
        result_of(&requests[1], "ghost"),
        (
            "There is no panel \"ghost\" (or its file is broken).".to_string(),
            true
        )
    );
    assert_eq!(
        result_of(&requests[1], "none").0,
        "PolyWright has kept no versions of the panel \"ghost\" yet."
    );
    let listed = result_of(&requests[1], "listed").0;
    assert!(listed.starts_with("The versions of the panel \"todos\", newest first"));
    assert!(
        listed.contains(&format!("· {two} (the panel now)")),
        "{listed}"
    );
    assert!(listed.contains(&format!("· {one}")), "{listed}");
    let (back, error) = result_of(&requests[1], "back");
    assert!(!error, "{back}");
    assert!(back.starts_with("Restored version 1 of the panel \"todos\": it is at version "));
    assert!(result_of(&requests[1], "missing").1);
    let saved = h.rig.store.inner.load_workspace().unwrap();
    assert_eq!(saved.views[0].doc["ui"]["text"], "one");
    h.stop();
}

#[test]
fn without_project_state_a_panel_cannot_be_read_or_restored() {
    let unit = Rig::new(Vec::new()).without_state().unit();
    let id = PanelIdArgs {
        id: "todos".to_string(),
    };
    assert_eq!(unit.service.read_panel(&id), Err(NO_STATE.to_string()));
    let restore = RestorePanelArgs {
        id: "todos".to_string(),
        version: 1,
    };
    assert_eq!(
        unit.service.restore_panel_call(&restore),
        Err(NO_STATE.to_string())
    );
}

#[test]
fn a_panel_read_whole_keeps_its_assets_within_the_budget() {
    let state = PanelState {
        storage: PanelStorage::Local,
        panel: "{}\n".to_string(),
        assets: BTreeMap::from([
            ("transforms/a.js".to_string(), b"short".to_vec()),
            ("transforms/big.js".to_string(), vec![b'x'; 400]),
            ("web/logo.png".to_string(), vec![0xff, 0xfe]),
        ]),
    };
    let text = panel_text("todos", &state, 300);
    assert!(text.contains("Its file, .polywright/local/panels/todos.yaml:"));
    assert!(text.contains("- transforms/a.js (5 bytes):\n```\nshort\n```"));
    assert!(text.contains(
        "- transforms/big.js (400 bytes, left out: read it with read_file at \
         .polywright/local/panels/todos/transforms/big.js)"
    ));
    assert!(text.contains("- web/logo.png (2 bytes, not text)"));
    let bare = PanelState {
        assets: BTreeMap::new(),
        ..state
    };
    assert!(!panel_text("todos", &bare, 300).contains("Its assets"));
}
