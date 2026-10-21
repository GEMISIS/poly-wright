use std::collections::BTreeMap;

use polywright_backend::tools::{PANEL_VERSIONS, PROPOSE_PANEL, READ_PANEL, RESTORE_PANEL};
use polywright_core::panel::PanelStorage;
use polywright_core::store::StateStore;
use polywright_core::workspace::{ViewSpec, WorkspaceManifest};
use serde_json::{Value, json};

use super::*;
use crate::tests::support::{Rig, call, calls, reply, result_of, version_of};

/// propose_panel's arguments for the panel `todos` saying `text`.
fn todos(text: &str) -> Value {
    json!({
        "id": "todos",
        "title": "Todos",
        "description": "",
        "pipeui": {"pipeui": 1, "ui": {"kind": "text", "text": text}}
    })
}

#[test]
fn a_panel_is_read_then_replaced_from_the_version_read() {
    let first = todos("one");
    let mut stale = todos("two");
    stale["base"] = json!("00000000");
    let mut based = todos("two");
    based["base"] = json!(version_of(&first));
    let mut h = Rig::new(vec![
        calls(vec![
            call("new", PROPOSE_PANEL, first.clone()),
            call("read", READ_PANEL, json!({"id": "todos"})),
            call("ghost", READ_PANEL, json!({"id": "ghost"})),
            call("unbased", PROPOSE_PANEL, todos("two")),
            call("stale", PROPOSE_PANEL, stale),
            call("based", PROPOSE_PANEL, based),
            call("none", PANEL_VERSIONS, json!({"id": "ghost"})),
        ]),
        calls(vec![
            call("listed", PANEL_VERSIONS, json!({"id": "todos"})),
            call("back", RESTORE_PANEL, json!({"id": "todos", "version": 1})),
            call(
                "missing",
                RESTORE_PANEL,
                json!({"id": "todos", "version": 9}),
            ),
        ]),
        reply("Done."),
    ])
    .start();
    let conversation = h.open();
    h.say(&conversation, "Change the todos");
    h.turn_finished();
    let requests = h.requests(3);
    let one = version_of(&first);
    let two = version_of(&todos("two"));
    let (read, error) = result_of(&requests[1], "read");
    assert!(!error, "{read} / {:?}", result_of(&requests[1], "new"));
    assert!(read.starts_with(&format!("The panel \"todos\", at version {one}.")));
    assert!(read.ends_with(&format!("call propose_panel with base \"{one}\".")));
    assert_eq!(
        result_of(&requests[1], "ghost"),
        (
            "There is no panel \"ghost\" (or its file is broken).".to_string(),
            true
        )
    );
    let (unbased, error) = result_of(&requests[1], "unbased");
    assert!(error);
    assert_eq!(
        unbased,
        format!(
            "The panel \"todos\" exists, at version {one}: replacing it needs `base`. {BASE_HINT}"
        )
    );
    let (stale, error) = result_of(&requests[1], "stale");
    assert!(error);
    assert!(stale.starts_with(&format!(
        "The panel \"todos\" changed since version 00000000: it is at version {one} now."
    )));
    let (based, error) = result_of(&requests[1], "based");
    assert!(!error, "{based}");
    assert!(based.contains(&format!("at version {two}")), "{based}");
    assert_eq!(
        result_of(&requests[1], "none").0,
        "PolyWright has kept no versions of the panel \"ghost\" yet."
    );
    let listed = result_of(&requests[2], "listed").0;
    assert!(listed.starts_with("The versions of the panel \"todos\", newest first"));
    assert!(listed.contains("- 2 · "), "{listed}");
    assert!(
        listed.contains(&format!(
            "· Project Agent · 1 file changed · {two} (the panel now)"
        )),
        "{listed}"
    );
    assert!(listed.contains(&format!("· Project Agent · 1 file kept · {one}")));
    let (back, error) = result_of(&requests[2], "back");
    assert!(!error, "{back}");
    assert!(back.starts_with("Restored version 1 of the panel \"todos\": it is at version "));
    assert!(result_of(&requests[2], "missing").1);
    // The panel the rejected replaces were refused for never counted
    // against propose_panel's two tries.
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
    assert!(text.contains("Its file, .polywright/local/panels/todos.json:"));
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

#[test]
fn a_broken_panel_needs_no_base() {
    let unit = Rig::new(Vec::new()).unit();
    let broken = ViewSpec {
        error: Some("not a panel file".to_string()),
        ..ViewSpec::from_panel(
            polywright_core::panel::PanelFile {
                id: "todos".to_string(),
                title: "Todos".to_string(),
                description: String::new(),
                doc: json!(null),
            },
            PanelStorage::Committed,
            true,
        )
    };
    unit.rig
        .store
        .inner
        .save_workspace(&WorkspaceManifest {
            views: vec![broken],
        })
        .unwrap();
    let args: ProposePanelArgs = serde_json::from_value(todos("one")).unwrap();
    assert_eq!(unit.service.based(&args), Ok(()));
}
