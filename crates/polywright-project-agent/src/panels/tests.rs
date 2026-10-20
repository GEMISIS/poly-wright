//! Checking and writing the panel designer's panels, and what its task's
//! summary says about them.

use chrono::Utc;
use polywright_core::TaskId;
use polywright_core::landing::Lander;
use polywright_core::task::{TaskDisposition, TaskStatus};
use serde_json::{Value, json};

use super::*;
use crate::fence::Scope;
use crate::pipeline::{Answer, Building, PanelTask};
use crate::tests::support::Rig;

fn view() -> Value {
    json!({"components": [{"id": "root", "component": "Text", "text": "Hi"}]})
}

fn answer(id: &str, title: &str, a2ui: Value) -> String {
    json!({"id": id, "title": title, "description": "What it shows", "a2ui": a2ui}).to_string()
}

/// A view whose templates draw more nodes than a view may.
fn too_big() -> Value {
    let items: Vec<u32> = (0..=polywright_a2ui::MAX_RENDERED_NODES as u32).collect();
    json!({
        "components": [
            {"id": "root", "component": "List", "children": {"path": "/items", "componentId": "item"}},
            {"id": "item", "component": "Text", "text": "One"}
        ],
        "data": {"items": items}
    })
}

#[test]
fn a_panel_is_checked_against_its_files_and_says_why_it_cannot_be_used() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let refused = |content: String| checked(root, &content).unwrap_err();
    assert_eq!(
        checked(root, &answer("roadmap", "Roadmap", view())).map(|panel| panel.title),
        Ok("Roadmap".to_string())
    );
    assert_eq!(refused("not json".to_string()).0, UNNAMED);
    assert_eq!(refused(json!({"title": "No id"}).to_string()).0, UNNAMED);
    let (id, why) = refused(answer("Bad Id", "Bad", view()));
    assert_eq!(id, "Bad Id");
    assert!(why.contains("lowercase"), "{why}");
    let (id, why) = refused(answer("broken", "Broken", json!({"components": []})));
    assert_eq!(id, "broken");
    assert!(why.starts_with("its view is not valid: "), "{why}");
    let (_, why) = refused(answer("huge", "Huge", too_big()));
    assert!(why.starts_with("its view cannot be drawn: "), "{why}");
}

#[test]
fn a_panel_whose_file_cannot_be_written_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let panel = checked(dir.path(), &answer("architecture", "Architecture", view())).unwrap();
    assert_eq!(
        write(dir.path(), PanelStorage::Local, panel.clone()).map(|panel| panel.id),
        Ok("architecture".to_string())
    );
    assert!(panel::panel_path(dir.path(), PanelStorage::Local, "architecture").exists());
    // `.polywright` is a file, so the panels folder cannot be made.
    let blocked = tempfile::tempdir().unwrap();
    std::fs::write(blocked.path().join(".polywright"), "").unwrap();
    let (id, why) = write(blocked.path(), PanelStorage::Local, panel).unwrap_err();
    assert_eq!(id, "architecture");
    assert!(
        why.starts_with("PolyWright couldn't write its file: "),
        "{why}"
    );
}

#[test]
fn bound_files_are_read_only_inside_the_project_and_small() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    std::fs::create_dir_all(root.join("docs")).unwrap();
    std::fs::write(root.join("docs/architecture.md"), "# Parts\n").unwrap();
    std::fs::write(root.join("big.json"), "[1, 2, 3]").unwrap();
    std::fs::write(root.join("binary.bin"), [0xff, 0xfe, 0x00]).unwrap();
    let paths = [
        "docs/architecture.md",
        "missing.md",
        "big.json",
        "binary.bin",
        "../outside.md",
        "/etc/hosts",
    ]
    .map(str::to_string)
    .into();
    let read = read_bound(root, paths, 8);
    assert_eq!(
        read,
        BTreeMap::from([("docs/architecture.md".to_string(), "# Parts\n".to_string())])
    );
}

#[test]
fn titles_read_as_a_sentence() {
    assert_eq!(join(&[]), "");
    assert_eq!(join(&["Architecture"]), "Architecture");
    assert_eq!(
        join(&["Architecture", "Roadmap"]),
        "Architecture and Roadmap"
    );
    assert_eq!(
        join(&["Architecture", "Roadmap", "Next steps"]),
        "Architecture, Roadmap and Next steps"
    );
}

fn summarized(gathered: &Gathered, summary: &str) -> String {
    let mut result = TaskResult {
        summary: summary.to_string(),
        ..TaskResult::default()
    };
    gathered.report(&mut result);
    result.summary
}

