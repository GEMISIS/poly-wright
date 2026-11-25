//! A coder's read sites are checked against its code, and kept when it
//! lands.

use std::path::{Path, PathBuf};

use polywright_context::bound::VALUES_SLOT;
use polywright_context::bound::reads::CodeReads;
use polywright_context::testing::Seed;
use polywright_core::TaskId;
use polywright_core::clock::Timestamp;
use polywright_core::item::PartRef;
use polywright_core::report::CodeReport;
use polywright_core::store::StateStore;
use polywright_core::task::TaskDisposition;
use serde_json::json;

use super::*;
use crate::live_view::CODER;
use crate::tests::support::*;

/// The frog's read site of `field` at `path:line`.
fn site(field: &str, path: &str, line: usize) -> ReadSite {
    ReadSite {
        item: "character/frog".to_owned(),
        field: field.to_owned(),
        path: ProjectPath::new(path).unwrap(),
        line,
    }
}

/// The frog, its values file at `data/frog.json`.
fn frog() -> ItemRecord {
    let mut frog = ItemRecord::new(
        polywright_core::kind::KindId::new("character").unwrap(),
        polywright_core::ItemId("frog".into()),
    );
    frog.parts.push(PartRef::detect(
        VALUES_SLOT,
        ProjectPath::new("data/frog.json").unwrap(),
        b"{}".to_vec(),
        &leviath_core::mime::MimeRegistry::builtin(),
    ));
    frog
}

/// A project at `root` whose code loads the frog's values file and reads
/// its `speed` on line 2, and whose values file also holds `lives` and a
/// `name`.
fn code_at(root: &Path) -> Vec<(String, String)> {
    std::fs::create_dir_all(root.join("data")).unwrap();
    std::fs::write(
        root.join("data/frog.json"),
        "{\"speed\": 1, \"lives\": 3, \"name\": \"Frog\"}",
    )
    .unwrap();
    std::fs::write(
        root.join("frog.src"),
        "var d = load(\"data/frog.json\")\nspeed = d[\"speed\"]\n",
    )
    .unwrap();
    crate::tuning::code_texts(root)
}

#[test]
fn a_values_file_is_loaded_by_its_path_or_its_folder() {
    let texts = vec![("a.src".to_owned(), "load(\"data/\" + id)".to_owned())];
    assert!(loaded(&texts, "data/frog.json"));
    assert!(!loaded(&texts, "levels/one.json"));
    assert!(!loaded(&texts, "frog.json"));
    let named = vec![("a.src".to_owned(), "load('frog.json')".to_owned())];
    assert!(loaded(&named, "frog.json"));
}

/// A finished coder's task.
fn record(result: Option<TaskResult>) -> TaskRecord {
    TaskRecord {
        id: TaskId("task_c".to_string()),
        conversation: None,
        specialist: CODER.to_string(),
        title: "Read the frog's speed".to_string(),
        instructions: String::new(),
        constraints: Vec::new(),
        workdir: PathBuf::new(),
        branch: None,
        base: None,
        created_at: Timestamp::now(),
        status: TaskStatus::Succeeded,
        run_id: None,
        result,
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

/// The coder's result, its report declaring `bindings`.
fn coded(bindings: serde_json::Value) -> TaskResult {
    let step = || json!({"outcome": "passed", "command": "make", "detail": ""});
    let answer = json!({
        "outcome": "Reads it.", "files": [],
        "verified": {"build": step(), "tests": step(), "run": step(), "exercise": step()},
        "beyond_focus": [], "blocked": [], "caveats": [], "bindings": bindings,
    });
    let report = CodeReport::parse(&answer.to_string()).unwrap();
    TaskResult {
        report: Some(TaskReport::Code(Box::new(report))),
        ..TaskResult::default()
    }
}

#[test]
fn a_task_keeps_only_the_read_sites_that_read_and_they_join_the_manifest_when_it_lands() {
    let rig = Rig::new(Vec::new());
    code_at(&rig.project.root);
    rig.store.inner.save_item(&frog()).unwrap();
    let store = rig.store.clone();
    let unit = rig.unit();
    let mut result = coded(json!([
        {"item": "character/frog", "field": "speed", "path": "frog.src", "line": 7},
        {"item": "character/frog", "field": "lives", "path": "frog.src", "line": 2},
        {"item": "character/toad", "field": "speed", "path": "frog.src", "line": 2},
    ]));
    unit.service
        .keep_code_files(&record(None), &TaskStatus::Succeeded, &mut result);
    let Some(TaskReport::Code(report)) = &result.report else {
        panic!("{:?}", result.report)
    };
    // Its line found again where it moved.
    assert_eq!(report.bindings, [site("speed", "frog.src", 2)]);
    assert_eq!(result.notes.len(), 2, "{:?}", result.notes);
    assert!(result.notes[0].starts_with("character/frog's lives is declared read at frog.src:2"));
    assert!(result.notes[1].contains("there is no item character/toad"));
    // Landed, it is the project's.
    let landed = record(Some(result.clone()));
    store.fail.set("save_reads");
    unit.service.keep_reads(&landed);
    assert_eq!(store.inner.load_reads().unwrap(), CodeReads::default());
    store.fail.clear("save_reads");
    unit.service.keep_reads(&landed);
    assert_eq!(
        store.inner.load_reads().unwrap().reads,
        [site("speed", "frog.src", 2)]
    );
    // Nothing to check or keep without a code report or its bindings.
    let mut none = coded(json!([]));
    unit.service
        .keep_code_files(&record(None), &TaskStatus::Succeeded, &mut none);
    assert!(none.notes.is_empty());
    let mut plain = TaskResult::default();
    unit.service
        .keep_code_files(&record(None), &TaskStatus::Succeeded, &mut plain);
    unit.service.keep_reads(&record(Some(none)));
    unit.service.keep_reads(&record(None));
    assert_eq!(store.inner.load_reads().unwrap().reads.len(), 1);
}
