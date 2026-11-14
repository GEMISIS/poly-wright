//! A designer's documents: fenced to `docs/`, text only, capped, never
//! through a link, for a panel the run may write, never over a file the
//! run may not replace, and only when what the view draws from them draws;
//! and a panel's spec read as it is.

use serde_json::json;

use super::super::tests::{Fixture, fixture};
use super::*;

/// A Markdown document with one diagram of a dozen nodes in two levels.
pub(crate) const MAP: &str = "# How it fits together\n\nThe app, by layer.\n\n```mermaid\n\
flowchart TD\n  subgraph ui[Interface]\n    A[Shell] --> B[Panels]\n    A --> C[Sidebar]\n  end\n  \
B --> D[Store]\n  C --> D\n  D --> E[Items]\n  D --> F[Kinds]\n  E --> G[Files]\n  \
F --> G\n  G --> H[Landing]\n  H --> I[History]\n  B --> J[Looks]\n  J --> K[Verdicts]\n  \
K --> L[Repairs]\n```\n\nEach arrow is a call.\n";

/// A small diagram, as a whole document.
const SMALL: &str = "# Map\n\n```mermaid\nflowchart TD\n  a --> b\n```\n";

/// The fixture with a designer's desk: it may write the panels `map` and
/// `other`.
fn designer() -> Fixture {
    let f = fixture();
    f.desk(|desk| desk.panels = vec!["map".to_owned(), "other".to_owned()]);
    f
}

/// `write_doc`'s answer to `path` and `text` for the panel `panel`.
fn write(f: &Fixture, panel: &str, path: &str, text: &str) -> (serde_json::Value, bool) {
    f.call(
        DOC_TOOL,
        json!({"path": path, "text": text, "panel": panel}),
    )
}

/// The refusal `write_doc` gives `path` and `text` for `map`: its code and
/// message.
fn refusal(f: &Fixture, path: &str, text: &str) -> (String, String) {
    let (value, error) = write(f, "map", path, text);
    assert!(error, "{value}");
    let error = &value["error"];
    let code = error["code"].as_str().unwrap_or_default().to_owned();
    (
        code,
        error["message"].as_str().unwrap_or_default().to_owned(),
    )
}

/// The run's staged folder.
fn staged(f: &Fixture) -> PathBuf {
    polywright_context::stage::StagedRun::new(f.root(), &f.site.run)
        .dir()
        .to_path_buf()
}

#[test]
fn a_document_is_written_only_under_docs_as_text_of_a_bounded_size() {
    let f = designer();
    for outside in [
        "notes/map.md",
        "map.md",
        "docs/",
        "docs/../src/main.md",
        "/docs/map.md",
        ".polywright/panels/map.md",
    ] {
        let (code, message) = refusal(&f, outside, SMALL);
        assert_eq!(code, "OutOfScope", "{outside}: {message}");
        assert!(message.contains("only under docs/"), "{message}");
    }
    for named in ["docs/map.png", "docs/map", "docs/notes.txt"] {
        let (code, message) = refusal(&f, named, SMALL);
        assert_eq!(code, "SchemaViolation", "{named}");
        assert!(
            message.contains("not a diagram document's name"),
            "{message}"
        );
    }
    let (code, message) = refusal(&f, "docs/map.md", "# Map\u{0}\n");
    assert_eq!(code, "SchemaViolation");
    assert!(message.contains("is not text"), "{message}");
    let big = "a".repeat(MAX_DOC_BYTES + 1);
    let (code, message) = refusal(&f, "docs/map.md", &big);
    assert_eq!(code, "SchemaViolation");
    assert!(message.contains("a document is at most"), "{message}");
    // Nothing was written.
    assert!(!f.workspace.path().join("docs").exists());
    // Tabs, line breaks and a leading "./" are fine; a .mmd file is all
    // Mermaid.
    let text = "flowchart LR\r\n\ta --> b\r\n";
    let (value, error) = write(&f, "map", "./docs/Flow.MMD", text);
    assert!(!error, "{value}");
    assert_eq!(value["path"], "docs/Flow.MMD");
    assert_eq!(value["panel"], "map");
    assert_eq!(
        (value["nodes"].clone(), value["edges"].clone()),
        (json!(2), json!(1))
    );
}

