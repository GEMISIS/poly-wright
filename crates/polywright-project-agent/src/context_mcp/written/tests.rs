//! A writer's answer passes only when it names a panel this run wrote, or
//! says honestly that it was not written.

use serde_json::json;

use polywright_backend::tools::LeftOut;

use super::{MAIN_DIR, PlannedMain, check_written, mains_of, mark};

fn verdict(staged: &std::path::Path, answer: serde_json::Value) -> serde_json::Value {
    check_written(staged, &json!({"submission": answer.to_string()}))
}

#[test]
fn an_answer_passes_only_for_a_panel_written_in_this_run_or_one_said_unwritten() {
    let dir = tempfile::tempdir().unwrap();
    let staged = dir.path();
    let named = json!({"id": "sprites", "title": "Sprites"});
    // Never written: refused, saying what to do.
    let refused = verdict(staged, named.clone());
    assert_eq!(refused["ok"], false);
    let reason = refused["reason"].as_str().unwrap();
    assert!(reason.contains("not written in this run"), "{reason}");
    assert!(reason.contains("\"written\": false"), "{reason}");
    assert!(
        reason.contains(polywright_agents::NOT_WRITTEN_ANSWER),
        "{reason}"
    );
    // Written: it passes.
    mark(staged, "sprites");
    assert_eq!(verdict(staged, named), json!({"ok": true}));
    // Said unwritten, with why: it passes; without why it is refused.
    let honest =
        json!({"id": "levels", "title": "Levels", "written": false, "why": "no level kind"});
    assert_eq!(verdict(staged, honest), json!({"ok": true}));
    let bare = verdict(
        staged,
        json!({"id": "levels", "written": false, "why": " "}),
    );
    assert!(
        bare["reason"].as_str().unwrap().contains("say why"),
        "{bare}"
    );
    // Not an answer naming a panel: refused.
    for answer in [
        json!("text"),
        json!({"id": "../x"}),
        json!({"title": "No id"}),
    ] {
        assert_eq!(verdict(staged, answer)["ok"], false);
    }
    assert_eq!(check_written(staged, &json!({}))["ok"], false);
}

#[test]
fn a_note_that_cannot_be_kept_is_only_logged() {
    let dir = tempfile::tempdir().unwrap();
    // The staged "folder" is a file: the note can't be written.
    let blocked = dir.path().join("file");
    std::fs::write(&blocked, "").unwrap();
    mark(&blocked, "sprites");
    let answer = json!({"id": "sprites", "title": "Sprites"});
    assert_eq!(verdict(&blocked, answer)["ok"], false);
}

#[test]
fn a_plan_s_reason_for_planning_nothing_and_its_writes_are_read_back_by_run() {
    let root = tempfile::tempdir().unwrap();
    let staged = polywright_context::stage::StagedRun::new(root.path(), "r1");
    let said = json!({"missing_kinds": ["level"], "why": "Levels need it."});
    let answer = super::no_plan(staged.dir(), &said).unwrap();
    assert_eq!(answer["noted"], true);
    assert_eq!(
        super::no_plan_of(root.path(), "r1"),
        Some(super::NoPlan {
            unread: Vec::new(),
            missing_kinds: vec!["level".to_string()],
            why: "Levels need it.".to_string(),
        })
    );
    assert_eq!(super::no_plan_of(root.path(), "r2"), None);
    mark(staged.dir(), "levels");
    assert!(super::was_written(root.path(), "r1", "levels"));
    assert!(!super::was_written(root.path(), "r1", "other"));
    assert!(!super::was_written(root.path(), "r1", "../levels"));
    // A reason that can't be kept is only logged.
    let blocked = root.path().join("file");
    std::fs::write(&blocked, "").unwrap();
    assert_eq!(super::no_plan(&blocked, &said).unwrap()["noted"], true);
}

