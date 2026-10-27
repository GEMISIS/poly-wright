//! The files the starting setup made in a kind's folder, kept as items.

use polywright_context::testing::Seed;
use std::path::{Path, PathBuf};

use polywright_core::TaskId;
use polywright_core::landing::Lander;
use polywright_core::task::{TaskDisposition, TaskResult, TaskStatus};

use super::*;
use crate::tests::kinds::*;
use crate::tests::support::*;

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n frame";

/// The story's kinds, and kinds for a map kept as data, a page of scans
/// that holds many, and a ticket whose title is required.
const KINDS: [&str; 3] = [
    r#"
id = "level"
name = "Level"
[[parts]]
name = "data"
accepts = ["application/json"]
[layout]
folder = "levels"
"#,
    r#"
id = "page"
name = "Page"
[[parts]]
name = "scan"
accepts = ["image/*"]
many = true
[layout]
folder = "pages"
"#,
    r#"
id = "ticket"
name = "Ticket"
fields = { type = "object", required = ["title"], properties = { title = { type = "string" } } }
[[parts]]
name = "note"
accepts = ["text/*"]
[layout]
folder = "tickets"
"#,
];

fn task() -> TaskId {
    TaskId("task_1".to_string())
}

/// A rig with the story and the kinds above, and the task's workspace open
/// with the project's records, as a real workspace has them.
fn rig() -> (Unit, PathBuf) {
    let rig = Rig::new(Vec::new());
    with_story(&rig);
    for text in KINDS {
        let kind: polywright_core::kind::KindDef = toml::from_str(text).unwrap();
        rig.store.inner.save_kind(&kind).unwrap();
    }
    let workspace = rig.lander.open(&task()).unwrap();
    let store = FsStateStore::new(&workspace.dir);
    std::fs::create_dir_all(store.dir()).unwrap();
    let mut opening = rig
        .store
        .inner
        .load_item(&key("shot/opening"))
        .unwrap()
        .unwrap();
    opening.parts.push(part(
        "frame",
        "art/shots/opening-frame.png",
        "image/png",
        b"old",
    ));
    store.save_item(&opening).unwrap();
    rig.lander.set_changes(&task(), Vec::new());
    (rig.unit(), workspace.dir)
}

fn record(specialist: &str) -> TaskRecord {
    TaskRecord {
        id: task(),
        conversation: None,
        specialist: specialist.to_string(),
        title: "Set up".to_string(),
        instructions: "Set it up".to_string(),
        constraints: Vec::new(),
        workdir: PathBuf::new(),
        branch: None,
        base: None,
        created_at: Utc::now(),
        status: TaskStatus::Running { stage: None },
        run_id: None,
        result: None,
        disposition: TaskDisposition::Pending,
        sub_agents: 0,
        auto_approved: Vec::new(),
        landing: None,
        resolves: None,
        ambiguous: false,
    }
}

fn keep(unit: &Unit, specialist: &str, status: &TaskStatus) -> Vec<String> {
    let mut result = TaskResult::default();
    unit.service
        .keep_scaffold_items(&record(specialist), status, &mut result);
    result.notes
}

fn put(dir: &Path, path: &str, bytes: &[u8]) {
    let file = dir.join(path);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, bytes).unwrap();
}

fn saved(dir: &Path, text: &str) -> Option<ItemRecord> {
    FsStateStore::new(dir).load_item(&key(text)).unwrap()
}

#[test]
fn files_the_scaffold_made_in_a_kinds_folder_become_its_items() {
    let (unit, dir) = rig();
    put(&dir, "levels/level1.json", b"{\"tiles\": []}");
    put(&dir, "levels/more/level2.json", b"{\"tiles\": [1]}");
    put(&dir, "levels/notes.png", PNG);
    put(&dir, "levels/.hidden.json", b"{}");
    put(&dir, "elsewhere/level3.json", b"{}");
    assert_eq!(
        keep(&unit, SCAFFOLDER, &TaskStatus::Succeeded),
        Vec::<String>::new()
    );
    let first = saved(&dir, "level/level1").unwrap();
    assert_eq!(first.parts.len(), 1);
    assert_eq!(first.parts[0].slot, "data");
    assert_eq!(first.parts[0].path.as_str(), "levels/level1.json");
    assert_eq!(first.parts[0].blob.mime_type.as_str(), "application/json");
    let provenance = first.provenance.unwrap();
    assert_eq!(provenance.agent.as_deref(), Some(SCAFFOLDER));
    assert_eq!(provenance.task, Some(task()));
    assert_eq!(provenance.prompt.as_deref(), Some(STARTING_SETUP));
    assert!(first.created.is_some());
    assert!(saved(&dir, "level/level2").is_some(), "from a subfolder");
    // The picture no slot of a level takes, the hidden file and a file
    // outside the folder are not items.
    let all = FsStateStore::new(&dir).load_all_items().unwrap();
    let levels: Vec<String> = all
        .iter()
        .filter(|item| item.kind.as_str() == "level")
        .map(|item| item.id.0.clone())
        .collect();
    assert_eq!(levels, ["level1", "level2"]);
    // The project's own items, and the files they already hold, are left.
    assert!(saved(&dir, "shot/opening").is_some());
}

#[test]
fn a_file_an_item_already_holds_is_not_made_an_item_again() {
    let (unit, dir) = rig();
    put(&dir, "art/shots/opening-frame.png", PNG);
    keep(&unit, SCAFFOLDER, &TaskStatus::Succeeded);
    let shots: Vec<ItemRecord> = FsStateStore::new(&dir).load_items(&kind("shot")).unwrap();
    assert_eq!(shots.len(), 1, "only the opening");
}

