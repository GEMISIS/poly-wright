//! Panels as files, end to end: the watcher a project's window starts,
//! moving a panel, the panel block for a
//! broken panel or one that shows files, and the files a specialist is told
//! to keep current.

use std::collections::BTreeMap;

use polywright_backend::tools::DISPATCH_SPECIALIST;
use polywright_core::panel::PanelStorage;
use polywright_core::settings::SettingsStore;
use polywright_core::setup::BackendStatus;
use polywright_core::store::StateStore;
use polywright_core::workspace::{ViewSpec, WorkspaceManifest};
use polywright_core::{Command, Event};
use serde_json::{Value, json};

use super::support::*;
use crate::panel_watch::MAINTAINED;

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
fn opening_the_workspace_starts_watching_the_files_panels_show() {
    let rig = with_panels(Rig::new(Vec::new()), vec![panel("arch", &["docs/a.md"])]);
    let root = rig.project.root.clone();
    std::fs::create_dir_all(root.join("docs")).unwrap();
    std::fs::write(root.join("docs/a.md"), "# A").unwrap();
    let mut h = rig.start();
    h.send(Command::LoadWorkspace);
    let files = h.next("the panel's files", &|e| {
        matches!(e, Event::PanelFiles { .. })
    });
    assert_eq!(
        files,
        Event::PanelFiles {
            view: "arch".to_string(),
            files: BTreeMap::from([("docs/a.md".to_string(), "# A".to_string())]),
            too_large: BTreeMap::new(),
        }
    );
    h.stop();
}

#[test]
fn a_panel_moves_on_command_and_the_default_place_is_a_setting() {
    let rig = with_panels(Rig::new(Vec::new()), vec![panel("arch", &[])]);
    let mut h = rig.start();
    h.send(Command::MovePanel {
        view: "arch".to_string(),
        storage: PanelStorage::Local,
        files: Vec::new(),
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
         .polywright/local/panels/broken.json, has an error: not a panel file: EOF\nTo fix it, \
         dispatch the `panel_designer` and name the panel \"broken\" in the task."
    );
    h.stop();
}

#[test]
fn a_specialist_that_takes_it_is_told_which_files_panels_show() {
    let mut rig = Rig::with(
        vec![
            calls(vec![call("d", DISPATCH_SPECIALIST, dispatch_args("coder"))]),
            reply("Started."),
        ],
        Vec::new(),
        BackendStatus::Ready {
            version: "lev 1.0".to_string(),
        },
    );
    let coder = rig
        .catalog
        .specialists
        .iter_mut()
        .find(|specialist| specialist.id == "coder")
        .unwrap();
    coder.graph = json!({"inputs": [{"name": "task"}, {"name": MAINTAINED}]});
    let rig = with_panels(rig, vec![panel("arch", &["docs/architecture.md"])]);
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Do it");
    h.task_started();
    let request = &h.rig.backend.wait_started(1)[0];
    let context: Vec<(&str, &str)> = request
        .context
        .iter()
        .map(|(name, text)| (name.as_str(), text.as_str()))
        .collect();
    // The files panels show come last but for how much the user wants to
    // be consulted, which every specialist hears.
    assert_eq!(context.last().map(|(name, _)| *name), Some("autonomy"));
    assert_eq!(
        context.iter().rev().nth(1),
        Some(&(
            MAINTAINED,
            "docs/architecture.md — the Architecture panel: How the parts fit"
        ))
    );
    h.stop();
}
