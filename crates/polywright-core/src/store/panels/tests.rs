use serde_json::json;

use super::*;
use crate::manifest::ProjectManifest;
use crate::panel::PanelFile;
use crate::store::{FsStateStore, StateStore, WORKSPACE_FILE};
use crate::workspace::ViewSpec;
use polywright_testkit::TempProject;

fn panel(id: &str) -> PanelFile {
    PanelFile {
        id: id.to_string(),
        title: format!("Panel {id}"),
        description: String::new(),
        doc: json!({
            "pipeui": 1, "id": id, "title": format!("Panel {id}"), "description": "",
            "ui": {"kind": "text", "text": id},
        }),
    }
}

fn view(id: &str, storage: PanelStorage, accepted: bool) -> ViewSpec {
    ViewSpec::from_panel(panel(id), storage, accepted)
}

fn initialized() -> (TempProject, FsStateStore) {
    let temp = TempProject::new();
    let store = FsStateStore::new(temp.path());
    store.init(&ProjectManifest::named("demo")).unwrap();
    (temp, store)
}

fn variant(error: &StoreError) -> &'static str {
    match error {
        StoreError::NotInitialized => "NotInitialized",
        StoreError::Io { .. } => "Io",
        StoreError::Invalid { .. } => "Invalid",
    }
}

fn gitignore(store: &FsStateStore) -> String {
    std::fs::read_to_string(store.dir().join(GITIGNORE_FILE)).unwrap()
}

#[test]
fn panels_are_files_and_the_workspace_file_keeps_their_order() {
    let (temp, store) = initialized();
    let workspace = WorkspaceManifest {
        views: vec![
            view("roadmap", PanelStorage::Committed, false),
            view("arch", PanelStorage::Local, true),
        ],
    };
    store.save_workspace(&workspace).unwrap();
    assert_eq!(store.load_workspace().unwrap(), workspace);
    let root = temp.path();
    assert_eq!(
        std::fs::read_to_string(panel::panel_path(root, PanelStorage::Committed, "roadmap"))
            .unwrap(),
        panel::to_json(&panel("roadmap"))
    );
    assert!(panel::panel_path(root, PanelStorage::Local, "arch").is_file());
    assert_eq!(
        std::fs::read_to_string(store.dir().join(WORKSPACE_FILE)).unwrap(),
        "[[panels]]\nid = \"roadmap\"\naccepted = false\n\n[[panels]]\nid = \"arch\"\naccepted = true\n"
    );
    assert_eq!(gitignore(&store), GITIGNORE);
}

#[test]
fn a_panel_from_before_pipeui_is_passed_over_and_kept() {
    let (temp, store) = initialized();
    let old = panel::panel_path(temp.path(), PanelStorage::Committed, "old");
    std::fs::create_dir_all(old.parent().unwrap()).unwrap();
    let text = r#"{"id": "old", "title": "Old", "a2ui": {"components": []}}"#;
    std::fs::write(&old, text).unwrap();
    let path = store.dir().join(WORKSPACE_FILE);
    std::fs::write(&path, "[[panels]]\nid = \"old\"\naccepted = true\n").unwrap();
    assert_eq!(
        store.load_workspace().unwrap(),
        WorkspaceManifest::default()
    );
    let workspace = WorkspaceManifest {
        views: vec![view("new", PanelStorage::Committed, true)],
    };
    store.save_workspace(&workspace).unwrap();
    assert_eq!(store.load_workspace().unwrap(), workspace);
    assert_eq!(
        std::fs::read_to_string(&old).unwrap(),
        text,
        "never removed"
    );
}

#[test]
fn a_panel_file_with_no_entry_joins_the_list_accepted() {
    let (temp, store) = initialized();
    panel::write_panel(temp.path(), PanelStorage::Committed, &panel("new")).unwrap();
    assert_eq!(
        store.load_workspace().unwrap().views,
        [view("new", PanelStorage::Committed, true)]
    );
}

#[test]
fn a_panel_file_that_cannot_be_read_comes_back_named() {
    let (temp, _store) = initialized();
    let root = temp.path();
    let committed = panel::panels_dir(root, PanelStorage::Committed);
    std::fs::create_dir_all(committed.join("folder.json")).unwrap();
    std::fs::write(committed.join("broken.json"), "{").unwrap();
    std::fs::write(committed.join("notes.txt"), "x").unwrap();
    panel::write_panel(root, PanelStorage::Local, &panel("wrong")).unwrap();
    let local = panel::panels_dir(root, PanelStorage::Local);
    std::fs::rename(local.join("wrong.json"), local.join("other.json")).unwrap();
    let found = found(root).unwrap();
    let names: Vec<(&str, PanelStorage)> = found
        .iter()
        .map(|(name, storage, _)| (name.as_str(), *storage))
        .collect();
    assert_eq!(
        names,
        [
            ("broken", PanelStorage::Committed),
            ("folder", PanelStorage::Committed),
            ("other", PanelStorage::Local),
        ]
    );
    assert!(matches!(&found[0].2, Err(PanelError::Format(_))));
    assert!(matches!(&found[1].2, Err(PanelError::Read { .. })));
    assert_eq!(
        found[2].2,
        Err(PanelError::Mismatch {
            file: "other".to_string(),
            id: "wrong".to_string(),
        })
    );
}