#[test]
fn a_document_is_for_a_panel_the_run_may_write() {
    let f = designer();
    let locked = polywright_core::panel::from_text(&super::super::tests::spec("locked")).unwrap();
    polywright_core::panel::write_panel(f.root(), PanelStorage::Committed, &locked).unwrap();
    for panel in ["locked", "../x", "fresh"] {
        let (value, error) = write(&f, panel, "docs/map.md", SMALL);
        assert!(error, "{value}");
        assert_eq!(value["error"]["code"], "OutOfScope", "{value}");
        let message = value["error"]["message"].as_str().unwrap();
        assert!(
            message.contains("the panels it may change are map, other"),
            "{message}"
        );
    }
    // A new one, when the desk lets it create any.
    f.desk(|desk| {
        desk.panels = Vec::new();
        desk.new_panels = 1;
    });
    let (value, error) = write(&f, "fresh", "docs/map.md", SMALL);
    assert!(!error, "{value}");
    let (value, _) = write(&f, "locked", "docs/map.md", SMALL);
    assert!(
        value["error"]["message"]
            .as_str()
            .unwrap()
            .contains("may change are none, and it may create 1 new panel")
    );
    f.desk(|desk| {
        desk.panels = vec!["map".to_owned()];
        desk.new_panels = 0;
    });
    let (value, _) = write(&f, "fresh", "docs/map.md", SMALL);
    assert!(
        value["error"]["message"]
            .as_str()
            .unwrap()
            .ends_with("and it may create no new panels")
    );
    f.desk(|desk| desk.new_panels = 2);
    let (value, _) = write(&f, "locked", "docs/map.md", SMALL);
    assert!(
        value["error"]["message"]
            .as_str()
            .unwrap()
            .ends_with("and it may create 2 new panels")
    );
}

#[test]
fn a_document_the_request_only_names_is_read_never_replaced() {
    let f = designer();
    let copy = f.workspace.path();
    std::fs::create_dir_all(copy.join("docs")).unwrap();
    std::fs::write(copy.join("docs/architecture.md"), "# The user's notes\n").unwrap();
    let (code, message) = refusal(&f, "docs/architecture.md", SMALL);
    assert_eq!(code, "OutOfScope");
    assert!(
        message.contains("no panel this run may change binds it"),
        "{message}"
    );
    assert!(
        message.contains("items__read_item {\"item\": \"file/docs/architecture.md\"}"),
        "{message}"
    );
    let (value, _) = write(&f, "map", "docs/architecture.md", SMALL);
    assert_eq!(value["error"]["suggestions"][0], "docs/architecture-map.md");
    assert_eq!(own_name("docs/notes", "map"), "docs/notes-map.md");
    // A spec the run wrote in its copy binding it gives it no leave.
    let bound = "panel_id: map\ntitle: Map\nlayout: main\nheader:\n  - component: view.table\n    \
                 bind: { items: [file] }\n  - component: view.text_doc\n    bind: { item: \
                 file/README.md }\ncomponents:\n  - slot: main\n    \
                 component: view.diagram\n    bind: { item: file/docs/architecture.md, asset: \
                 content }\n";
    let file = polywright_core::panel::from_text(bound).unwrap();
    polywright_core::panel::write_panel(copy, PanelStorage::Committed, &file).unwrap();
    let (code, _) = refusal(&f, "docs/architecture.md", SMALL);
    assert_eq!(code, "OutOfScope");
    assert_eq!(
        std::fs::read_to_string(copy.join("docs/architecture.md")).unwrap(),
        "# The user's notes\n"
    );
    // Its own document, again and again.
    for text in [SMALL, MAP] {
        let (value, error) = write(&f, "map", "docs/map.md", text);
        assert!(!error, "{value}");
    }
    assert_eq!(
        std::fs::read_to_string(copy.join("docs/map.md")).unwrap(),
        MAP
    );
    // One the project's own spec of a panel it may change binds.
    polywright_core::panel::write_panel(f.root(), PanelStorage::Committed, &file).unwrap();
    let (value, error) = write(&f, "map", "docs/architecture.md", SMALL);
    assert!(!error, "{value}");
    // One a panel outside its scope binds is still the project's.
    std::fs::write(copy.join("docs/third.md"), "# Third\n").unwrap();
    let named = bound
        .replace("panel_id: map", "panel_id: third")
        .replace("architecture.md", "third.md");
    let file = polywright_core::panel::from_text(&named).unwrap();
    polywright_core::panel::write_panel(f.root(), PanelStorage::Committed, &file).unwrap();
    let (code, _) = refusal(&f, "docs/third.md", SMALL);
    assert_eq!(code, "OutOfScope");
}

