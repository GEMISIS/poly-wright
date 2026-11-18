//! A file a task wrote at an item's layout path becomes its part.

use polywright_context::testing::Seed;
use std::path::{Path, PathBuf};

use polywright_core::item::ItemRecord;
use polywright_core::kind::KindDef;
use polywright_core::landing::Lander;
use polywright_core::task::{TaskDisposition, TaskStatus};
use polywright_core::{ItemId, TaskId};

use super::*;
use crate::tests::kinds::{key, kind, part};
use crate::tests::support::*;

const LEVEL: &str = r#"
id = "level"
name = "Level"
[[parts]]
name = "map"
accepts = ["application/json"]
[[parts]]
name = "shots"
accepts = ["image/*"]
many = true
[layout]
folder = "art/levels"
file = "{id}-{slot}.{ext}"
"#;

const MAP: &[u8] = br#"{"width": 40, "height": 12}"#;

#[test]
fn a_values_file_and_marked_constants_the_code_wrote_bind_the_items_values() {
    let (unit, dir) = rig(Some("art/levels/frozen-spring-map.json"));
    write(
        &unit,
        &dir,
        &[
            ("data/level/frozen-spring.json", br#"{"gravity": 9}"#),
            (
                "scripts/level.gd",
                b"const GRAVITY := 9.8 # polywright: level/frozen-spring.gravity\n\
                  const WIND := 1 # polywright: level/frozen-spring.wind\n\
                  const WIND = 2 # polywright: level/other.wind\n",
            ),
            // PolyWright's own folder and a values file that isn't an
            // object: left alone.
            (
                ".polywright/x.gd",
                b"const X = 1 # polywright: level/frozen-spring.x\n",
            ),
            ("data/level/not-it.json", b"[1]"),
        ],
    );
    assert_eq!(keep(&unit, TaskStatus::Succeeded), Vec::<String>::new());
    let item = level(&dir);
    let parts: Vec<(&str, &str)> = item
        .parts
        .iter()
        .map(|part| (part.slot.as_str(), part.path.as_str()))
        .collect();
    assert_eq!(
        parts,
        [
            ("map", "art/levels/frozen-spring-map.json"),
            ("values", "data/level/frozen-spring.json")
        ]
    );
    let constants: Vec<(&str, &str, &str)> = item
        .constants
        .iter()
        .map(|b| (b.field.as_str(), b.path.as_str(), b.name.as_str()))
        .collect();
    assert_eq!(
        constants,
        [
            ("gravity", "scripts/level.gd", "GRAVITY"),
            ("wind", "scripts/level.gd", "WIND")
        ]
    );
    // Again: bound already, so nothing changes.
    assert_eq!(keep(&unit, TaskStatus::Succeeded), Vec::<String>::new());
    assert_eq!(level(&dir).constants.len(), 2);
}

#[test]
fn a_map_the_task_wrote_that_copies_its_level_s_field_is_said() {
    // Live run 10's level map held `flies_count: 5`, its level's `flies`.
    let (unit, dir) = rig(None);
    let store = FsStateStore::new(&dir);
    let mut item = level(&dir);
    item.fields.insert("flies".to_owned(), serde_json::json!(5));
    store.save_item(&item).unwrap();
    write(
        &unit,
        &dir,
        &[(
            "art/levels/frozen-spring-map.json",
            br#"{"tiles": [[0]], "flies_count": 5}"#,
        )],
    );
    let notes = keep(&unit, TaskStatus::Succeeded);
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert!(
        notes[0].starts_with(
            "art/levels/frozen-spring-map.json holds `flies_count: 5`, a copy of \
             level/frozen-spring's `flies`"
        ),
        "{notes:?}"
    );
}

pub(crate) fn task() -> TaskId {
    TaskId("task_1".to_string())
}

/// A rig whose project has the level kind, and the task's workspace with
/// the `frozen-spring` level in it, its map `map` when given.
pub(crate) fn rig(map: Option<&str>) -> (Unit, PathBuf) {
    let rig = Rig::new(Vec::new());
    let level: KindDef = toml::from_str(LEVEL).unwrap();
    rig.store.inner.save_kind(&level).unwrap();
    let workspace = rig.lander.open(&task()).unwrap();
    let store = FsStateStore::new(&workspace.dir);
    std::fs::create_dir_all(store.dir()).unwrap();
    let mut item = ItemRecord::new(kind("level"), ItemId("frozen-spring".to_string()));
    if let Some(path) = map {
        item.parts
            .push(part("map", path, "application/json", b"{}"));
    }
    store.save_item(&item).unwrap();
    (rig.unit(), workspace.dir)
}

pub(crate) fn write(unit: &Unit, dir: &Path, files: &[(&str, &[u8])]) {
    let mut changes = Vec::new();
    for (path, bytes) in files {
        let at = dir.join(path);
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::fs::write(at, bytes).unwrap();
        changes.push(FileChange::Added(path.to_string()));
    }
    changes.push(FileChange::Deleted("old.txt".to_string()));
    unit.rig.lander.set_changes(&task(), changes);
}

pub(crate) fn record() -> TaskRecord {
    TaskRecord {
        id: task(),
        conversation: None,
        specialist: "coder".to_string(),
        title: "Load the level".to_string(),
        instructions: "Load the level".to_string(),
        constraints: Vec::new(),
        workdir: PathBuf::new(),
        branch: None,
        base: None,
        created_at: Timestamp::now(),
        status: TaskStatus::Running { stage: None },
        run_id: None,
        result: None,
        disposition: TaskDisposition::Pending,
        sub_agents: 0,
        auto_approved: Vec::new(),
        landing: None,
        resolves: None,
        ambiguous: false,
        runs_as: None,
        inputs: Default::default(),
        refused: Default::default(),
        never_launched: false,
    }
}

pub(crate) fn keep(unit: &Unit, status: TaskStatus) -> Vec<String> {
    let mut result = TaskResult::default();
    unit.service
        .keep_laid_out_files(&record(), &status, &mut result);
    result.notes
}

fn level(dir: &Path) -> ItemRecord {
    made(dir)
        .load_item(&key("level/frozen-spring"))
        .unwrap()
        .unwrap()
}

#[test]
fn a_map_written_where_the_level_keeps_it_becomes_its_map() {
    let (unit, dir) = rig(Some("art/levels/old-map.json"));
    write(
        &unit,
        &dir,
        &[
            ("art/levels/frozen-spring-map.json", MAP),
            // Elsewhere, of a type the slot doesn't take, or with no
            // extension: left alone.
            ("assets/level/frozen-spring/map.json", MAP),
            ("art/levels/frozen-spring-map.png", b"\x89PNG\r\n\x1a\n"),
            ("art/levels/README", b"notes"),
        ],
    );
    assert_eq!(keep(&unit, TaskStatus::Succeeded), Vec::<String>::new());
    let item = level(&dir);
    let parts: Vec<(&str, &str)> = item
        .parts
        .iter()
        .map(|part| (part.slot.as_str(), part.path.as_str()))
        .collect();
    assert_eq!(parts, [("map", "art/levels/frozen-spring-map.json")]);
    assert!(item.updated.is_some());
    // Again: it holds it already, so nothing changes.
    assert_eq!(keep(&unit, TaskStatus::Succeeded), Vec::<String>::new());
    assert_eq!(level(&dir).parts.len(), 1);
}

#[test]
fn a_slot_that_keeps_many_gains_the_file_beside_the_rest() {
    let (unit, dir) = rig(None);
    write(
        &unit,
        &dir,
        &[("art/levels/frozen-spring-shots.png", b"\x89PNG\r\n\x1a\n")],
    );
    keep(&unit, TaskStatus::Succeeded);
    assert_eq!(level(&dir).parts[0].slot, "shots");
}

#[test]
fn nothing_is_attached_for_a_task_that_failed_wrote_nothing_or_can_t_be_read() {
    let (unit, dir) = rig(None);
    write(&unit, &dir, &[("art/levels/frozen-spring-map.json", MAP)]);
    let failed = TaskStatus::Failed {
        message: "no".to_string(),
    };
    assert_eq!(keep(&unit, failed), Vec::<String>::new());
    assert!(level(&dir).parts.is_empty());
    unit.rig.lander.set_changes(&task(), Vec::new());
    assert_eq!(keep(&unit, TaskStatus::Succeeded), Vec::<String>::new());
    assert!(level(&dir).parts.is_empty());
    // Kinds that can't be read are said.
    write(&unit, &dir, &[("art/levels/frozen-spring-map.json", MAP)]);
    unit.rig.store.fail.set("load_kinds");
    assert_eq!(keep(&unit, TaskStatus::Succeeded).len(), 1);
    assert!(level(&dir).parts.is_empty());
}

#[test]
fn the_projects_record_is_the_base_and_what_cant_be_staged_is_said() {
    let (unit, dir) = rig(None);
    // The project's model has the level too: the map is laid over it.
    let mut level = made(&dir)
        .load_item(&key("level/frozen-spring"))
        .unwrap()
        .unwrap();
    level
        .fields
        .insert("name".to_string(), serde_json::json!("Frozen"));
    unit.rig.store.inner.save_item(&level).unwrap();
    write(&unit, &dir, &[("art/levels/frozen-spring-map.json", MAP)]);
    assert_eq!(keep(&unit, TaskStatus::Succeeded), Vec::<String>::new());
    assert_eq!(self::level(&dir).fields["name"], "Frozen");
    // Staged changes that can't be read.
    let staged = polywright_context::stage::staged_dir(&unit.service.project.root).join("task_1");
    std::fs::remove_dir_all(&staged).unwrap();
    std::fs::create_dir_all(staged.join("proposals.jsonl")).unwrap();
    let notes = keep(&unit, TaskStatus::Succeeded);
    assert!(
        notes[0].starts_with("PolyWright couldn't read the items"),
        "{notes:?}"
    );
    // Or written.
    block_staged(&unit, "task_1");
    let notes = keep(&unit, TaskStatus::Succeeded);
    assert!(
        notes[0].starts_with("PolyWright couldn't record level/frozen-spring"),
        "{notes:?}"
    );
}

#[test]
fn only_the_runs_own_items_in_its_scope_take_a_file() {
    let (unit, dir) = rig(None);
    // A level only the project has, made after the run's copy: not the
    // run's.
    let later = ItemRecord::new(kind("level"), ItemId("later".to_string()));
    unit.rig.store.inner.save_item(&later).unwrap();
    write(
        &unit,
        &dir,
        &[
            ("art/levels/later-map.json", MAP),
            ("art/levels/frozen-spring-map.json", MAP),
        ],
    );
    let staged = StagedRun::new(&unit.service.project.root, "task_1");
    // A desk that may change nothing: nothing is attached.
    let mut desk = polywright_context::stage::RunDesk {
        run: "task_1".to_owned(),
        ..Default::default()
    };
    staged.write_desk(&desk).unwrap();
    keep(&unit, TaskStatus::Succeeded);
    assert!(staged.records().unwrap().is_empty());
    // One that may change the level: its map, and only its.
    desk.scope
        .mutate_items
        .insert("level/frozen-spring".to_owned());
    staged.write_desk(&desk).unwrap();
    keep(&unit, TaskStatus::Succeeded);
    let keys: Vec<String> = staged
        .records()
        .unwrap()
        .iter()
        .map(|record| record.key().to_string())
        .collect();
    assert_eq!(keys, ["level/frozen-spring"]);
    // By kind, or as one it may make (the project has none yet).
    for scope in [
        polywright_context::RunScope {
            mutate_kinds: ["level".to_owned()].into(),
            ..Default::default()
        },
        polywright_context::RunScope {
            create_kinds: ["level".to_owned()].into(),
            ..Default::default()
        },
    ] {
        staged.clear().unwrap();
        desk.scope = scope;
        staged.write_desk(&desk).unwrap();
        keep(&unit, TaskStatus::Succeeded);
        assert_eq!(staged.records().unwrap().len(), 1);
    }
    // One it may make, but the project has it: not its to make.
    let made = made(&dir).load_item(&key("level/frozen-spring")).unwrap();
    unit.rig.store.inner.save_item(&made.unwrap()).unwrap();
    staged.clear().unwrap();
    staged.write_desk(&desk).unwrap();
    keep(&unit, TaskStatus::Succeeded);
    assert!(staged.records().unwrap().is_empty());
}

#[test]
fn an_item_of_an_unknown_kind_or_a_file_that_is_gone_is_passed_over() {
    let (unit, dir) = rig(None);
    // An item whose kind the project doesn't have, or keeps no files of.
    let store = FsStateStore::new(&dir);
    let ghost = ItemRecord::new(kind("ghost"), ItemId("boo".to_string()));
    store.save_item(&ghost).unwrap();
    let note: KindDef = toml::from_str("id = \"note\"\nname = \"Note\"\n").unwrap();
    unit.rig.store.inner.save_kind(&note).unwrap();
    let loose = ItemRecord::new(kind("note"), ItemId("loose".to_string()));
    store.save_item(&loose).unwrap();
    // The task says it wrote the map, but the file isn't there.
    unit.rig.lander.set_changes(
        &task(),
        vec![FileChange::Added(
            "art/levels/frozen-spring-map.json".to_string(),
        )],
    );
    assert_eq!(keep(&unit, TaskStatus::Succeeded), Vec::<String>::new());
    assert!(level(&dir).parts.is_empty());
}

#[test]
fn a_file_named_clearly_for_an_empty_slot_is_attached_when_only_it_is() {
    let (unit, dir) = rig(None);
    write(
        &unit,
        &dir,
        &[
            // Named for the level's map, away from its layout path.
            ("data/Frozen-Spring-Map.json", MAP),
            // Two files for its shots: neither is clearly the one.
            ("shots/frozen-spring-shots-1.png", b"\x89PNG\r\n\x1a\n"),
            ("shots/frozen-spring-shots-2.png", b"\x89PNG\r\n\x1a\n"),
        ],
    );
    assert_eq!(keep(&unit, TaskStatus::Succeeded), Vec::<String>::new());
    let parts: Vec<(String, String)> = level(&dir)
        .parts
        .iter()
        .map(|part| (part.slot.clone(), part.path.to_string()))
        .collect();
    assert_eq!(
        parts,
        [("map".to_string(), "data/Frozen-Spring-Map.json".to_string())]
    );
}

#[test]
fn a_loose_name_never_fills_a_slot_that_holds_a_file_or_names_two() {
    let (catalog, _) = KindCatalog::with_project(vec![toml::from_str::<KindDef>(LEVEL).unwrap()]);
    let mut spring = ItemRecord::new(kind("level"), ItemId("spring".to_string()));
    let frozen = ItemRecord::new(kind("level"), ItemId("frozen-spring".to_string()));
    let written = ["data/frozen-spring-map.json".to_string()];
    // `spring` is in `frozen-spring` too: the name names both maps.
    let both = loose_matches(&catalog, &[spring.clone(), frozen.clone()], &written);
    assert!(both.is_empty(), "{both:?}");
    // With spring's map held, the name is frozen-spring's alone.
    spring
        .parts
        .push(part("map", "art/x.json", "application/json", b"{}"));
    let one = loose_matches(&catalog, &[spring, frozen], &written);
    assert_eq!(one.len(), 1);
}
