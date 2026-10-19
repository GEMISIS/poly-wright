//! Reading, checking and writing the panel designer's panels.

use chrono::Utc;
use polywright_backend::BackendError;
use polywright_core::TaskId;
use polywright_core::landing::Lander;
use polywright_core::task::TaskDisposition;
use serde_json::{Value, json};

use super::*;
use crate::tests::support::Rig;

/// A scope with room for every panel the tests build.
fn open() -> Scope {
    Scope {
        new: 10,
        ..Scope::default()
    }
}

fn view() -> Value {
    json!({"components": [{"id": "root", "component": "Text", "text": "Hi"}]})
}

fn answer(id: &str, title: &str, a2ui: Value) -> String {
    json!({"id": id, "title": title, "description": "What it shows", "a2ui": a2ui}).to_string()
}

fn built(content: String) -> WorkerOutput {
    WorkerOutput {
        run_id: "run_w".to_string(),
        stage: PANEL_BUILDER_STAGE.to_string(),
        content,
    }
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
fn valid_panels_are_written_and_the_rest_say_why() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let outputs = [
        built(answer("architecture", "Architecture", view())),
        // Not a builder's answer: the designer's own, say.
        WorkerOutput {
            stage: "summary".to_string(),
            ..built(answer("ignored", "Ignored", view()))
        },
        built("not json".to_string()),
        built(json!({"title": "No id"}).to_string()),
        built(answer("Bad Id", "Bad", view())),
        built(answer("broken", "Broken", json!({"components": []}))),
        built(answer("huge", "Huge", too_big())),
        built(answer("roadmap", "Roadmap", view())),
        // A later panel with the same id replaces the earlier one.
        built(answer("architecture", "Architecture v2", view())),
    ];
    let gathered = write_panels(root, PanelStorage::Committed, &outputs, &open());
    assert_eq!(
        gathered.added,
        [
            ("roadmap".to_string(), "Roadmap".to_string()),
            ("architecture".to_string(), "Architecture v2".to_string()),
        ]
    );
    let refused: Vec<&str> = gathered.refused.iter().map(|(id, _)| id.as_str()).collect();
    assert_eq!(refused, [UNNAMED, UNNAMED, "Bad Id", "broken", "huge"]);
    let why = |id: &str| {
        gathered
            .refused
            .iter()
            .find(|(known, _)| known == id)
            .map(|(_, why)| why.clone())
            .unwrap()
    };
    assert!(why("Bad Id").contains("lowercase"), "{}", why("Bad Id"));
    assert!(why("broken").starts_with("its view is not valid: "));
    assert!(why("huge").starts_with("its view cannot be drawn: "));
    assert_eq!(gathered.unread, None);
    let read = panel::read_panels(root);
    let ids: Vec<String> = read
        .into_iter()
        .map(|(storage, panel)| {
            assert_eq!(storage, PanelStorage::Committed);
            panel.unwrap().title
        })
        .collect();
    assert_eq!(ids, ["Architecture v2", "Roadmap"]);
}

#[test]
fn a_panel_whose_file_cannot_be_written_says_so() {
    let dir = tempfile::tempdir().unwrap();
    // `.polywright` is a file, so the panels folder cannot be made.
    std::fs::write(dir.path().join(".polywright"), "").unwrap();
    let outputs = [built(answer("architecture", "Architecture", view()))];
    let gathered = write_panels(dir.path(), PanelStorage::Local, &outputs, &open());
    assert!(gathered.added.is_empty());
    let (id, why) = &gathered.refused[0];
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
    // What the guardrails kept out, and a worktree that could not be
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
}

fn designer_task(workdir: &Path, run: Option<&str>) -> TaskRecord {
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
        run_id: run.map(str::to_string),
        result: None,
        disposition: TaskDisposition::Pending,
        sub_agents: 0,
        auto_approved: Vec::new(),
        landing: None,
        resolves: None,
    }
}

#[test]
fn panels_outside_the_scope_are_not_added() {
    let dir = tempfile::tempdir().unwrap();
    let scope = Scope {
        panels: ["roadmap".to_string()].into(),
        new: 1,
        existing: ["roadmap".to_string(), "tests".to_string()].into(),
    };
    let outputs = [
        built(answer("roadmap", "Roadmap", view())),
        built(answer("tests", "Tests", view())),
        built(answer("architecture", "Architecture", view())),
        built(answer("notes", "Notes", view())),
        // The same new panel again replaces it.
        built(answer("architecture", "Architecture v2", view())),
        // An answer with no id is checked, not counted as a new panel.
        built("not json".to_string()),
    ];
    let gathered = write_panels(dir.path(), PanelStorage::Committed, &outputs, &scope);
    let added: Vec<&str> = gathered.added.iter().map(|(id, _)| id.as_str()).collect();
    assert_eq!(added, ["roadmap", "architecture"]);
    let outside: Vec<&str> = gathered.outside.iter().map(|(id, _)| id.as_str()).collect();
    assert_eq!(outside, ["tests", "notes"]);
    assert_eq!(gathered.refused[0].0, UNNAMED);
    assert_eq!(
        gathered.owned,
        ["architecture".to_string(), "roadmap".to_string()].into()
    );
}

#[test]
fn only_a_designer_task_with_a_run_that_was_not_cancelled_is_gathered() {
    let unit = Rig::new(Vec::new()).unit();
    let dir = tempfile::tempdir().unwrap();
    let backend = &unit.rig.backend.inner;
    backend
        .on_worker_outputs(Err(BackendError::Unavailable("lev is down".to_string())))
        .on_worker_outputs(Ok(vec![built(answer(
            "architecture",
            "Architecture",
            view(),
        ))]));
    let service = &unit.service;
    let record = designer_task(dir.path(), Some("run_1"));
    unit.rig.lander.open(&record.id).unwrap();
    unit.rig.lander.set_changes(&record.id, Vec::new());
    let storage = PanelStorage::Committed;
    let coder = TaskRecord {
        specialist: "coder".to_string(),
        ..record.clone()
    };
    assert_eq!(
        service.gather_panels(&coder, &TaskStatus::Succeeded, storage),
        None
    );
    // A cancelled one, or one with no run, is only fenced.
    assert_eq!(
        service.gather_panels(&record, &TaskStatus::Cancelled, storage),
        Some(Gathered::default())
    );
    let unrun = designer_task(dir.path(), None);
    assert_eq!(
        service.gather_panels(&unrun, &TaskStatus::Succeeded, storage),
        Some(Gathered::default())
    );
    let failed = TaskStatus::Failed {
        message: "check failed".to_string(),
    };
    let down = service.gather_panels(&record, &failed, storage).unwrap();
    assert_eq!(
        down.unread.as_deref(),
        Some("the backend is unavailable: lev is down")
    );
    let up = service
        .gather_panels(&record, &TaskStatus::Succeeded, storage)
        .unwrap();
    assert_eq!(
        up.added,
        [("architecture".to_string(), "Architecture".to_string())]
    );
    assert!(panel::panel_path(dir.path(), storage, "architecture").exists());
}