#[test]
fn what_a_panel_leaves_out_is_kept_on_the_desk_when_its_answer_passes() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let run = polywright_context::stage::StagedRun::new(root, "task_1");
    let staged = run.dir();
    assert!(super::left_out_of(root, "task_1").is_empty());
    mark(staged, "sprites");
    let said = json!({
        "id": "sprites",
        "title": "Sprites",
        "left_out": [
            {"what": " type ", "why": " the sprite kind has no type field "},
            {"what": " ", "why": "blank"},
            "a plain line",
            " ",
            {"panel": "elsewhere", "what": "mood", "why": "its panel is named by its file"},
        ],
    });
    assert_eq!(verdict(staged, said), json!({"ok": true}));
    // Refused answers keep nothing; nor does an answer that says nothing.
    let refused = json!({"id": "levels", "title": "Levels", "left_out": ["a map"]});
    assert_eq!(verdict(staged, refused)["ok"], false);
    mark(staged, "music");
    let quiet = json!({"id": "music", "title": "Music", "left_out": "not a list"});
    assert_eq!(verdict(staged, quiet), json!({"ok": true}));
    assert_eq!(
        super::left_out_of(root, "task_1"),
        [
            LeftOut::Entry {
                panel: Some("sprites".to_string()),
                what: "type".to_string(),
                why: "the sprite kind has no type field".to_string(),
            },
            LeftOut::Plain("sprites: a plain line".to_string()),
            LeftOut::Entry {
                panel: Some("sprites".to_string()),
                what: "mood".to_string(),
                why: "its panel is named by its file".to_string(),
            },
        ]
    );
    // A desk the note can't be kept on: only logged, and the answer passes.
    let blocked = root.join("file");
    std::fs::write(&blocked, "").unwrap();
    let honest = json!({"id": "maps", "written": false, "why": "no kind", "left_out": ["a map"]});
    assert_eq!(verdict(&blocked, honest), json!({"ok": true}));
}

#[test]
fn a_missing_kind_that_is_no_kind_id_is_refused_saying_the_id_to_give() {
    let root = tempfile::tempdir().unwrap();
    let staged = polywright_context::stage::StagedRun::new(root.path(), "r1");
    // Live run B2's plan stage, word for word.
    let said = json!({"missing_kinds": ["enemy (fields: name, hit points)"], "why": "No enemies."});
    let refused = super::no_plan(staged.dir(), &said).unwrap_err().to_string();
    assert!(
        refused.contains("\"enemy (fields: name, hit points)\" (say \"enemy\")"),
        "{refused}"
    );
    assert!(refused.contains("in why"), "{refused}");
    assert_eq!(super::no_plan_of(root.path(), "r1"), None, "nothing kept");
}

#[test]
fn a_refusal_suggests_only_an_id_that_is_one() {
    let root = tempfile::tempdir().unwrap();
    let staged = polywright_context::stage::StagedRun::new(root.path(), "r1");
    let said = json!({"missing_kinds": ["3d model", "énemy", "(any)"], "why": "w"});
    let refused = super::no_plan(staged.dir(), &said).unwrap_err().to_string();
    assert!(
        refused.contains("\"3d model\", \"énemy\", \"(any)\" isn't one"),
        "{refused}"
    );
    assert!(!refused.contains("say"), "{refused}");
    assert!(refused.contains("starts with a letter"), "{refused}");
}

#[test]
fn what_a_plan_stage_named_is_read_back_as_kind_ids() {
    use super::kind_id_of;
    let id = |said: &str| kind_id_of(said).unwrap_or_default();
    assert_eq!(id("enemy (fields: name, hit points)"), "enemy");
    assert_eq!(id("Tile Set kind"), "tile_set");
    assert_eq!(id("  Level  "), "level");
    assert_eq!(id("sound-effect_bank: sounds"), "sound-effect_bank");
    assert_eq!(id("kind"), "kind");
    for none in ["(none)", "3d model", "énemy", "a".repeat(65).as_str()] {
        assert_eq!(kind_id_of(none), None, "{none}");
    }
    // Kept before it was refused, as an older run kept it: read as ids,
    // each once; what reads as none is kept as written, still missing.
    let root = tempfile::tempdir().unwrap();
    let staged = polywright_context::stage::StagedRun::new(root.path(), "r1");
    std::fs::create_dir_all(staged.dir()).unwrap();
    let kept = json!({"missing_kinds": ["enemy (fields: name, hit points)", "Enemy", " (x) "], "why": "w"});
    std::fs::write(staged.dir().join("no_plan.json"), kept.to_string()).unwrap();
    let said = super::no_plan_of(root.path(), "r1").unwrap();
    assert_eq!(said.missing_kinds, ["enemy"]);
    assert_eq!(said.unread, ["(x)"]);
    assert!(said.kinds_missing());
    let none = json!({"missing_kinds": ["(x)"], "why": "w"});
    std::fs::write(staged.dir().join("no_plan.json"), none.to_string()).unwrap();
    let said = super::no_plan_of(root.path(), "r1").unwrap();
    assert!(said.missing_kinds.is_empty() && said.kinds_missing());
    assert!(!super::NoPlan::default().kinds_missing());
    // A reason that doesn't read is none.
    std::fs::write(staged.dir().join("no_plan.json"), "not json").unwrap();
    assert_eq!(super::no_plan_of(root.path(), "r1"), None);
}