#[test]
fn two_writers_one_name_the_first_keeps_it() {
    let f = designer();
    let (value, error) = write(&f, "map", "docs/overview.md", SMALL);
    assert!(!error, "{value}");
    let (value, error) = write(&f, "other", "docs/overview.md", MAP);
    assert!(error, "{value}");
    let message = value["error"]["message"].as_str().unwrap();
    assert!(message.contains("wrote for the panel map"), "{message}");
    assert_eq!(value["error"]["suggestions"][0], "docs/overview-other.md");
    let copy = f.workspace.path();
    assert_eq!(
        std::fs::read_to_string(copy.join("docs/overview.md")).unwrap(),
        SMALL
    );
    let (_, error) = write(&f, "map", "docs/overview.md", MAP);
    assert!(!error);
    // At once, one claim of a name wins; each of many names is kept.
    let staged = staged(&f);
    let owners: Vec<Option<PanelError>> = std::thread::scope(|scope| {
        let claims: Vec<_> = (0..8)
            .map(|at| {
                let staged = &staged;
                scope.spawn(move || claim(staged, "docs/shared.md", &format!("p{at}")))
            })
            .collect();
        claims
            .into_iter()
            .map(|claim| claim.join().unwrap())
            .collect()
    });
    assert_eq!(owners.iter().filter(|owner| owner.is_none()).count(), 1);
    // Each loser read the winner's whole claim.
    let winner = read_mark(&staged, "docs/shared.md").unwrap().panel;
    for refused in owners.iter().flatten() {
        let said = format!("wrote for the panel {winner}");
        assert!(refused.message.contains(&said), "{refused:?}");
    }
    let paths: Vec<String> = (0..16).map(|at| format!("docs/part-{at}.md")).collect();
    std::thread::scope(|scope| {
        for path in &paths {
            let staged = &staged;
            scope.spawn(move || claim(staged, path, "map"));
        }
    });
    for path in &paths {
        let mark = read_mark(&staged, path).unwrap();
        assert_eq!(
            (mark.path.as_str(), mark.panel.as_str()),
            (path.as_str(), "map")
        );
    }
    assert_eq!(read_mark(&staged, "docs/never.md"), None);
}

#[test]
fn a_claim_that_cannot_be_read_is_no_one_s() {
    let f = designer();
    let staged = staged(&f);
    std::fs::create_dir_all(staged.join(DOCS_DIR)).unwrap();
    for (path, held) in [("docs/empty.md", ""), ("docs/odd.md", "not a mark")] {
        std::fs::write(marker(&staged, path), held).unwrap();
        for panel in ["map", "other"] {
            let refused = claim(&staged, path, panel).unwrap();
            assert!(
                refused.message.contains("its claim can't be read"),
                "{refused:?}"
            );
        }
        let (code, message) = refusal(&f, path, SMALL);
        assert_eq!(code, "OutOfScope");
        assert!(message.contains("its claim can't be read"), "{message}");
        assert_eq!(
            std::fs::read_to_string(marker(&staged, path)).unwrap(),
            held
        );
        assert!(!f.workspace.path().join(path).exists());
    }
    // No writer's own file is left behind.
    let left: Vec<_> = std::fs::read_dir(staged.join(DOCS_DIR)).unwrap().collect();
    assert_eq!(left.len(), 2);
}

#[test]
fn a_long_name_is_marked_as_any() {
    let f = designer();
    let path = format!("docs/{}.md", "a".repeat(192));
    assert_eq!(path.len(), 200);
    for text in [SMALL, MAP] {
        let (value, error) = write(&f, "map", &path, text);
        assert!(!error, "{value}");
    }
    assert_eq!(read_mark(&staged(&f), &path).unwrap().panel, "map");
}

#[test]
fn a_mark_that_cannot_be_kept_is_logged_and_the_write_goes_on() {
    let f = designer();
    let staged = staged(&f);
    std::fs::create_dir_all(&staged).unwrap();
    std::fs::write(staged.join(DOCS_DIR), "a file").unwrap();
    let (value, error) = write(&f, "map", "docs/map.md", SMALL);
    assert!(!error, "{value}");
    // Unmarked, it reads as the project's after.
    let (code, _) = refusal(&f, "docs/map.md", SMALL);
    assert_eq!(code, "OutOfScope");
}