#[test]
fn a_slot_suffix_is_dropped_from_the_id_and_a_taken_id_is_numbered() {
    let (unit, dir) = rig();
    put(&dir, "art/shots/dock-frame.png", PNG);
    put(&dir, "art/shots/dock.png", PNG);
    put(&dir, "art/shots/dock.jpg", PNG);
    keep(&unit, SCAFFOLDER, &TaskStatus::Succeeded);
    for id in ["dock", "dock-2", "dock-3"] {
        let item = saved(&dir, &format!("shot/{id}")).expect(id);
        assert_eq!(item.parts.len(), 1, "{id}");
    }
}

#[test]
fn a_slot_that_holds_many_gathers_files_of_one_name_in_one_item() {
    let (unit, dir) = rig();
    put(&dir, "pages/p1.png", PNG);
    put(&dir, "pages/p1.jpg", b"\xff\xd8\xff jpeg");
    put(&dir, "pages/p2.png", PNG);
    keep(&unit, SCAFFOLDER, &TaskStatus::Succeeded);
    let one = saved(&dir, "page/p1").unwrap();
    assert_eq!(one.parts.len(), 2);
    assert_eq!(saved(&dir, "page/p2").unwrap().parts.len(), 1);
}

#[test]
fn only_a_scaffolder_that_succeeded_in_a_workspace_makes_items() {
    let (unit, dir) = rig();
    put(&dir, "levels/level1.json", b"{}");
    keep(&unit, "coder", &TaskStatus::Succeeded);
    keep(
        &unit,
        SCAFFOLDER,
        &TaskStatus::Failed {
            message: "no".to_string(),
        },
    );
    assert!(saved(&dir, "level/level1").is_none());
    // No workspace for the task.
    let mut result = TaskResult::default();
    let mut other = record(SCAFFOLDER);
    other.id = TaskId("other".to_string());
    unit.service
        .keep_scaffold_items(&other, &TaskStatus::Succeeded, &mut result);
    assert!(result.notes.is_empty());
    assert!(saved(&dir, "level/level1").is_none());
}

#[test]
fn an_item_that_breaks_its_kind_or_cannot_be_written_says_so() {
    let (unit, dir) = rig();
    put(&dir, "tickets/t1.md", b"# todo");
    let notes = keep(&unit, SCAFFOLDER, &TaskStatus::Succeeded);
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert!(
        notes[0].starts_with("ticket/t1 wasn't recorded as an item"),
        "{notes:?}"
    );
    assert!(saved(&dir, "ticket/t1").is_none());
    // Its record can't be written.
    put(&dir, "levels/level1.json", b"{}");
    std::fs::remove_dir_all(dir.join("tickets")).unwrap();
    std::fs::write(dir.join(".polywright/items/level"), b"a file").unwrap();
    let notes = keep(&unit, SCAFFOLDER, &TaskStatus::Succeeded);
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert!(
        notes[0].starts_with("PolyWright couldn't record level/level1"),
        "{notes:?}"
    );
}

#[test]
fn items_and_kinds_that_cannot_be_read_are_a_note() {
    let (unit, dir) = rig();
    put(&dir, "levels/level1.json", b"{}");
    // The items can't be listed.
    std::fs::remove_dir_all(dir.join(".polywright/items")).unwrap();
    std::fs::write(dir.join(".polywright/items"), b"a file").unwrap();
    let notes = keep(&unit, SCAFFOLDER, &TaskStatus::Succeeded);
    assert!(
        notes[0].starts_with("PolyWright couldn't read the items"),
        "{notes:?}"
    );
    // The project's kinds can't be read.
    unit.rig.store.fail.set("load_kinds");
    let notes = keep(&unit, SCAFFOLDER, &TaskStatus::Succeeded);
    assert!(
        notes[0].starts_with("PolyWright couldn't read this project's kinds"),
        "{notes:?}"
    );
}

#[test]
fn a_file_that_cannot_be_a_project_path_or_read_is_left_alone() {
    use std::os::unix::fs::PermissionsExt;
    let (unit, dir) = rig();
    put(&dir, "levels/a\\b.json", b"{}");
    put(&dir, "levels/locked.json", b"{}");
    std::fs::set_permissions(
        dir.join("levels/locked.json"),
        std::fs::Permissions::from_mode(0o000),
    )
    .unwrap();
    // A link to a file is not looked at either.
    std::os::unix::fs::symlink(dir.join("levels/a\\b.json"), dir.join("levels/link.json")).unwrap();
    put(&dir, "levels/ok.json", b"{}");
    keep(&unit, SCAFFOLDER, &TaskStatus::Succeeded);
    let levels = FsStateStore::new(&dir).load_items(&kind("level")).unwrap();
    let ids: Vec<&str> = levels.iter().map(|item| item.id.0.as_str()).collect();
    assert_eq!(ids, ["ok"]);
}

#[test]
fn only_so_many_files_and_so_deep_are_looked_at() {
    let mut found = Vec::new();
    let dir = tempfile::tempdir().unwrap();
    let deep = "d/".repeat(MAX_DEPTH + 2);
    put(dir.path(), &format!("f/{deep}x.json"), b"{}");
    list(dir.path(), "f", 0, &mut found);
    assert!(found.is_empty(), "{found:?}");
    for n in 0..MAX_FILES + 5 {
        put(dir.path(), &format!("g/{n}.json"), b"{}");
    }
    let mut found = Vec::new();
    list(dir.path(), "g", 0, &mut found);
    assert_eq!(found.len(), MAX_FILES);
}