#[test]
fn a_plan_records_what_its_panels_are_for_as_one_set_it_may_replace() {
    let f = super::super::tests::fixture();
    let locked = polywright_core::panel::from_text(&super::super::tests::spec("locked")).unwrap();
    polywright_core::panel::write_panel(
        f.root(),
        polywright_core::panel::PanelStorage::Committed,
        &locked,
    )
    .unwrap();
    f.desk(|desk| {
        desk.panels = vec!["arch".to_owned()];
        desk.new_panels = 1;
    });
    let main = |panel: &str, component: &str, what: &str| json!({"panel": panel, "component": component, "what": what});
    let record = |mains: Vec<serde_json::Value>| f.call("plan_main", json!({"mains": mains}));
    let read = || mains_of(f.root(), &f.site.run);
    let (noted, error) = record(vec![
        main("arch", " view.diagram ", " the architecture diagram "),
        main("flows", "view.chart", "the flow chart"),
    ]);
    assert!(!error, "{noted}");
    assert_eq!(noted, json!({"noted": ["arch", "flows"]}));
    assert_eq!(
        read()["arch"],
        PlannedMain {
            component: "view.diagram".to_string(),
            what: "the architecture diagram".to_string(),
            entry: None,
        }
    );
    // Called again, the set is replaced: an id that changed leaves nothing.
    let (_, error) = record(vec![main("code-map", "view.diagram", "the map")]);
    assert!(!error);
    assert_eq!(read().keys().collect::<Vec<_>>(), ["code-map"]);
    // A panel the run may not write, a second new one, or a bad id, is
    // refused, saying which it may; nothing changes.
    let may = "the panels it may change are arch, and it may create 1 new panel";
    let two = "this run may create 1 new panel, and the plan names 2 new panels";
    for (wrong, said) in [
        (vec![main("locked", "view.diagram", "x")], may),
        (
            vec![
                main("one", "view.diagram", "x"),
                main("two", "view.diagram", "x"),
            ],
            two,
        ),
        (vec![main("../x", "view.diagram", "x")], may),
    ] {
        let (value, error) = record(wrong);
        assert!(error, "{value}");
        assert_eq!(value["error"]["code"], "OutOfScope", "{value}");
        let message = value["error"]["message"].as_str().unwrap();
        assert!(message.contains(said), "{message}");
    }
    assert_eq!(read().keys().collect::<Vec<_>>(), ["code-map"]);
    let (value, _) = record(vec![main("arch", "view.diagrm", "x")]);
    assert_eq!(value["error"]["code"], "UnknownComponent");
    assert_eq!(value["error"]["suggestions"][0], "view.diagram");
    let (value, _) = record(vec![main("arch", "view.diagram", "  ")]);
    assert!(
        value["error"]["message"]
            .as_str()
            .unwrap()
            .contains("in a few words")
    );
    // Arguments that don't fit are refused before anything is read.
    let run = super::super::Run::open(&f.site).unwrap();
    let wrong = super::plan_main(&run, &json!({"mains": 1})).unwrap_err();
    assert_eq!(wrong.code, panel_spec::error::ErrorCode::SchemaViolation);
    // An empty set clears it.
    let (_, error) = record(Vec::new());
    assert!(!error);
    assert!(read().is_empty());
    // A desk with no panel of its own says so.
    f.desk(|desk| desk.new_panels = 1);
    let (value, _) = record(vec![main("locked", "view.diagram", "x")]);
    assert!(
        value["error"]["message"]
            .as_str()
            .unwrap()
            .contains("may change are none")
    );
    // What PolyWright reads back: each well-formed record, by panel.
    let (_, _) = {
        f.desk(|desk| desk.panels = vec!["arch".to_owned()]);
        record(vec![main("arch", "view.diagram", "the diagram")])
    };
    let kept = polywright_context::stage::StagedRun::new(f.root(), &f.site.run)
        .dir()
        .join(MAIN_DIR);
    std::fs::write(kept.join("broken"), "{").unwrap();
    std::fs::write(
        kept.join("Bad Id"),
        r#"{"component": "view.chart", "what": "x"}"#,
    )
    .unwrap();
    std::fs::create_dir_all(kept.join("folder")).unwrap();
    assert_eq!(read().keys().collect::<Vec<_>>(), ["arch"]);
    assert!(mains_of(f.root(), "none").is_empty());
    // Where it can't be kept, it says so.
    std::fs::remove_dir_all(&kept).unwrap();
    std::fs::write(&kept, "a file").unwrap();
    let (value, _) = record(vec![main("arch", "view.diagram", "x")]);
    assert_eq!(value["error"]["code"], "MutationNotPermitted", "{value}");
}