#[test]
#[cfg(unix)]
fn nothing_is_written_or_read_through_a_link_out_of_the_copy() {
    let f = designer();
    let copy = f.workspace.path();
    let outside = tempfile::tempdir().unwrap();
    // A docs folder that is a link elsewhere.
    std::os::unix::fs::symlink(outside.path(), copy.join("docs")).unwrap();
    let (code, message) = refusal(&f, "docs/map.md", SMALL);
    assert_eq!(code, "OutOfScope");
    assert!(message.contains("through a link"), "{message}");
    assert!(!outside.path().join("map.md").exists());
    // A file that is a link, in a real folder.
    std::fs::remove_file(copy.join("docs")).unwrap();
    std::fs::create_dir_all(copy.join("docs")).unwrap();
    let target = outside.path().join("target.md");
    std::fs::write(&target, "# Theirs\n").unwrap();
    std::os::unix::fs::symlink(&target, copy.join("docs/map.md")).unwrap();
    let (code, _) = refusal(&f, "docs/map.md", SMALL);
    assert_eq!(code, "OutOfScope");
    assert_eq!(std::fs::read_to_string(&target).unwrap(), "# Theirs\n");
    // A panel's spec that is a link out of the copy is not read: the
    // project's is.
    let spec = super::super::tests::spec("shots");
    let project = polywright_core::panel::from_text(&spec).unwrap();
    polywright_core::panel::write_panel(f.root(), PanelStorage::Committed, &project).unwrap();
    let theirs = outside.path().join("shots.yaml");
    std::fs::write(&theirs, spec.replace("title: Shots", "title: Theirs")).unwrap();
    let panels = copy.join(".polywright/panels");
    std::fs::create_dir_all(&panels).unwrap();
    std::os::unix::fs::symlink(&theirs, panels.join("shots.yaml")).unwrap();
    let (value, error) = f.call(READ_SPEC_TOOL, json!({"panel": "shots"}));
    assert!(!error, "{value}");
    assert!(
        value["spec"].as_str().unwrap().contains("title: Shots"),
        "{value}"
    );
    // A copy that is gone can't be checked.
    let gone = tempfile::tempdir().unwrap().path().to_path_buf();
    assert_eq!(
        confined(&gone, "docs/map.md").unwrap_err().code,
        ErrorCode::MutationNotPermitted
    );
}

#[test]
fn a_document_whose_diagram_does_not_draw_is_refused_with_its_line_and_column() {
    let f = designer();
    let broken = "# Map\n\nIntro.\n\n```mermaid\nflowchart TD\n  A --> B\n  B -->\n```\n";
    let (value, error) = write(&f, "map", "docs/map.md", broken);
    assert!(error, "{value}");
    assert_eq!(value["written"], false);
    assert_eq!(value["next"], FIX_DIAGRAMS);
    let found = &value["errors"][0];
    assert_eq!(found["code"], "ParseError", "{value}");
    // Line 8 of the document: the block's third line.
    assert_eq!(found["where"]["line"], 8, "{value}");
    assert!(found["where"]["column"].as_u64().unwrap() >= 1, "{value}");
    assert_eq!(found["actual"], "B -->", "{value}");
    assert!(!f.workspace.path().join("docs/map.md").exists());
    // A diagram with no node draws nothing, and says so.
    let empty = "# Map\n\n```mermaid\nflowchart TD\n```\n";
    let (value, error) = write(&f, "map", "docs/map.md", empty);
    assert!(error, "{value}");
    assert_eq!(
        value["errors"][0]["message"],
        crate::run_docs::DRAWS_NOTHING
    );
    assert_eq!(value["errors"][0]["where"]["line"], 4, "{value}");
    // A second diagram that does not parse is refused too.
    let second = format!("{SMALL}\n```mermaid\nflowchart TD\n  c -->\n```\n");
    let (value, error) = write(&f, "map", "docs/map.md", &second);
    assert!(error, "{value}");
    assert_eq!(value["errors"][0]["where"]["line"], 10, "{value}");
}

