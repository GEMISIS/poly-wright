//! Checking and writing the panel designer's panels, and what its task's
//! summary says about them.

use chrono::Utc;
use polywright_core::TaskId;
use polywright_core::landing::Lander;
use polywright_core::task::{TaskDisposition, TaskStatus};
use serde_json::{Value, json};

use super::*;
use crate::fence::Scope;
use crate::panel_assets::{FolderAssets, panel_folder};
use crate::pipeline::{Answer, Building, PanelTask};
use crate::tests::support::Rig;

fn view() -> Value {
    json!({"pipeui": 1, "id": "x", "title": "X", "ui": {"kind": "text", "text": "Hi"}})
}

fn answer(id: &str, title: &str, pipeui: Value) -> String {
    json!({"id": id, "title": title, "description": "What it shows", "pipeui": pipeui}).to_string()
}

/// pipeui's own checker over PolyWright's catalog, without a JS runner.
fn real() -> PanelValidator {
    std::sync::Arc::new(
        |document: &Value, assets: &dyn pipeui_core::host::AssetReader| {
            pipeui_core::check(
                document,
                &polywright_core::pipe_catalog::catalog(),
                assets,
                None,
            )
        },
    )
}

/// [`checked`] against the assets in the panel's folder under `root`,
/// kept in `storage`.
fn checked_in(
    root: &Path,
    storage: PanelStorage,
    content: &str,
) -> Result<PanelFile, (String, String)> {
    checked(&real(), content, PanelAt::own(root, storage), |id| {
        FolderAssets {
            dir: panel_folder(root, storage, id),
        }
    })
}

#[test]
fn a_builder_s_panel_is_read_from_its_file_and_its_json_slips_are_pointed_at() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let committed = PanelStorage::Committed;
    let named = json!({"id": "board", "title": "Board", "description": "Cards"}).to_string();
    // No file yet: it says where to write it.
    let (id, why) = checked_in(root, committed, &named).unwrap_err();
    assert_eq!(id, "board");
    assert!(
        why.starts_with("its panel file, .polywright/panels/board.yaml, isn't there: write"),
        "{why}"
    );
    // One closing brace too many, at the very end.
    let file = root.join(".polywright/panels/board.yaml");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    let document = view().to_string();
    std::fs::write(&file, format!("{document}}}")).unwrap();
    let (_, why) = checked_in(root, committed, &named).unwrap_err();
    let column = document.len() + 1;
    assert!(
        why.starts_with(&format!(
            "its panel file, .polywright/panels/board.yaml, isn't JSON: line 1, column \
             {column}: trailing characters\n"
        )),
        "{why}"
    );
    assert!(why.contains("an extra closing `}` at the end"), "{why}");
    // Fixed, it checks, with the answer's id, title and description.
    std::fs::write(&file, &document).unwrap();
    let panel = checked_in(root, committed, &named).unwrap();
    assert_eq!(
        (panel.doc["id"].as_str(), panel.doc["title"].as_str()),
        (Some("board"), Some("Board"))
    );
    assert_eq!(panel.doc["ui"], view()["ui"]);
    // A file that holds a whole answer gives its document.
    std::fs::write(&file, answer("board", "Board", view())).unwrap();
    let panel = checked_in(root, committed, &named).unwrap();
    assert_eq!(panel.doc["ui"], view()["ui"]);
    // One that can't be read says so.
    std::fs::remove_file(&file).unwrap();
    std::fs::create_dir(&file).unwrap();
    let (_, why) = checked_in(root, committed, &named).unwrap_err();
    assert!(why.contains("board.yaml, can't be read: "), "{why}");
    assert_eq!(PanelAt::own(root, committed).text("board"), None);
    // Another file, by its path.
    std::fs::write(root.join("other.json"), &document).unwrap();
    let other = PanelAt {
        path: Some("other.json"),
        ..PanelAt::own(root, committed)
    };
    assert_eq!(other.file("board"), "other.json");
    assert_eq!(other.text("board"), Some(document));
    // An answer that is not JSON says where.
    let (_, why) = checked_in(root, committed, r#"{"id": "board",}"#).unwrap_err();
    assert!(why.contains("There is a trailing comma"), "{why}");
}

