//! Panels as files, end to end: the watcher a project's window starts,
//! moving a panel, where propose_panel keeps a panel, the panel block for a
//! broken panel or one that shows files, and the files a specialist is told
//! to keep current.

use std::collections::BTreeMap;

use polywright_backend::tools::{DISPATCH_SPECIALIST, PROPOSE_PANEL};
use polywright_core::manifest::ProjectManifest;
use polywright_core::panel::PanelStorage;
use polywright_core::settings::{SettingsStore, UserSettings};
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

fn propose(id: &str, call_id: &str, storage: Option<&str>) -> polywright_backend::TurnItem {
    let mut args = json!({
        "id": id,
        "title": "Notes",
        "pipeui": {"pipeui": 1, "ui": {"kind": "text", "text": "Hi"}}
    });
    if let Some(storage) = storage {
        args["storage"] = json!(storage);
    }
    call(call_id, PROPOSE_PANEL, args)
}

#[test]
fn propose_panel_keeps_a_panel_where_it_is_asked_or_already_is_or_the_project_keeps_them() {
    let mut manifest = ProjectManifest::named("demo");
    manifest.panel_storage = Some(PanelStorage::Local);
    let rig = Rig::new(vec![
        calls(vec![
            propose("notes", "a", None),
            propose("shared", "b", Some("committed")),
        ]),
        calls(vec![propose("shared", "c", None)]),
        reply("Done."),
    ])
    .manifest(manifest)
    .settings(UserSettings {
        panel_storage: PanelStorage::Committed,
        ..UserSettings::default()
    });
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Make panels");
    h.turn_finished();
    let saved = h.rig.store.inner.load_workspace().unwrap();
    let storages: Vec<(&str, PanelStorage)> = saved
        .views
        .iter()
        .map(|view| (view.id.as_str(), view.storage))
        .collect();
    assert_eq!(
        storages,
        [
            ("notes", PanelStorage::Local),
            ("shared", PanelStorage::Committed),
        ],
        "the project's choice, then what the call asked, and a replaced panel \
         stays where it was"
    );
    h.stop();
}

/// A propose_panel call for `id`, whose transform reads `transforms/t.js`,
/// bringing `assets`.
fn scripted(
    call_id: &str,
    id: &str,
    assets: Value,
    description: &str,
) -> polywright_backend::TurnItem {
    let args = json!({
        "id": id,
        "title": "Tests",
        "description": description,
        "pipeui": {
            "pipeui": 1,
            "ui": {"kind": "text", "id": "out"},
            "transforms": {"t": {"kind": "js", "src": "transforms/t.js"}}
        },
        "assets": assets
    });
    call(call_id, PROPOSE_PANEL, args)
}

#[test]
fn propose_panel_checks_its_assets_then_writes_them_into_the_panel_folder() {
    let script = json!({"transforms/t.js": "export function run() {}"});
    // Two turns: a third rejected call in one turn would be refused.
    let rig = Rig::new(vec![
        calls(vec![
            scripted("bad", "tests", json!({"transforms/t.exe": "x"}), ""),
            scripted("missing", "tests", json!({}), ""),
        ]),
        reply("Not yet."),
        calls(vec![
            scripted("blocked", "blocked", script.clone(), ""),
            scripted("good", "tests", script, "warn"),
        ]),
        reply("Done."),
    ]);
    let root = rig.project.root.clone();
    let panels = root.join(".polywright/panels");
    std::fs::create_dir_all(&panels).unwrap();
    std::fs::write(panels.join("blocked"), "").unwrap();
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Make a test panel");
    h.turn_finished();
    h.say(&conversation, "Try again");
    h.turn_finished();
    let requests = h.requests(4);
    let request = &requests[1];
    let (bad, error) = result_of(request, "bad");
    assert!(error && bad.contains("must be one of"), "{bad}");
    assert!(
        bad.ends_with("Fix the assets and call propose_panel again."),
        "{bad}"
    );
    let (missing, error) = result_of(request, "missing");
    assert!(
        error && missing.contains("error[bad-asset] /transforms/t/src: no transforms/t.js"),
        "{missing}"
    );
    let request = &requests[3];
    let (blocked, error) = result_of(request, "blocked");
    assert!(
        error && blocked.starts_with("Could not write the panel's assets: "),
        "{blocked}"
    );
    let (good, error) = result_of(request, "good");
    assert!(!error, "{good}");
    assert!(good.starts_with("Proposed the panel \"Tests\""), "{good}");
    assert!(
        good.ends_with(" Worth fixing:\nwarning[unused] (document): a warning"),
        "{good}"
    );
    assert_eq!(
        std::fs::read_to_string(panels.join("tests/transforms/t.js")).unwrap(),
        "export function run() {}"
    );
    let saved = h.rig.store.inner.load_workspace().unwrap();
    let document = &saved.views[0].doc;
    assert_eq!(
        (document["pipeui"].clone(), document["id"].clone()),
        (json!(1), json!("tests"))
    );
    h.stop();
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
        block(&requests[0], "panel").ends_with(&format!(
            "\nIt shows these project files: docs/a.md, docs/b.md{}",
            version_line_of(&panel("arch", &["docs/a.md", "docs/b.md"]))
        )),
        "{}",
        block(&requests[0], "panel")
    );
    assert_eq!(
        block(&requests[1], "panel"),
        "The user is asking from the panel \"broken\", whose file, \
         .polywright/local/panels/broken.json, has an error: not a panel file: EOF\nTo fix it, \
         call propose_panel with the id \"broken\" and the whole panel."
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