#[test]
fn a_text_with_no_diagram_in_it_is_no_diagram_s_document() {
    let f = designer();
    let wrapped = format!("````markdown\n{SMALL}````\n");
    for text in ["# Map\n\nJust words.\n", wrapped.as_str()] {
        let (code, message) = refusal(&f, "docs/map.md", text);
        assert_eq!(code, "SchemaViolation", "{text:?}");
        assert_eq!(message, format!("docs/map.md {NO_DIAGRAM}"));
    }
    // Mermaid alone, with no fence, is what the view draws: fine.
    let (value, error) = write(&f, "map", "docs/map.md", "flowchart TD\n  a --> b\n");
    assert!(!error, "{value}");
}

#[test]
fn a_clean_document_is_written_in_the_copy_and_a_diagram_panel_binds_it() {
    let f = designer();
    let (value, error) = write(&f, "map", "docs/map.md", MAP);
    assert!(!error, "{value}");
    assert_eq!(value["written"], true);
    assert_eq!(
        (value["nodes"].clone(), value["edges"].clone()),
        (json!(12), json!(13))
    );
    assert_eq!(
        value["next"],
        format!("{BIND_IT} `bind: {{item: file/docs/map.md, asset: content}}`.")
    );
    let copy = f.workspace.path();
    assert_eq!(
        std::fs::read_to_string(copy.join("docs/map.md")).unwrap(),
        MAP
    );
    assert!(!f.root().join("docs/map.md").exists(), "the project waits");
    // The panel that shows it checks and is written, though the document
    // is only in the run's copy, bound directly or by name.
    let spec = "panel_id: map\ntitle: Map\nlayout: diagram\ncomponents:\n  - slot: diagram\n    component: view.diagram\n    bind: { item: file/docs/map.md, asset: content }\n    controllers: [ctl.navigate]\n";
    let by_name = "panel_id: map\ntitle: Map\nlayout: diagram\nbindings:\n  doc: { item: file/docs/map.md, asset: content }\ncomponents:\n  - slot: diagram\n    component: view.diagram\n    bind: doc\n";
    for spec in [spec, by_name] {
        let (checked, error) = f.call("check_panel_spec", json!({"spec": spec}));
        assert!(!error, "{checked}");
        assert_eq!(checked["errors"], json!([]), "{checked}");
    }
    let (written, error) = f.call("write_panel_spec", json!({"spec": spec}));
    assert!(!error, "{written}");
    // One it never wrote is no file of the project.
    let missing = spec.replace("docs/map.md", "docs/other.md");
    let (checked, _) = f.call("check_panel_spec", json!({"spec": missing}));
    assert_eq!(
        checked["errors"][0]["code"], "BindingUnresolvable",
        "{checked}"
    );
    // A diagram bound to a document of the copy that does not draw is
    // refused, saying where, bound directly or by name.
    std::fs::write(copy.join("docs/map.md"), "# Map\n\nNo diagram.\n").unwrap();
    for spec in [spec, by_name] {
        let (checked, _) = f.call("check_panel_spec", json!({"spec": spec}));
        let found = &checked["errors"][0];
        assert_eq!(found["code"], "ParseError", "{checked}");
        let message = found["message"].as_str().unwrap();
        assert!(
            message.starts_with("the diagram in docs/map.md can't be drawn: line 1"),
            "{message}"
        );
        assert_eq!(found["where"]["component"], "diagram", "{checked}");
    }
    // A run with no copy writes no document.
    f.desk(|desk| {
        desk.panels = vec!["map".to_owned()];
        desk.workspace = None;
    });
    let (code, _) = refusal(&f, "docs/map.md", MAP);
    assert_eq!(code, "MutationNotPermitted");
}

#[test]
fn a_document_that_cannot_be_written_is_refused() {
    let f = designer();
    std::fs::write(f.workspace.path().join("docs"), "a file").unwrap();
    let (code, _) = refusal(&f, "docs/map.md", SMALL);
    assert_eq!(code, "MutationNotPermitted");
}