#[test]
fn a_panel_names_only_kinds_the_project_has() {
    let document = json!({
        "edits": ["file", "fil", 3],
        "sources": {"cards": {"kind": "items", "of": "card"}, "f": {"kind": "file", "path": "a"}},
        "sinks": {"save": {"kind": "item_update", "of": "panel"}, "n": {"kind": "notify"}}
    });
    let problems = kind_problems(&document, &KindCatalog::core());
    let found: Vec<(&str, Option<&str>)> = problems
        .iter()
        .map(|problem| (problem.pointer.as_str(), problem.hint.as_deref()))
        .collect();
    assert_eq!(
        found,
        [
            ("/edits/1", Some("did you mean \"file\"?")),
            ("/sources/cards/of", None)
        ]
    );
    assert!(
        problems[1]
            .message
            .starts_with("the project has no kind \"card\"; its kinds are")
    );
    assert!(kind_problems(&json!({}), &KindCatalog::core()).is_empty());
}

#[test]
fn the_service_holds_panels_to_the_project_s_kinds() {
    let unit = Rig::new(Vec::new()).unit();
    let service = &unit.service;
    assert!(service.kinds().unwrap().0.get("file").is_some());
    let panel = |edits: Value| PanelFile {
        id: "board".to_owned(),
        title: "Board".to_owned(),
        description: String::new(),
        doc: json!({"edits": edits}),
    };
    assert!(service.kinds_fit(panel(json!(["file"]))).is_ok());
    let (id, why) = service.kinds_fit(panel(json!(["card"]))).unwrap_err();
    assert_eq!(id, "board");
    assert!(why.starts_with("its panel doesn't check:"), "{why}");
    let mut report = pipeui_core::Report::new();
    service.check_kinds(&json!({"edits": ["card"]}), &mut report);
    assert!(!report.is_ok());
}

#[test]
fn a_panel_is_checked_against_its_assets_and_says_why_it_cannot_be_used() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let local = PanelStorage::Local;
    let refused = |content: String| checked_in(root, local, &content).unwrap_err();
    let panel = checked_in(root, local, &answer("roadmap", "Roadmap", view())).unwrap();
    assert_eq!(panel.title, "Roadmap");
    assert_eq!(panel.doc["id"], "roadmap", "the panel's own id wins");
    assert_eq!(panel.doc["description"], "What it shows");
    assert_eq!(refused("not json".to_string()).0, UNNAMED);
    let (id, why) = refused(json!({"title": "No id"}).to_string());
    assert_eq!(id, UNNAMED);
    assert!(why.starts_with("not a panel: "), "{why}");
    let (id, why) = refused(answer("Bad Id", "Bad", view()));
    assert_eq!(id, "Bad Id");
    assert!(why.contains("lowercase"), "{why}");
    let (id, why) = refused(answer("broken", "Broken", json!({"pipeui": 1})));
    assert_eq!(id, "broken");
    assert!(why.starts_with("its panel doesn't check:\n"), "{why}");
    // A transform's script must be in the panel's folder, kept where it is.
    let scripted = json!({
        "pipeui": 1, "id": "x", "title": "X",
        "ui": {"kind": "text", "id": "out"},
        "transforms": {"t": {"kind": "js", "src": "transforms/t.js",
                             "in": {"in": "application/json"}, "out": {"out": "text/plain"}}},
        "sources": {"s": {"kind": "state"}},
        "pipes": [{"from": "s.value", "to": "out.value", "via": ["t"]}]
    });
    let (_, why) = refused(answer("tests", "Tests", scripted.clone()));
    assert!(why.contains("transforms/t.js"), "{why}");
    let folder = panel_folder(root, local, "tests");
    std::fs::create_dir_all(folder.join("transforms")).unwrap();
    std::fs::write(folder.join("transforms/t.js"), "export function run() {}").unwrap();
    let report = checked_in(root, local, &answer("tests", "Tests", scripted));
    assert!(report.is_ok(), "{report:?}");
}

