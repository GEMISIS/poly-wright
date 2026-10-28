//! Panels as files, end to end: the panel host a project's window starts,
//! moving a panel, and the panel block for a broken panel or one that
//! shows files.

use polywright_core::panel::PanelStorage;
use polywright_core::settings::SettingsStore;
use polywright_core::store::StateStore;
use polywright_core::workspace::{ViewSpec, WorkspaceManifest};
use polywright_core::worker::PanelEvent;
use polywright_core::{Command, Event};
use serde_json::{Value, json};

use super::support::*;

fn bound(files: &[&str]) -> Value {
    let sources: serde_json::Map<String, Value> = files
        .iter()
        .enumerate()
        .map(|(n, file)| (format!("f{n}"), json!({"kind": "file", "path": file})))
        .collect();
    json!({"pipeui": 1, "sources": sources})
}

fn panel(id: &str, files: &[&str]) -> ViewSpec {
    ViewSpec {
        id: id.to_string(),
        title: "Architecture".to_string(),
        description: "How the parts fit".to_string(),
        doc: bound(files),
        accepted: true,
        storage: PanelStorage::Committed,
        error: None,
    }
}

fn with_panels(rig: Rig, views: Vec<ViewSpec>) -> Rig {
    rig.store
        .inner
        .save_workspace(&WorkspaceManifest { views })
        .unwrap();
    rig
}

#[test]
fn opening_the_workspace_lists_its_panels_checked() {
    let rig = with_panels(Rig::new(Vec::new()), vec![panel("arch", &["docs/a.md"])]);
    let mut h = rig.start();
    h.send(Command::LoadWorkspace);
    let listed = h.next("the panels", &|e| {
        matches!(e, Event::Panel(PanelEvent::Listed(_)))
    });
    let Event::Panel(PanelEvent::Listed(panels)) = listed else {
        unreachable!()
    };
    assert_eq!(panels[0].id, "arch");
    assert!(panels[0].failed(), "a pipeui document is no spec");
    h.stop();
}

#[test]
fn a_panel_moves_on_command_and_the_default_place_is_a_setting() {
    let rig = with_panels(Rig::new(Vec::new()), vec![panel("arch", &[])]);
    let mut h = rig.start();
    h.send(Command::MovePanel {
        view: "arch".to_string(),
        storage: PanelStorage::Local,
    });
    let moved = h.next("the workspace", &|e| matches!(e, Event::Workspace(_)));
    assert!(matches!(moved, Event::Workspace(w) if w.views[0].storage == PanelStorage::Local));
    h.send(Command::SetPanelStorage(PanelStorage::Local));
    let report = h.setup();
    assert_eq!(report.panel_storage, PanelStorage::Local);
    let rig = h.stop();
    assert_eq!(
        rig.settings.inner.load().unwrap().panel_storage,
        PanelStorage::Local
    );
}

#[test]
fn the_panel_block_says_which_files_a_panel_shows_and_what_is_wrong_with_a_broken_one() {
    let broken = ViewSpec {
        error: Some("not a panel file: EOF".to_string()),
        storage: PanelStorage::Local,
        ..panel("broken", &[])
    };
    let rig = with_panels(
        Rig::new(vec![reply("One."), reply("Two.")]),
        vec![panel("arch", &["docs/a.md", "docs/b.md"]), broken],
    );
    let mut h = rig.start();
    let conversation = h.open();
    h.say_from(&conversation, "Explain", "arch");
    h.turn_finished();
    h.say_from(&conversation, "Fix it", "broken");
    h.turn_finished();
    let requests = h.requests(2);
    assert!(
        block(&requests[0], "origin").ends_with(&format!(
            "\nIt shows these project files: docs/a.md, docs/b.md{}",
            version_line_of(&panel("arch", &["docs/a.md", "docs/b.md"]))
        )),
        "{}",
        block(&requests[0], "origin")
    );
    assert_eq!(
        block(&requests[1], "origin"),
        "The user is asking from the panel \"broken\", whose file, \
         .polywright/local/panels/broken.yaml, has an error: not a panel file: EOF\nTo fix it, \
         dispatch the `panel_designer` and name the panel \"broken\" in the task."
    );
    h.stop();
}