#[test]
fn a_writer_reads_a_panel_s_spec_as_it_is() {
    let f = designer();
    let project = polywright_core::panel::from_text(&super::super::tests::spec("shots")).unwrap();
    polywright_core::panel::write_panel(f.root(), PanelStorage::Local, &project).unwrap();
    let (value, error) = f.call(READ_SPEC_TOOL, json!({"panel": "shots"}));
    assert!(!error, "{value}");
    assert_eq!(value["path"], ".polywright/local/panels/shots.yaml");
    assert!(value["spec"].as_str().unwrap().contains("panel_id: shots"));
    // As the run last wrote it, once it has.
    let mine = super::super::tests::spec("shots").replace("title: Shots", "title: Mine");
    let copy = f.workspace.path();
    let path = panel::panel_path(copy, PanelStorage::Committed, "shots");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, &mine).unwrap();
    let (value, _) = f.call(READ_SPEC_TOOL, json!({"panel": "shots"}));
    assert_eq!(value["spec"], mine.as_str());
    assert_eq!(value["path"], ".polywright/panels/shots.yaml");
    let (value, error) = f.call(READ_SPEC_TOOL, json!({"panel": "never"}));
    assert!(error);
    assert_eq!(value["error"]["code"], "BindingUnresolvable");
    let (value, error) = f.call(READ_SPEC_TOOL, json!({"panel": "../x"}));
    assert!(error);
    assert_eq!(value["error"]["code"], "SchemaViolation");
    // With no copy, the project's.
    f.desk(|desk| {
        desk.panels = vec!["map".to_owned()];
        desk.workspace = None;
    });
    let (value, _) = f.call(READ_SPEC_TOOL, json!({"panel": "shots"}));
    assert!(value["spec"].as_str().unwrap().contains("title: Shots"));
}

#[test]
fn arguments_that_do_not_fit_are_refused_before_anything_is_read() {
    let f = designer();
    let run = Run::open(&f.site).unwrap();
    let wrong = write_doc(&run, &json!({"path": 1})).unwrap_err();
    assert_eq!(wrong.code, ErrorCode::SchemaViolation);
    let wrong = read_panel_spec(&run, &json!({})).unwrap_err();
    assert_eq!(wrong.code, ErrorCode::SchemaViolation);
}

#[test]
fn a_fix_to_the_document_alone_is_looked_at_again() {
    use crate::look_desk::{self, Judged, LookVerdict, Standing};
    let f = designer();
    let (_, error) = write(&f, "map", "docs/map.md", SMALL);
    assert!(!error);
    let spec = "panel_id: map\ntitle: Map\nlayout: diagram\ncomponents:\n  - slot: diagram\n    component: view.diagram\n    bind: { item: file/docs/map.md, asset: content }\n";
    let (written, error) = f.call("write_panel_spec", json!({"spec": spec}));
    assert!(!error, "{written}");
    let work = f.workspace.path();
    let text = std::fs::read_to_string(work.join(".polywright/panels/map.yaml")).unwrap();
    let docs = crate::run_docs::RunDocs::new(work);
    let key = docs.look_key(&text);
    // Its look found a blocker in the diagram.
    let mut verdict = LookVerdict::unjudged(&key, "x");
    verdict.judged = Judged::Repair;
    verdict.problems = vec![crate::look_desk::tests::found("Two nodes overlap.")];
    look_desk::write_verdict(work, "map", &verdict);
    assert!(matches!(
        look_desk::standing(work, "map", &key),
        Standing::Unrepaired(_)
    ));
    let (again, _) = f.call("write_panel_spec", json!({"spec": spec}));
    assert_eq!(again["next"], super::super::look::STILL_BLOCKED, "{again}");
    // The document alone is fixed: the panel is no longer the one looked at.
    let fixed = "# Map\n\n```mermaid\nflowchart LR\n  a --> b\n```\n";
    let (_, error) = write(&f, "map", "docs/map.md", fixed);
    assert!(!error);
    let now = docs.look_key(&text);
    assert_ne!(now, key);
    assert!(matches!(
        look_desk::standing(work, "map", &now),
        Standing::Unlooked { .. }
    ));
    let (again, _) = f.call("write_panel_spec", json!({"spec": spec}));
    assert_eq!(again["next"], super::super::look::LOOK_AGAIN, "{again}");
    // Asked again, it is a new look, its second: for what it is now.
    let run = Run::open(&f.site).unwrap();
    let args = json!({"panel": "map", "brief": "The map."});
    super::super::look::look_panel(&run, &args, std::time::Duration::from_millis(1)).unwrap();
    // (Unanswered in time here, it is answered for what it is now.)
    let answered = look_desk::read_verdict(work, "map").unwrap();
    assert_eq!(answered.hash, now);
    assert_eq!(answered.round, 2);
}