#[test]
fn a_panel_whose_file_cannot_be_written_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let content = answer("architecture", "Architecture", view());
    let panel = checked_in(dir.path(), PanelStorage::Local, &content).unwrap();
    assert_eq!(
        write(dir.path(), PanelStorage::Local, panel.clone()).map(|panel| panel.id),
        Ok("architecture".to_string())
    );
    let file = panel::panel_path(dir.path(), PanelStorage::Local, "architecture");
    let written = panel::from_text(&std::fs::read_to_string(file).unwrap())
        .unwrap()
        .doc;
    assert_eq!(written["pipeui"], 1, "the file is the document itself");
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
fn bound_files_are_a_panels_file_sources_and_sinks() {
    let document = json!({
        "pipeui": 1,
        "sources": {
            "config": {"kind": "file", "path": "deploy.config.json"},
            "all": {"kind": "files", "globs": ["src/**"]},
            "odd": {"kind": "file"},
        },
        "sinks": {
            "save": {"kind": "file", "path": "deploy.config.json"},
            "notes": {"kind": "file", "path": "docs/notes.md"},
            "tell": {"kind": "agent"},
        },
    });
    assert_eq!(
        bound_files(&document),
        BTreeSet::from([
            "deploy.config.json".to_string(),
            "docs/notes.md".to_string()
        ])
    );
    assert!(bound_files(&json!({"pipeui": 1, "sources": []})).is_empty());
    // A document that isn't an object is left as it is.
    assert_eq!(panel_document(json!(3), "a", "A", ""), json!(3));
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
        "failed": [{"id": "tests", "why": "There are no tests yet."}],
        "notes": "The roadmap waits for docs/roadmap.json."
    });
    assert_eq!(
        summarized(&gathered, &designed.to_string()),
        format!(
            "Added Architecture and Roadmap.\n\n{FIX_THEM}\n- huge: refused: its view cannot be \
             drawn: too big\n- tests: There are no tests yet.\n\nThe roadmap waits for docs/roadmap.json."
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
        reverted: vec![".polywright/panels/roadmap.yaml".to_string()],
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
             {REVERTED} .polywright/panels/roadmap.yaml.\n\nKept out: src/App.tsx, \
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

#[test]
fn the_planner_s_notes_are_said_when_the_builder_has_none() {
    let gathered = Gathered {
        added: vec![("build".to_string(), "Build".to_string())],
        plan_notes: " Its live view needs a client first. ".to_string(),
        ..Gathered::default()
    };
    let quiet = json!({"panels": [{"id": "build", "title": "Build"}], "failed": [], "notes": ""});
    assert_eq!(
        summarized(&gathered, &quiet.to_string()),
        "Added Build.\n\nIts live view needs a client first."
    );
    // With notes of its own, the builder's follow the planner's.
    let noted = json!({
        "panels": [{"id": "build", "title": "Build"}],
        "failed": [],
        "notes": "Built fine."
    });
    assert_eq!(
        summarized(&gathered, &noted.to_string()),
        "Added Build.\n\nIts live view needs a client first.\n\nBuilt fine."
    );
    // A builder saying none were built is contradicted, and its notes go;
    // the planner's stay.
    let wrong = json!({"panels": [], "failed": [], "notes": "None were submitted."});
    assert_eq!(
        summarized(&gathered, &wrong.to_string()),
        "Added Build.\n\nIts live view needs a client first."
    );
    // The same words are said once: a task that ended with its plan.
    let plan = json!({"panels": [], "notes": "Its live view needs a client first."});
    assert_eq!(
        summarized(
            &Gathered {
                added: Vec::new(),
                ..gathered
            },
            &plan.to_string()
        ),
        "No panels were added.\n\nIts live view needs a client first."
    );
}

#[test]
fn what_polywright_accepted_wins_over_what_the_designer_says() {
    let gathered = Gathered {
        added: vec![
            ("build".to_string(), "Build".to_string()),
            ("docs".to_string(), "Docs".to_string()),
        ],
        ..Gathered::default()
    };
    // It says a panel that was added failed: that entry and its notes go.
    let wrong = json!({
        "panels": [{"id": "docs", "title": "Docs"}],
        "failed": [
            {"id": "build", "why": "It was never submitted."},
            {"id": "tests", "why": "There are no tests yet."}
        ],
        "notes": "Build was not submitted."
    });
    assert_eq!(
        summarized(&gathered, &wrong.to_string()),
        format!("Added Build and Docs.\n\n{FIX_THEM}\n- tests: There are no tests yet.")
    );
    // It says none were built, though some were added: its notes go.
    let none = json!({"panels": [], "failed": [], "notes": "None were submitted."});
    assert_eq!(
        summarized(&gathered, &none.to_string()),
        "Added Build and Docs."
    );
    // With nothing added, saying none were built is no contradiction.
    assert_eq!(
        summarized(&Gathered::default(), &none.to_string()),
        "No panels were added.\n\nNone were submitted."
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
        ambiguous: false,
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
    assert_eq!(service.gather_panels(&coder, None), None);
    // One that never built is only fenced.
    assert_eq!(
        service.gather_panels(&record, None),
        Some(Gathered::default())
    );
    let mut building = Building::new(2, PanelStorage::Committed, Scope::default());
    building.built = vec![("roadmap".to_string(), "Roadmap".to_string())];
    building.workers.insert(
        "run_a".to_string(),
        Answer::Refused {
            content: "{}".to_string(),
            panel: None,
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
    let gathered = service.gather_panels(&record, None).unwrap();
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

/// A checker that fails every test whose name says so, and finds any
/// `broken` node an error of another kind.
fn strict_tests() -> PanelValidator {
    std::sync::Arc::new(
        |document: &Value, _assets: &dyn pipeui_core::host::AssetReader| {
            let mut report = Report::new();
            let transforms = document["transforms"]
                .as_object()
                .cloned()
                .unwrap_or_default();
            for (id, transform) in transforms {
                if id == "broken" {
                    report.error(Diagnostic::new(Code::BadValue, "/ui", "broken"));
                }
                let tests = transform["tests"].as_array().cloned().unwrap_or_default();
                if id == "hidden" && tests.is_empty() {
                    report.error(Diagnostic::new(Code::BadValue, "/ui", "hidden fault"));
                }
                for (index, test) in tests.iter().enumerate() {
                    if test["name"] == "fails" {
                        report.error(Diagnostic::new(
                            Code::TransformTest,
                            &format!("/transforms/{id}/tests/{index}"),
                            "it failed",
                        ));
                    }
                }
            }
            report
        },
    )
}

#[test]
fn a_panel_whose_only_fault_is_a_failing_test_of_its_own_lands_without_it() {
    let dir = tempfile::tempdir().unwrap();
    let check = |pipeui: Value| {
        checked_with_report(
            &strict_tests(),
            &answer("board", "Board", pipeui),
            PanelAt::own(dir.path(), PanelStorage::Committed),
            |_| pipeui_core::test_support::FakeAssets::new(),
        )
    };
    let test = |name: &str| json!({"name": name, "inputs": {}, "expect": {}});
    let mut pipeui = view();
    pipeui["transforms"] = json!({
        "note": {"tests": [test("fails"), test("passes"), test("fails")]},
        "rows": {"tests": [test("fails")]}
    });
    let (panel, report, _) = check(pipeui.clone()).unwrap();
    assert_eq!(
        panel.doc["transforms"]["note"]["tests"],
        json!([test("passes")])
    );
    assert_eq!(panel.doc["transforms"]["rows"]["tests"], json!([]));
    assert_eq!(report.warnings.len(), 3, "{report}");
    assert!(report.warnings[0].message.contains("left out"));
    // Another fault keeps it refused, with its tests as they were.
    pipeui["transforms"]["broken"] = json!({"tests": [test("fails")]});
    let (id, why) = check(pipeui).unwrap_err();
    assert_eq!(id, "board");
    assert!(why.contains("it failed") && why.contains("broken"), "{why}");
    // A fault the failing test hid stays refused, with its tests.
    let mut hiding = view();
    hiding["transforms"] = json!({"hidden": {"tests": [test("fails")]}});
    let (_, why) = check(hiding).unwrap_err();
    assert!(
        why.contains("it failed") && !why.contains("hidden fault"),
        "{why}"
    );
    // A failing test whose pointer names no test is another fault too.
    let odd: Report = {
        let mut report = Report::new();
        report.error(Diagnostic::new(
            Code::TransformTest,
            "/transforms/x",
            "no test",
        ));
        report
    };
    assert!(failing_tests(&odd).is_none());
    let mut unnumbered = Report::new();
    unnumbered.error(Diagnostic::new(
        Code::TransformTest,
        "/transforms/x/tests/first",
        "no number",
    ));
    assert!(failing_tests(&unnumbered).is_none());
    assert!(failing_tests(&Report::new()).is_none());
    // Tests named past the end, or of no transform, are left alone.
    let mut doc = json!({"transforms": {"t": {"tests": [1]}}});
    drop_tests(&mut doc, &[("t".to_owned(), 5), ("gone".to_owned(), 0)]);
    assert_eq!(doc["transforms"]["t"]["tests"], json!([1]));
}

#[test]
fn a_run_that_fails_after_its_panels_were_added_succeeded_with_them() {
    let failed = || TaskStatus::Failed {
        message: "the run finished without the final output it requires".to_owned(),
    };
    let added = Gathered {
        added: vec![("cards".to_owned(), "Cards".to_owned())],
        ..Gathered::default()
    };
    let mut result = TaskResult::default();
    assert_eq!(added.outcome(failed(), &mut result), TaskStatus::Succeeded);
    assert_eq!(
        result.notes,
        [format!(
            "{RUN_ENDED_EARLY}the run finished without the final output it requires"
        )]
    );
    // With nothing added, or stopped, it ended as it did.
    let mut quiet = TaskResult::default();
    assert_eq!(Gathered::default().outcome(failed(), &mut quiet), failed());
    assert_eq!(
        added.outcome(TaskStatus::Cancelled, &mut quiet),
        TaskStatus::Cancelled
    );
    assert!(quiet.notes.is_empty());
}