#[test]
fn the_summary_says_what_was_added_and_what_to_fix() {
    let gathered = Gathered {
        added: vec![
            ("architecture".to_string(), "Architecture".to_string()),
            ("roadmap".to_string(), "Roadmap".to_string()),
        ],
        refused: vec![(
            "huge".to_string(),
            "its view cannot be drawn: too big".to_string(),
        )],
        ..Gathered::default()
    };
    let designed = json!({
        "panels": [{"id": "architecture", "title": "Architecture"}],
        "failed": [
            {"id": "tests", "why": "There are no tests yet."},
            // Built after all: not reported as missing.
            {"id": "roadmap", "why": "It timed out."}
        ],
        "notes": "The roadmap waits for docs/roadmap.json."
    });
    assert_eq!(
        summarized(&gathered, &designed.to_string()),
        format!(
            "Added Architecture and Roadmap.\n\n{FIX_THEM}\n- huge: its view cannot be drawn: too \
             big\n- tests: There are no tests yet.\n\nThe roadmap waits for docs/roadmap.json."
        )
    );
    // Words that are not the designer's JSON are kept, ahead of the rest.
    let none = Gathered {
        unread: Some("Leviath is not running".to_string()),
        ..Gathered::default()
    };
    assert_eq!(
        summarized(&none, "  It stopped early.  "),
        "It stopped early.\n\nNo panels were added.\n\nPolyWright couldn't read the builders' \
         panels: Leviath is not running"
    );
    // What the guardrails kept out, and a workspace that could not be
    // checked, which keeps the task from being applied.
    let fenced = Gathered {
        outside: vec![("roadmap".to_string(), "it is an existing panel".to_string())],
        reverted: vec![".polywright/panels/roadmap.json".to_string()],
        kept_out: vec!["src/App.tsx".to_string(), "package.json".to_string()],
        unfenced: Some("git status failed".to_string()),
        ..Gathered::default()
    };
    let mut result = TaskResult::default();
    fenced.report(&mut result);
    assert_eq!(
        result.summary,
        format!(
            "No panels were added.\n\n{OUTSIDE}\n- roadmap: it is an existing panel\n\n\
             {REVERTED} .polywright/panels/roadmap.json.\n\nKept out: src/App.tsx, \
             package.json. Panel designers only write docs/ and panel files."
        )
    );
    assert_eq!(result.notes, [format!("{UNFENCED}git status failed")]);
    let quiet = json!({"panels": [], "failed": [], "notes": " "}).to_string();
    assert_eq!(
        summarized(&Gathered::default(), ""),
        "No panels were added."
    );
    assert_eq!(
        summarized(&Gathered::default(), &quiet),
        "No panels were added."
    );
    // A task that ended with its plan, before it built: the plan's notes.
    let plan = json!({"panels": [], "notes": "Nothing fits yet."}).to_string();
    assert_eq!(
        summarized(&Gathered::default(), &plan),
        "No panels were added.\n\nNothing fits yet."
    );
}

fn designer_task(workdir: &Path) -> TaskRecord {
    TaskRecord {
        id: TaskId("task_d".to_string()),
        conversation: None,
        specialist: PANEL_DESIGNER.to_string(),
        title: "Design the starting panels".to_string(),
        instructions: "Design them".to_string(),
        constraints: Vec::new(),
        workdir: workdir.to_path_buf(),
        branch: Some("polywright/task_d".to_string()),
        base: Some("abc123".to_string()),
        created_at: Utc::now(),
        status: TaskStatus::Succeeded,
        run_id: Some("run_1".to_string()),
        result: None,
        disposition: TaskDisposition::Pending,
        sub_agents: 0,
        auto_approved: Vec::new(),
        landing: None,
        resolves: None,
    }
}

#[test]
fn a_designer_task_is_gathered_from_what_its_builder_built() {
    let unit = Rig::new(Vec::new()).unit();
    let dir = tempfile::tempdir().unwrap();
    let service = &unit.service;
    let record = designer_task(dir.path());
    unit.rig.lander.open(&record.id).unwrap();
    unit.rig.lander.set_changes(&record.id, Vec::new());
    let coder = TaskRecord {
        specialist: "coder".to_string(),
        ..record.clone()
    };
    assert_eq!(service.gather_panels(&coder), None);
    // One that never built is only fenced.
    assert_eq!(service.gather_panels(&record), Some(Gathered::default()));
    let mut building = Building::new(2, PanelStorage::Committed, Scope::default());
    building.built = vec![("roadmap".to_string(), "Roadmap".to_string())];
    building.workers.insert(
        "run_a".to_string(),
        Answer::Refused {
            content: "{}".to_string(),
            id: UNNAMED.to_string(),
            why: "not a panel".to_string(),
            outside: false,
            ended: true,
        },
    );
    service.state().panel_tasks.insert(
        record.id.clone(),
        PanelTask {
            phase: crate::pipeline::Phase::Building(Box::new(building)),
            hold: false,
            asked: false,
        },
    );
    let gathered = service.gather_panels(&record).unwrap();
    assert_eq!(
        gathered.added,
        [("roadmap".to_string(), "Roadmap".to_string())]
    );
    assert_eq!(
        gathered.refused,
        [(UNNAMED.to_string(), "not a panel".to_string())]
    );
    assert!(service.state().panel_tasks.is_empty(), "forgotten");
}