#[test]
fn a_broken_panel_file_is_never_rewritten() {
    let (temp, store) = initialized();
    let path = panel::panel_path(temp.path(), PanelStorage::Committed, "broken");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, "{").unwrap();
    let workspace = store.load_workspace().unwrap();
    assert!(workspace.views[0].error.is_some());
    store.save_workspace(&workspace).unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "{");
}

#[test]
fn removed_and_moved_panels_leave_no_file_behind() {
    let (temp, store) = initialized();
    let root = temp.path();
    let both = WorkspaceManifest {
        views: vec![
            view("a", PanelStorage::Committed, true),
            view("b", PanelStorage::Committed, true),
        ],
    };
    store.save_workspace(&both).unwrap();
    let moved = WorkspaceManifest {
        views: vec![view("a", PanelStorage::Local, true)],
    };
    store.save_workspace(&moved).unwrap();
    assert!(!panel::panel_path(root, PanelStorage::Committed, "a").exists());
    assert!(!panel::panel_path(root, PanelStorage::Committed, "b").exists());
    assert!(panel::panel_path(root, PanelStorage::Local, "a").is_file());
    assert_eq!(store.load_workspace().unwrap(), moved);
}

#[test]
fn an_unchanged_panel_file_is_not_written_again() {
    let (temp, store) = initialized();
    let workspace = WorkspaceManifest {
        views: vec![view("a", PanelStorage::Committed, true)],
    };
    store.save_workspace(&workspace).unwrap();
    let path = panel::panel_path(temp.path(), PanelStorage::Committed, "a");
    let old = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000);
    std::fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(old)
        .unwrap();
    store.save_workspace(&workspace).unwrap();
    assert_eq!(std::fs::metadata(&path).unwrap().modified().unwrap(), old);
}

#[test]
fn panel_files_that_cannot_be_listed_written_or_removed_fail_the_save() {
    let (temp, store) = initialized();
    let root = temp.path();
    let one = WorkspaceManifest {
        views: vec![view("a", PanelStorage::Committed, true)],
    };
    // The local panels folder is a file: it cannot be listed.
    std::fs::create_dir_all(store.dir().join("local")).unwrap();
    std::fs::write(panel::panels_dir(root, PanelStorage::Local), "").unwrap();
    assert_eq!(variant(&store.save_workspace(&one).unwrap_err()), "Io");
    assert_eq!(variant(&store.load_workspace().unwrap_err()), "Io");
    std::fs::remove_file(panel::panels_dir(root, PanelStorage::Local)).unwrap();
    // A folder where the panel's file goes cannot be replaced by it.
    let file = panel::panel_path(root, PanelStorage::Committed, "a");
    std::fs::remove_file(&file).unwrap();
    std::fs::create_dir_all(&file).unwrap();
    assert_eq!(variant(&store.save_workspace(&one).unwrap_err()), "Io");
    // Nor removed as a panel the workspace no longer has.
    let none = WorkspaceManifest::default();
    assert_eq!(variant(&store.save_workspace(&none).unwrap_err()), "Io");
}

#[test]
fn the_ignore_file_gains_local_once() {
    let (_temp, store) = initialized();
    let dir = store.dir();
    let path = dir.join(GITIGNORE_FILE);
    for (before, after) in [
        (
            "conversations/\ntasks/\nworktrees/\n",
            "conversations/\ntasks/\nworktrees/\nlocal/\n",
        ),
        ("tasks/", "tasks/\nlocal/\n"),
        ("", "local/\n"),
        ("mine\n/local\n", "mine\n/local\n"),
    ] {
        std::fs::write(&path, before).unwrap();
        ignore_local(&dir).unwrap();
        ignore_local(&dir).unwrap();
        assert_eq!(gitignore(&store), after, "{before:?}");
    }
    std::fs::remove_file(&path).unwrap();
    ignore_local(&dir).unwrap();
    assert_eq!(gitignore(&store), GITIGNORE);
    std::fs::remove_file(&path).unwrap();
    std::fs::create_dir_all(&path).unwrap();
    assert_eq!(variant(&ignore_local(&dir).unwrap_err()), "Io");
    assert_eq!(
        variant(
            &store
                .save_workspace(&WorkspaceManifest::default())
                .unwrap_err()
        ),
        "Io"
    );
}

#[test]
fn local_is_ignored_however_it_is_written() {
    for text in ["local/", "local", "/local/", " /local \n"] {
        assert!(ignores_local(text), "{text:?}");
    }
    for text in ["", "locals/", "# local/", "x/local/"] {
        assert!(!ignores_local(text), "{text:?}");
    }
}
