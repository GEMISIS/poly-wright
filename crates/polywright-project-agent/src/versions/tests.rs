use polywright_core::Command;
use polywright_core::store::StateStore;
use polywright_core::workspace::WorkspaceManifest;
use serde_json::json;

use super::*;
use crate::tests::support::{Rig, Unit};

/// A panel as the workspace holds it, kept with the project.
fn view(id: &str, text: &str) -> ViewSpec {
    ViewSpec {
        id: id.to_string(),
        title: format!("{id} panel"),
        description: String::new(),
        doc: json!({"pipeui": 1, "ui": {"kind": "text", "text": text}}),
        accepted: true,
        storage: PanelStorage::Committed,
        error: None,
    }
}

/// A service whose workspace holds `views`.
fn unit(views: Vec<ViewSpec>) -> Unit {
    let rig = Rig::new(Vec::new());
    rig.store
        .inner
        .save_workspace(&WorkspaceManifest { views })
        .unwrap();
    rig.unit()
}

/// Write `text` at `path` in the project.
fn put(unit: &Unit, path: &str, text: &str) {
    let path = unit.rig.project.root.join(path);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

/// Change the panel `id` to say `text`, as a writer would.
fn change(unit: &Unit, id: &str, text: &str, by: ChangedBy) {
    let ids = [id.to_string()];
    let _changing = unit.service.panel_change();
    unit.service.before_panel_change(&ids);
    let mut workspace = unit.rig.store.inner.load_workspace().unwrap();
    workspace.views.retain(|known| known.id != id);
    workspace.views.push(view(id, text));
    unit.rig.store.inner.save_workspace(&workspace).unwrap();
    unit.service.after_panel_change(&ids, by, "");
}

fn root(unit: &Unit) -> &std::path::Path {
    &unit.rig.project.root
}

#[test]
fn every_change_keeps_the_state_before_and_after_it() {
    let unit = unit(vec![view("todos", "one")]);
    change(&unit, "todos", "two", ChangedBy::Agent);
    let versions = panel_versions::list(root(&unit), "todos");
    let by: Vec<ChangedBy> = versions.iter().map(|v| v.by.clone()).collect();
    assert_eq!(by, [ChangedBy::Agent, ChangedBy::Earlier]);
    assert_eq!(
        unit.service.panel_hash("todos"),
        Some(versions[0].hash.clone())
    );
    // Nothing changed: nothing kept.
    unit.service
        .after_panel_change(&["todos".to_string()], ChangedBy::You, "");
    assert_eq!(panel_versions::list(root(&unit), "todos").len(), 2);
    // A panel that is not there has nothing to keep.
    unit.service
        .after_panel_change(&["ghost".to_string()], ChangedBy::You, "");
    assert!(panel_versions::list(root(&unit), "ghost").is_empty());
    assert_eq!(unit.service.panel_hash("ghost"), None);
}

#[test]
fn a_panel_on_disk_is_read_from_its_file_and_assets() {
    let unit = unit(vec![view("todos", "one")]);
    let file = "panel_id: todos\ntitle: Todos\n";
    put(&unit, ".polywright/panels/todos.yaml", file);
    put(&unit, ".polywright/panels/todos/transforms/a.js", "a");
    let state = unit.service.panel_state("todos").unwrap();
    assert_eq!(state.panel, file);
    assert_eq!(state.assets["transforms/a.js"], b"a".to_vec());
    // A broken file is the workspace's to tell.
    put(&unit, ".polywright/panels/todos.yaml", "nope");
    let state = unit.service.panel_state("todos").unwrap();
    assert!(state.panel.contains("text: one"));
    // So is a broken panel there.
    let mut broken = view("todos", "one");
    broken.error = Some("not a panel file".to_string());
    unit.rig
        .store
        .inner
        .save_workspace(&WorkspaceManifest {
            views: vec![broken],
        })
        .unwrap();
    assert_eq!(unit.service.panel_state("todos"), None);
}

#[test]
fn without_project_state_nothing_is_kept() {
    let unit = Rig::new(Vec::new()).without_state().unit();
    unit.service
        .after_panel_change(&["todos".to_string()], ChangedBy::You, "");
    assert!(!root(&unit).join(".polywright/local").exists());
}

#[test]
fn a_version_that_cannot_be_kept_is_no_reason_to_stop() {
    let unit = unit(vec![view("todos", "one")]);
    put(
        &unit,
        ".polywright/local/panel-versions/todos",
        "in the way",
    );
    change(&unit, "todos", "two", ChangedBy::Agent);
    assert_eq!(
        unit.rig.store.inner.load_workspace().unwrap().views[0].doc["ui"]["text"],
        "two"
    );
}

#[test]
fn the_versions_and_a_preview_come_back_as_events() {
    let unit = unit(vec![view("todos", "one")]);
    put(&unit, ".polywright/panels/todos/web/a.html", "a");
    put(&unit, ".polywright/panels/todos/web/b.html", "b");
    change(&unit, "todos", "one", ChangedBy::Agent);
    put(&unit, ".polywright/panels/todos/web/a.html", "changed");
    std::fs::remove_file(root(&unit).join(".polywright/panels/todos/web/b.html")).unwrap();
    put(&unit, ".polywright/panels/todos/web/c.html", "new");
    change(&unit, "todos", "two", ChangedBy::You);
    unit.service
        .handle(Command::LoadPanelVersions("todos".to_string()));
    unit.service.handle(Command::LoadPanelVersion {
        panel: "todos".to_string(),
        seq: 1,
    });
    let events = unit.events();
    let versions = events.iter().find_map(|event| match event {
        Event::PanelVersions { panel, versions } if panel == "todos" => Some(versions),
        _ => None,
    });
    assert_eq!(versions.unwrap().len(), 3);
    let diff = events.iter().find_map(|event| match event {
        Event::PanelVersionPreview {
            panel,
            seq: 1,
            diff,
        } if panel == "todos" => diff.clone(),
        _ => None,
    });
    let diff = diff.unwrap();
    for part in [
        "diff --git a/.polywright/panels/todos.yaml",
        "-  text: two",
        "+  text: one",
        "diff --git a/.polywright/panels/todos/web/a.html",
        "+a",
        "diff --git a/.polywright/panels/todos/web/b.html",
        "new file mode",
        "diff --git a/.polywright/panels/todos/web/c.html",
        "deleted file mode",
    ] {
        assert!(diff.contains(part), "{part:?} in {diff}");
    }
    // The newest is the panel now: putting it back changes nothing.
    assert_eq!(unit.service.version_diff("todos", 3), Some(String::new()));
    assert_eq!(unit.service.version_diff("todos", 9), None);
}

#[test]
fn a_preview_of_a_panel_that_is_gone_adds_it_whole() {
    let unit = unit(vec![view("todos", "one")]);
    put(&unit, ".polywright/panels/todos/web/a.html", "a");
    change(&unit, "todos", "one", ChangedBy::Agent);
    std::fs::remove_dir_all(root(&unit).join(".polywright/panels/todos")).unwrap();
    unit.rig
        .store
        .inner
        .save_workspace(&WorkspaceManifest::default())
        .unwrap();
    let diff = unit.service.version_diff("todos", 1).unwrap();
    assert_eq!(diff.matches("new file mode").count(), 2, "{diff}");
}

#[test]
fn restoring_puts_a_version_back_and_keeps_the_one_before() {
    let unit = unit(vec![view("todos", "one")]);
    put(&unit, ".polywright/panels/todos/transforms/a.js", "first");
    change(&unit, "todos", "one", ChangedBy::Agent);
    put(&unit, ".polywright/panels/todos/transforms/a.js", "second");
    put(&unit, ".polywright/panels/todos/transforms/b.js", "extra");
    change(&unit, "todos", "two", ChangedBy::Agent);
    unit.service.handle(Command::RestorePanelVersion {
        panel: "todos".to_string(),
        seq: 1,
    });
    let events = unit.events();
    let workspace = unit.rig.store.inner.load_workspace().unwrap();
    assert_eq!(workspace.views[0].doc["ui"]["text"], "one");
    let folder = root(&unit).join(".polywright/panels/todos/transforms");
    assert_eq!(
        std::fs::read_to_string(folder.join("a.js")).unwrap(),
        "first"
    );
    assert!(!folder.join("b.js").exists());
    let versions = panel_versions::list(root(&unit), "todos");
    assert_eq!(versions.len(), 4);
    assert_eq!(versions[0].by, ChangedBy::You);
    assert!(versions[0].summary.starts_with("Restored version 1, from "));
    assert!(events.iter().any(|e| matches!(e, Event::Workspace(_))));
    assert!(
        events
            .iter()
            .any(|e| matches!(e, Event::PanelVersions { versions, .. } if versions.len() == 4))
    );
    // And it can be undone the same way.
    let restored = unit
        .service
        .restore_panel("todos", 2, ChangedBy::Agent)
        .unwrap();
    assert_eq!(Some(restored.hash), unit.service.panel_hash("todos"));
    assert!(restored.dropped.is_empty());
    assert_eq!(
        std::fs::read_to_string(folder.join("b.js")).unwrap(),
        "extra"
    );
}

#[test]
fn a_panel_removed_since_comes_back_accepted() {
    let unit = unit(vec![view("todos", "one")]);
    change(&unit, "todos", "one", ChangedBy::Agent);
    unit.rig
        .store
        .inner
        .save_workspace(&WorkspaceManifest::default())
        .unwrap();
    unit.service
        .restore_panel("todos", 1, ChangedBy::You)
        .unwrap();
    let workspace = unit.rig.store.inner.load_workspace().unwrap();
    assert_eq!(workspace.views.len(), 1);
    assert!(workspace.views[0].accepted);
}

#[test]
fn a_restore_that_cannot_be_done_says_why() {
    let unit = unit(vec![view("todos", "one")]);
    change(&unit, "todos", "two", ChangedBy::Agent);
    let restore = |seq| unit.service.restore_panel("todos", seq, ChangedBy::You);
    assert_eq!(restore(7), Err(no_version("todos", 7)));
    let dir = panel_versions::versions_dir(root(&unit), "todos");
    std::fs::remove_file(dir.join("000001/panel.yaml")).unwrap();
    assert_eq!(restore(1), Err(no_version("todos", 1)));
    std::fs::write(dir.join("000001/panel.yaml"), "nope").unwrap();
    assert!(restore(1).unwrap_err().contains("is not a panel file"));
    std::fs::write(
        dir.join("000001/panel.yaml"),
        "{\"pipeui\": 1, \"id\": \"other\"}",
    )
    .unwrap();
    assert!(restore(1).unwrap_err().contains("is not a panel file"));
    unit.rig.store.fail.set("load_workspace");
    assert!(
        restore(2)
            .unwrap_err()
            .starts_with("Could not read the workspace")
    );
    unit.rig.store.fail.clear("load_workspace");
    unit.rig.store.fail.set("save_workspace");
    assert!(
        restore(2)
            .unwrap_err()
            .starts_with("Could not save the panel")
    );
    unit.rig.store.fail.clear("save_workspace");
    put(
        &unit,
        ".polywright/panels/todos/web",
        "a file where a folder goes",
    );
    let assets = dir.join("000002/assets/web");
    std::fs::create_dir_all(&assets).unwrap();
    std::fs::write(assets.join("a.html"), "a").unwrap();
    assert!(
        restore(2)
            .unwrap_err()
            .starts_with("Could not put the panel's assets back")
    );
    unit.service.handle(Command::RestorePanelVersion {
        panel: "todos".to_string(),
        seq: 7,
    });
    let events = unit.events();
    assert!(events.iter().any(|e| matches!(
        e,
        Event::Refused { subject: Subject::View(id), message }
            if id == "todos" && *message == no_version("todos", 7)
    )));
}

#[test]
fn a_task_s_changes_name_the_panels_they_touch() {
    let paths = [
        ".polywright/panels/todos.yaml",
        ".polywright/panels/todos/web/a.html",
        ".polywright/local/panels/notes.yaml",
        ".polywright/panels/Bad Id.json",
        "src/app.js",
    ];
    assert_eq!(touched_panels(paths), ["notes", "todos"]);
}

#[test]
fn a_panel_whose_workspace_cannot_be_read_has_no_state() {
    let unit = unit(vec![view("todos", "one")]);
    assert!(unit.service.panel_state("todos").is_some());
    unit.rig.store.fail.set("load_workspace");
    assert_eq!(unit.service.panel_state("todos"), None);
    assert_eq!(unit.service.panel_hash("todos"), None);
}

/// Frog Hero as the run-15 fixture's first version kept it: its sheet
/// beside the retired `ctl.sprite_frames`.
const RETIRED_PACK: &str = include_str!(
    "../../../polywright-testkit/fixtures/hop-run15/.polywright/local/panel-versions/frog-hero/000001/panel.yaml"
);

#[test]
fn a_version_naming_a_retired_pack_is_restored_without_it() {
    let doc: serde_json::Value = panel_spec::from_yaml(RETIRED_PACK).unwrap();
    let packs = |doc: &serde_json::Value| doc.to_string().matches("ctl.sprite_frames").count();
    assert_eq!(packs(&doc), 1);
    let mut old = view("frog-hero", "");
    old.doc = doc;
    let unit = unit(vec![old]);
    unit.service
        .keep_versions(&["frog-hero".to_string()], &ChangedBy::Agent, "");
    change(&unit, "frog-hero", "a later one", ChangedBy::Agent);

    let restored = unit
        .service
        .restore_panel("frog-hero", 1, ChangedBy::You)
        .unwrap();
    assert_eq!(restored.dropped, ["ctl.sprite_frames"]);
    let workspace = unit.rig.store.inner.load_workspace().unwrap();
    let doc = &workspace.views[0].doc;
    assert_eq!(packs(doc), 0);
    // Everything else it had stays: the other packs, the components.
    let text = doc.to_string();
    assert!(text.contains("ctl.transport") && text.contains("view.sprite_sheet"));
    let note = restored.note().unwrap();
    assert!(note.ends_with("ctl.sprite_frames"));
    let versions = panel_versions::list(root(&unit), "frog-hero");
    assert!(versions[0].summary.ends_with(&note));
    assert!(unit.events().iter().any(|event| matches!(
        event,
        Event::Notice { level: NoticeLevel::Warning, text } if text.contains(&note)
    )));
    // The agent is told too, and a panel with no retired pack says nothing.
    let said = unit
        .service
        .restore_panel_call(&polywright_backend::tools::RestorePanelArgs {
            id: "frog-hero".to_string(),
            version: 1,
        })
        .unwrap();
    assert!(said.contains("ctl.sprite_frames"));
    let objects = json!({"components": [
        {"controllers": [{"pack": "ctl.gone", "into": "x"}, {"pack": "ctl.navigate"}, 7]},
        {"slot": "no controllers"}
    ]});
    let mut doc = objects.clone();
    let dropped = drop_retired_packs(&mut doc, &Catalog::builtin());
    assert_eq!(dropped, ["ctl.gone"]);
    assert_eq!(
        doc["components"][0]["controllers"][0]["pack"],
        "ctl.navigate"
    );
    assert_eq!(doc["components"][0]["controllers"][1], 7);
    assert!(drop_retired_packs(&mut json!({}), &Catalog::builtin()).is_empty());
}