#[test]
fn a_main_that_shows_a_page_needs_a_page_the_project_has() {
    let f = super::super::tests::fixture();
    f.desk(|desk| desk.new_panels = 1);
    let record = |main: serde_json::Value| f.call("plan_main", json!({"mains": [main]}));
    let web = |entry: serde_json::Value| json!({"panel": "arch", "component": "view.web", "what": "canvas", "entry": entry});
    let read = || mains_of(f.root(), &f.site.run);
    // No page named: refused, suggesting the built-in views.
    let (value, error) =
        record(json!({"panel": "arch", "component": "view.web", "what": "canvas"}));
    assert!(error, "{value}");
    let message = value["error"]["message"].as_str().unwrap();
    assert!(message.contains("name it as \"entry\""), "{message}");
    for built in ["view.graph", "view.diagram", "view.chart", "view.table"] {
        assert!(message.contains(built), "{built} in {message}");
    }
    assert!(message.contains("a coding task must build the page first"));
    // A page that is not there: refused, naming the path.
    let (value, error) = record(web(json!("web/canvas.html")));
    assert!(error, "{value}");
    let message = value["error"]["message"].as_str().unwrap();
    assert!(
        message.contains("no page named \"web/canvas.html\" is in the project"),
        "{message}"
    );
    // A path that cannot name a project file says so.
    let (value, error) = record(web(json!("../out.html")));
    assert!(error, "{value}");
    assert!(read().is_empty());
    // A page the run's copy has is kept, with its page.
    std::fs::create_dir_all(f.workspace.path().join("web")).unwrap();
    std::fs::write(f.workspace.path().join("web/canvas.html"), "<html></html>").unwrap();
    let (value, error) = record(web(json!(" web/canvas.html ")));
    assert!(!error, "{value}");
    assert_eq!(read()["arch"].entry.as_deref(), Some("web/canvas.html"));
    // A built-in view needs none, and an entry given it is not kept.
    let (value, error) =
        record(json!({"panel": "arch", "component": "view.graph", "what": "g", "entry": "x"}));
    assert!(!error, "{value}");
    assert_eq!(read()["arch"].entry, None);
    // A record made before there was an entry is read.
    let kept = polywright_context::stage::StagedRun::new(f.root(), &f.site.run)
        .dir()
        .join(MAIN_DIR);
    std::fs::write(
        kept.join("arch"),
        r#"{"component": "view.web", "what": "x"}"#,
    )
    .unwrap();
    assert_eq!(read()["arch"].entry, None);
    // A page only the project has (in a folder its ignore files leave out of
    // the copy) is there too.
    std::fs::create_dir_all(f.root().join("dist")).unwrap();
    std::fs::write(f.root().join("dist/index.html"), "<html></html>").unwrap();
    let (value, error) = record(web(json!("dist/index.html")));
    assert!(!error, "{value}");
    assert_eq!(read()["arch"].entry.as_deref(), Some("dist/index.html"));
    // A run with no copy asks the project alone: a page there is planned, one
    // that is nowhere is refused with the same words.
    f.desk(|desk| {
        desk.new_panels = 1;
        desk.workspace = None;
    });
    let (value, error) = record(web(json!("dist/index.html")));
    assert!(!error, "{value}");
    let (value, error) = record(web(json!("web/canvas.html")));
    assert!(error, "{value}");
    let message = value["error"]["message"].as_str().unwrap();
    assert!(
        message.starts_with("no page named \"web/canvas.html\" is in the project. A panel writer"),
        "{message}"
    );
    assert!(
        message.contains("(view.chart, view.diagram, view.graph, view.table)"),
        "{message}"
    );
}
