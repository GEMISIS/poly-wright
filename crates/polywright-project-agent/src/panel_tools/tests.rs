//! Tests for [`super`]: the structured tools on a real workspace, checked
//! by PolyWright's real panel check (the catalog, and transforms' inline
//! tests in the wasm sandbox), and used by its smoke test.

use polywright_context::testing::Seed;
use std::collections::BTreeMap;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use polywright_core::panel::PanelStorage;
use polywright_core::pipe_status::AgentState;
use polywright_core::store::FsStateStore;
use serde_json::{Value, json};

use super::*;

/// The wasm runner the tests share.
fn runner() -> &'static pipeui_wasm::WasmRunner {
    static RUNNER: OnceLock<pipeui_wasm::WasmRunner> = OnceLock::new();
    RUNNER.get_or_init(|| pipeui_wasm::WasmRunner::new(pipeui_wasm::RunnerOptions::default()))
}

/// PolyWright's own panel check.
fn real() -> PanelValidator {
    Arc::new(|doc: &Value, assets: &dyn pipeui_core::host::AssetReader| {
        pipeui_core::check(
            doc,
            &polywright_core::pipe_catalog::catalog(),
            assets,
            Some(runner()),
        )
    })
}

/// A workspace and project in a temporary folder, the project with the
/// kinds of [`crate::panel_item_editor`]'s tests and its agent ready.
pub(crate) struct Rig {
    _temp: tempfile::TempDir,
    pub(crate) site: CheckSite,
    validate: PanelValidator,
}

impl Rig {
    pub(crate) fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let site = CheckSite {
            work: temp.path().join("work"),
            project: temp.path().join("project"),
            storage: PanelStorage::Committed,
            look_wait: Duration::ZERO,
        };
        let store = FsStateStore::new(&site.project);
        std::fs::create_dir_all(store.dir()).unwrap();
        for kind in crate::panel_item_editor::tests::kinds().kinds() {
            if !polywright_core::kind::KindCatalog::is_core(kind.id.as_str()) {
                store.save_kind(kind).unwrap();
            }
        }
        // A note a character's spells may link to.
        let note = serde_json::from_value(json!({"id": "frost", "kind": "note"})).unwrap();
        store.save_item(&note).unwrap();
        let agents = BTreeMap::from([("artist".to_string(), AgentState::Ready)]);
        crate::panel_smoke::write_agents(&site.work, &agents);
        Self {
            _temp: temp,
            site,
            validate: real(),
        }
    }

    /// The answer to the tool `name` with `args`.
    fn call(&self, name: &str, args: Value) -> (String, bool) {
        call(&self.validate, &self.site, None, name, &args).unwrap()
    }

    /// The answer to the tool `name` with `args`, a whole panel with
    /// nothing else left used as the smoke test uses it.
    pub(crate) fn using(&self, name: &str, args: Value) -> String {
        let runner: &dyn pipeui_core::host::TransformRunner = runner();
        let (text, error) = call(&self.validate, &self.site, Some(runner), name, &args).unwrap();
        assert!(!error, "{name}: {text}");
        text
    }

    /// The answer, which must not be an error.
    pub(crate) fn ok(&self, name: &str, args: Value) -> String {
        let (text, error) = self.call(name, args);
        assert!(!error, "{name}: {text}");
        text
    }

    /// The answer, which must be an error.
    pub(crate) fn refused(&self, name: &str, args: Value) -> String {
        let (text, error) = self.call(name, args);
        assert!(error, "{name}: {text}");
        text
    }

    /// The panel `panel`'s document.
    pub(crate) fn doc(&self, panel: &str) -> Value {
        let site = Site {
            check: &self.site,
            validate: &self.validate,
            runner: None,
        };
        site.read(panel).unwrap().unwrap()
    }

    /// The panel check's errors on `panel` (its transforms' tests run).
    fn errors(&self, panel: &str) -> Vec<String> {
        let site = Site {
            check: &self.site,
            validate: &self.validate,
            runner: None,
        };
        let doc = self.doc(panel);
        let report = site.report(panel, &doc);
        report
            .errors
            .iter()
            .map(|d| crate::panel_edit::said(&doc, d))
            .collect()
    }

    /// PolyWright's whole check of `panel`, smoke test included.
    pub(crate) fn checked(&self, panel: &str, title: &str) -> (String, bool) {
        let asked = json!({"id": panel, "title": title, "description": "A panel."});
        crate::panel_check::check(&self.validate, Some(runner()), &self.site, &asked)
    }
}

#[test]
fn an_item_editor_is_built_whole_in_one_call_and_works() {
    let rig = Rig::new();
    let text = rig.ok(
        ITEM_EDITOR,
        json!({
            "panel": "cast", "kind": "character", "section": "roster",
            "editors": ["form", "raster", "tile_grid", "lanes"], "agent": "artist",
            "columns": [{"key": "name", "label": "Name"}]
        }),
    );
    assert!(
        text.starts_with("Done: built the character editor roster.\npanel cast"),
        "{text}"
    );
    assert!(text.contains("No errors."), "{text}");
    let doc = rig.doc("cast");
    assert_eq!(doc["edits"], json!(["character"]));
    assert_eq!(doc["sinks"]["roster-make-again"]["agent"], "artist");
    // Its form's picker of linked spells lists the project's notes.
    assert!(
        doc.to_string().contains("\"items\":{\"note\":[\"frost\"]}"),
        "{doc}"
    );
    // It checks as PolyWright checks a panel that lands, and works when used.
    let (report, error) = rig.checked("cast", "Cast");
    assert!(!error, "{report}");
    // A second editor of the same kind beside it, a table of the kind with
    // its own assets already there.
    rig.ok(ITEM_EDITOR, json!({"panel": "cast", "kind": "character", "section": "pick", "editors": ["form"], "list": "select"}));
    assert_eq!(rig.doc("cast")["edits"], json!(["character"]));
    let (report, error) = rig.checked("cast", "Cast");
    assert!(!error, "{report}");
    // Its section's names are taken now.
    let again = rig.refused(
        ITEM_EDITOR,
        json!({"panel": "cast", "kind": "character", "section": "roster", "editors": ["form"]}),
    );
    assert!(again.contains("already"), "{again}");
    assert!(
        rig.refused(ITEM_EDITOR, json!({"panel": "cast"}))
            .starts_with("panel_item_editor: ")
    );
    assert!(
        rig.refused(
            ITEM_EDITOR,
            json!({"panel": "cast", "kind": "monster", "section": "m", "editors": ["form"]})
        )
        .contains("no kind")
    );
}

#[test]
fn an_animation_editor_checks_clean_and_works() {
    let rig = Rig::new();
    let text = rig.ok(
        ITEM_EDITOR,
        json!({"panel": "heroes", "kind": "hero", "section": "moves",
               "editors": ["form", "animation"], "agent": "artist"}),
    );
    assert!(text.contains("No errors."), "{text}");
    let (report, error) = rig.checked("heroes", "Heroes");
    assert!(!error, "{report}");
}

#[test]
fn an_asset_of_the_same_name_but_other_content_is_never_overwritten() {
    let rig = Rig::new();
    crate::tests::designer::put(
        &rig.site.work,
        ".polywright/panels/cast/transforms/saved.js",
        "// mine",
    );
    let refused = rig.refused(
        ITEM_EDITOR,
        json!({"panel": "cast", "kind": "character", "section": "r", "editors": ["raster"]}),
    );
    assert!(
        refused.contains("transforms/saved.js is in the panel's folder already"),
        "{refused}"
    );
}

#[test]
fn a_recipe_is_made_into_the_panel_or_one_of_its_sections() {
    let rig = Rig::new();
    let text = rig.ok(FROM_RECIPE, json!({"panel": "logs", "recipe": "log-tail", "params": {"title": "Server log", "path": "logs/server.log"}}));
    assert!(
        text.starts_with("Done: made logs from the recipe log-tail."),
        "{text}"
    );
    let doc = rig.doc("logs");
    assert_eq!(
        (doc["id"].as_str(), doc["title"].as_str()),
        (Some("logs"), Some("Server log"))
    );
    assert_eq!(doc["sources"]["app-log"]["path"], "logs/server.log");
    assert!(
        rig.site
            .work
            .join(".polywright/panels/logs/transforms/tail.js")
            .exists()
    );
    // Whole again: it has its parts already.
    let refused = rig.refused(FROM_RECIPE, json!({"panel": "logs", "recipe": "checklist"}));
    assert!(refused.contains("has its parts already"), "{refused}");
    // As a section: namespaced, under the root.
    let text = rig.ok(
        FROM_RECIPE,
        json!({"panel": "logs", "recipe": "checklist", "section": "todo"}),
    );
    assert!(
        text.starts_with("Done: made the recipe the section todo."),
        "{text}"
    );
    assert!(
        rig.refused(OUTLINE, json!({"panel": "logs", "section": "todo"}))
            .contains("no sections")
    );
    let doc = rig.doc("logs");
    assert!(doc["transforms"]["todo-add-item"].is_object(), "{doc}");
    let errors = rig.errors("logs");
    assert!(errors.is_empty(), "{errors:?}");
    // A recipe there isn't, or values it doesn't take.
    assert!(
        rig.refused(FROM_RECIPE, json!({"panel": "x", "recipe": "nope"}))
            .contains("the recipes are: ")
    );
    assert!(
        rig.refused(
            FROM_RECIPE,
            json!({"panel": "x", "recipe": "log-tail", "params": {"colour": 1}})
        )
        .contains("takes no")
    );
}

#[test]
fn a_recipe_s_asset_that_clashes_is_kept_under_its_section_s_name() {
    let rig = Rig::new();
    rig.ok(
        FROM_RECIPE,
        json!({"panel": "art", "recipe": "sprite-editor"}),
    );
    // tile-map keeps its own saved.js, the sprite editor's: no clash.
    rig.ok(
        FROM_RECIPE,
        json!({"panel": "art", "recipe": "tile-map", "section": "map"}),
    );
    crate::tests::designer::put(
        &rig.site.work,
        ".polywright/panels/art/transforms/checklist.js",
        "// another",
    );
    rig.ok(
        FROM_RECIPE,
        json!({"panel": "art", "recipe": "checklist", "section": "todo"}),
    );
    let doc = rig.doc("art");
    assert_eq!(
        doc["transforms"]["todo-add-item"]["src"],
        "transforms/todo-checklist.js"
    );
    assert!(
        rig.site
            .work
            .join(".polywright/panels/art/transforms/todo-checklist.js")
            .exists()
    );
    let errors = rig.errors("art");
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn a_file_that_isn_t_a_panel_is_started_again_only_from_a_recipe() {
    let rig = Rig::new();
    crate::tests::designer::put(&rig.site.work, ".polywright/panels/broken.json", "{");
    let refused = rig.refused(OUTLINE, json!({"panel": "broken"}));
    assert!(refused.contains("isn't a panel document"), "{refused}");
    rig.refused(ADD, json!({"panel": "broken", "role": "element", "id": "t", "node": {"kind": "text", "text": "x"}}));
    rig.ok(
        FROM_RECIPE,
        json!({"panel": "broken", "recipe": "file-explorer"}),
    );
    // A whole answer in the file is read as its document.
    let whole = json!({"id": "w", "title": "W", "pipeui": {"pipeui": 1, "id": "w", "title": "W", "ui": {"kind": "text", "text": "Hi"}}});
    crate::tests::designer::put(
        &rig.site.work,
        ".polywright/panels/w.json",
        &whole.to_string(),
    );
    assert!(
        rig.ok(OUTLINE, json!({"panel": "w"}))
            .starts_with("panel w \"W\"\nui:\n  text \"Hi\"")
    );
}

#[test]
fn edits_by_id_are_checked_before_they_are_written() {
    let rig = Rig::new();
    let add =
        |id: &str, node: Value| json!({"panel": "p", "role": "element", "id": id, "node": node});
    let text = rig.ok(ADD, add("hello", json!({"kind": "text", "text": "Hello"})));
    assert!(text.contains("text hello \"Hello\""), "{text}");
    rig.ok(ADD, add("go", json!({"kind": "button", "label": "Go"})));
    rig.ok(ADD, json!({"panel": "p", "role": "transform", "id": "say", "node": {
        "kind": "builtin", "name": "template", "in": {"in": "application/json"}, "out": {"out": "text/plain"},
        "config": {"template": "Clicked"}}}));
    rig.ok(
        CONNECT,
        json!({"panel": "p", "from": "go.click", "to": "hello.value", "via": ["say"]}),
    );
    // A pipe whose types don't meet is refused, and the file is as it was.
    let before = rig.doc("p");
    let refused = rig.refused(
        CONNECT,
        json!({"panel": "p", "from": "hello.value", "to": "go.click"}),
    );
    assert!(
        refused.starts_with("Refused: the panel is as it was."),
        "{refused}"
    );
    assert!(
        refused.contains("the pipe hello.value -> go.click"),
        "{refused}"
    );
    assert_eq!(rig.doc("p"), before);
    assert!(
        rig.ok(NODE, json!({"panel": "p", "id": "go"}))
            .contains("\"label\": \"Go\"")
    );
    assert!(
        rig.ok(NODE, json!({"panel": "p", "id": "say"}))
            .contains("\"template\"")
    );
    assert!(
        rig.refused(NODE, json!({"panel": "p", "id": "nope"}))
            .contains("no element, node or schema nope")
    );
    assert!(
        rig.refused(NODE, json!({"panel": "q", "id": "x"}))
            .contains("has no file yet")
    );
    assert!(
        rig.refused(OUTLINE, json!({"panel": "q"}))
            .contains("has no file yet")
    );
    rig.ok(
        PATCH,
        json!({"panel": "p", "id": "go", "set": {"label": "Go now"}}),
    );
    rig.ok(
        DISCONNECT,
        json!({"panel": "p", "from": "go.click", "to": "hello.value"}),
    );
    let text = rig.ok(REMOVE, json!({"panel": "p", "id": "say"}));
    assert!(text.starts_with("Done: removed say."), "{text}");
    assert!(text.contains("Warnings:\n- unused on "), "{text}");
    assert!(
        rig.refused(
            ADD,
            json!({"panel": "Bad Id", "role": "element", "id": "x", "node": {}})
        )
        .contains("not a panel id")
    );
}

#[test]
fn an_answer_lists_a_dozen_problems_at_most() {
    let doc = json!({"pipeui": 1, "id": "p", "title": "P", "ui": {"kind": "column"}});
    let mut report = pipeui_core::Report::new();
    for n in 0..14 {
        report.error(
            pipeui_core::Diagnostic::new(
                pipeui_core::Code::BadValue,
                "/ui",
                format!("problem {n}"),
            )
            .with_hint("fix it"),
        );
    }
    let text = answer(&doc, &report, None);
    assert!(
        text.contains("- bad-value on the root element: problem 0 (fix it)"),
        "{text}"
    );
    assert!(text.ends_with("- and 2 more"), "{text}");
    // Within a section, only its own.
    assert!(answer(&doc, &report, Some("list")).ends_with("No errors."));
}

#[test]
fn a_panel_is_built_in_sections_each_held_to_its_own_then_joined() {
    let rig = Rig::new();
    rig.ok(ADD, json!({"panel": "studio", "role": "element", "id": "title", "node": {"kind": "text", "text": "Studio", "style": "title"}}));
    let sections = json!([
        {"id": "cast", "purpose": "Pick a character and edit it.", "exports": ["cast-open.item"]},
        {"id": "note", "purpose": "Say what is open.", "uses": ["cast-open.item"], "container": "card"}
    ]);
    let text = rig.ok(SECTIONS, json!({"panel": "studio", "sections": sections}));
    assert!(
        text.contains("split the panel into the sections cast, note"),
        "{text}"
    );
    assert!(text.contains("\"id\": \"studio-note\""), "{text}");
    let brief = std::fs::read_to_string(
        rig.site
            .work
            .join(panel_sections::brief_file("studio", "note")),
    )
    .unwrap();
    assert!(
        brief.contains("such as a form's items or a text's value): cast-open.item"),
        "{brief}"
    );
    // While they are built, the whole panel is not changed.
    let busy = rig.refused(
        ADD,
        json!({"panel": "studio", "role": "element", "id": "x", "node": {"kind": "text"}}),
    );
    assert_eq!(busy, crate::panel_edit::BUILDING);
    // Declaring them again is fine while none is done.
    rig.ok(SECTIONS, json!({"panel": "studio", "sections": sections}));
    // Each section builds its own.
    rig.ok(
        ITEM_EDITOR,
        json!({"panel": "studio", "kind": "character", "section": "cast", "editors": ["form"]}),
    );
    let note = |args: Value| {
        let mut args = args;
        args["panel"] = json!("studio");
        args["section"] = json!("note");
        args
    };
    let outside = rig.refused(
        ADD,
        note(
            json!({"role": "element", "id": "cast-x", "parent": "note", "node": {"kind": "text"}}),
        ),
    );
    assert!(outside.contains("outside your section note"), "{outside}");
    rig.refused(
        ADD,
        note(json!({"role": "source", "id": "x", "node": {"kind": "state", "key": "k"}})),
    );
    rig.ok(ADD, note(json!({"role": "element", "id": "note-open", "parent": "note", "node": {"kind": "text", "text": "Nothing open"}})));
    rig.ok(ADD, note(json!({"role": "transform", "id": "note-say", "node": {
        "kind": "builtin", "name": "template", "in": {"in": "application/json"}, "out": {"out": "text/plain"},
        "config": {"template": "Open: {{key}}"}}})));
    let crossing = rig.refused(
        CONNECT,
        note(json!({"from": "cast-open.rows", "to": "note-open.value"})),
    );
    assert!(crossing.contains("leaves your section note"), "{crossing}");
    rig.ok(
        CONNECT,
        note(json!({"from": "cast-open.item", "to": "note-open.value", "via": ["note-say"]})),
    );
    rig.refused(
        DISCONNECT,
        note(json!({"from": "cast-open.rows", "to": "cast-list.value"})),
    );
    rig.refused(
        PATCH,
        note(json!({"id": "cast-list", "set": {"empty": "x"}})),
    );
    rig.ok(PATCH, note(json!({"id": "note", "set": {"title": "Open"}})));
    assert!(
        rig.refused(REMOVE, note(json!({"id": "note"})))
            .contains("your section's own element")
    );
    rig.refused(REMOVE, note(json!({"id": "cast-list"})));
    let mine = rig.ok(OUTLINE, note(json!({})));
    assert!(
        mine.contains("text note-open") && !mine.contains("cast-list"),
        "{mine}"
    );
    assert!(
        rig.refused(OUTLINE, json!({"panel": "studio", "section": "elsewhere"}))
            .contains("no section")
    );
    // Each one's submission is judged, then it is done.
    let judged = |section: &str| {
        let submission = json!({"panel": "studio", "section": section, "notes": ""}).to_string();
        rig.call(VALIDATE_SECTION, json!({"submission": submission}))
    };
    assert_eq!(judged("note"), (json!({"ok": true}).to_string(), false));
    assert_eq!(judged("cast"), (json!({"ok": true}).to_string(), false));
    // Once one is done, the sections stay.
    let fixed = rig.refused(SECTIONS, json!({"panel": "studio", "sections": sections}));
    assert!(fixed.contains("built already"), "{fixed}");
    let text = rig.ok(ASSEMBLE, json!({"panel": "studio"}));
    assert!(
        text.starts_with("Every section is joined.\npanel studio"),
        "{text}"
    );
    rig.ok(
        PATCH,
        json!({"panel": "studio", "id": "title", "set": {"text": "The studio"}}),
    );
    let (report, error) = rig.checked("studio", "Studio");
    assert!(!error, "{report}");
}

#[test]
fn a_section_that_isn_t_done_is_sent_back_and_joining_says_what_is_left() {
    let rig = Rig::new();
    let sections = json!([
        {"id": "a", "purpose": "A.", "exports": ["a-src.value"]},
        {"id": "b", "purpose": "B.", "uses": ["a-src.value"]}
    ]);
    rig.ok(SECTIONS, json!({"panel": "p", "sections": sections}));
    // A section's file left with an error of its own (an edit never brings
    // one, but a file can have one).
    let mut doc = rig.doc("p");
    doc["transforms"] = json!({"b-t": {"kind": "js", "src": "transforms/none.js"}});
    crate::tests::designer::put(
        &rig.site.work,
        ".polywright/panels/p.json",
        &doc.to_string(),
    );
    let judged = |submission: Value| {
        rig.call(
            VALIDATE_SECTION,
            json!({"submission": submission.to_string()}),
        )
    };
    let (verdict, _) = judged(json!({"panel": "p", "section": "a"}));
    assert!(
        verdict.contains("section a offers a-src.value, but has no a-src"),
        "{verdict}"
    );
    let (verdict, _) = judged(json!({"panel": "p", "section": "b"}));
    assert!(
        verdict.contains("section b was to use a-src.value"),
        "{verdict}"
    );
    assert!(verdict.contains("on b-t"), "{verdict}");
    // Each section's refusals are counted apart.
    let work = &rig.site.work;
    let counted = |section: &str| crate::refusals::read(work, "p", Some(section)).map(|r| r.count);
    assert_eq!((counted("a"), counted("b")), (Some(1), Some(1)));
    judged(json!({"panel": "p", "section": "b"}));
    assert_eq!(counted("b"), Some(2));
    let (verdict, _) = judged(json!({"oops": 1}));
    assert_eq!(
        verdict,
        json!({"ok": false, "reason": SECTION_ANSWER}).to_string()
    );
    let (verdict, _) = judged(json!({"panel": "q", "section": "a"}));
    assert!(verdict.contains("has no file yet"), "{verdict}");
    rig.ok(ADD, json!({"panel": "solo", "role": "element", "id": "t", "node": {"kind": "text", "text": "x"}}));
    let (verdict, _) = judged(json!({"panel": "solo", "section": "a"}));
    assert!(verdict.contains("has no sections"), "{verdict}");
    let (verdict, _) = judged(json!({"panel": "p", "section": "z"}));
    assert!(
        verdict.contains("the panel has no section") && verdict.contains("its sections are: a, b"),
        "{verdict}"
    );
    let text = rig.ok(ASSEMBLE, json!({"panel": "p"}));
    assert!(
        text.starts_with("Left to fix where the sections meet:\n- section a was not finished"),
        "{text}"
    );
    // A panel with no sections has nothing to join.
    assert!(
        rig.ok(ASSEMBLE, json!({"panel": "solo"}))
            .starts_with("The panel has no sections: nothing to join.")
    );
    assert!(
        rig.refused(ASSEMBLE, json!({"panel": "none"}))
            .contains("has no file yet")
    );
    assert!(
        rig.refused(SECTIONS, json!({"panel": "p", "sections": 3}))
            .starts_with("panel_sections: ")
    );
    assert!(
        rig.refused(
            SECTIONS,
            json!({"panel": "solo", "sections": [{"id": "x"}]})
        )
        .contains("at least two")
    );
}

#[test]
fn a_plan_or_lock_that_can_t_be_kept_is_said() {
    let rig = Rig::new();
    // A file where the plan's folder goes.
    crate::tests::designer::put(&rig.site.work, ".polywright/local/panel-build/p", "x");
    let refused = rig.refused(
        ADD,
        json!({"panel": "p", "role": "element", "id": "t", "node": {"kind": "text"}}),
    );
    assert!(refused.contains("can't be locked"), "{refused}");
    // A folder where the lock goes.
    std::fs::create_dir_all(rig.site.work.join(".polywright/local/panel-build/q/.lock")).unwrap();
    let refused = rig.refused(
        ADD,
        json!({"panel": "q", "role": "element", "id": "t", "node": {"kind": "text"}}),
    );
    assert!(refused.contains("can't be locked"), "{refused}");
    let rig = Rig::new();
    rig.ok(
        ADD,
        json!({"panel": "p", "role": "element", "id": "t", "node": {"kind": "text", "text": "x"}}),
    );
    crate::tests::designer::put(
        &rig.site.work,
        ".polywright/local/panel-build/p/sections",
        "x",
    );
    let sections = json!([{"id": "a", "purpose": "A."}, {"id": "b", "purpose": "B."}]);
    let refused = rig.refused(SECTIONS, json!({"panel": "p", "sections": sections}));
    assert!(
        refused.contains("sections/a.md can't be written"),
        "{refused}"
    );
    // Nothing of the split was kept.
    assert_eq!(
        rig.doc("p")["ui"]["children"].as_array().map(Vec::len),
        Some(1)
    );
    assert!(
        rig.ok(ASSEMBLE, json!({"panel": "p"}))
            .starts_with("The panel has no sections")
    );
}

#[test]
fn a_file_or_asset_that_can_t_be_written_is_said() {
    let rig = Rig::new();
    // The panel's file is a folder.
    std::fs::create_dir_all(rig.site.work.join(".polywright/panels/p.json/x")).unwrap();
    let refused = rig.refused(
        FROM_RECIPE,
        json!({"panel": "p", "recipe": "file-explorer"}),
    );
    assert!(
        refused.contains("the panel's file can't be written"),
        "{refused}"
    );
    crate::tests::designer::put(&rig.site.work, ".polywright/panels/q/transforms", "x");
    let refused = rig.refused(FROM_RECIPE, json!({"panel": "q", "recipe": "log-tail"}));
    assert!(
        refused.contains("transforms/tail.js can't be written"),
        "{refused}"
    );
}

#[test]
fn the_tools_are_listed_and_given_to_the_stages_that_build() {
    let names: Vec<String> = specs()
        .iter()
        .map(|spec| spec["name"].as_str().unwrap_or_default().to_string())
        .collect();
    assert_eq!(names, TOOLS);
    assert!(TOOLS.iter().all(|tool| serves(tool)));
    assert!(!serves("check_panel"));
    let rig = Rig::new();
    assert_eq!(
        call(&rig.validate, &rig.site, None, "check_panel", &json!({})),
        None
    );
    // The parts come first, where a builder looks first.
    assert_eq!(
        tool_names("s")[..2],
        ["s__panel_item_editor", "s__panel_block"]
    );
    let mut graph = json!({"stages": [
        {"name": "build", "tools": []},
        {"name": PLAN_STAGE, "tools": ["read_file"]},
        {"name": SECTION_STAGE, "tools": []},
        {"name": polywright_backend::tools::PANEL_BUILDER_STAGE, "tools": []},
        {"name": "check"}
    ]});
    with_panel_tools(&mut graph, "pw");
    assert_eq!(graph["tool_permissions"]["pw__panel_sections"], "allow");
    let tools = |index: usize| graph["stages"][index]["tools"].clone();
    assert_eq!(tools(0), json!([]));
    assert_eq!(tools(1)[0], "read_file");
    // Each building stage is given the parts before the edits by id.
    for index in [1, 2, 3] {
        let names = tools(index);
        let at = |tool: &str| {
            names
                .as_array()
                .unwrap()
                .iter()
                .position(|t| t == &json!(format!("pw__{tool}")))
        };
        assert!(at(ITEM_EDITOR).is_some(), "{names}");
        assert!(
            at(ITEM_EDITOR) < at(BLOCK) && at(BLOCK) < at(ADD),
            "{names}"
        );
    }
    // The planner and section builders read the format's topics too; the
    // finisher is given them with the check.
    for index in [1, 2] {
        assert!(
            tools(index)
                .as_array()
                .unwrap()
                .contains(&json!("pw__read_guide"))
        );
        assert_eq!(
            graph["stages"][index]["tool_routing"]["tool_regions"]["pw__read_guide"],
            crate::panel_check::GUIDES_REGION
        );
    }
    assert!(
        !tools(3)
            .as_array()
            .unwrap()
            .contains(&json!("pw__read_guide"))
    );
    assert!(
        tools(1)
            .as_array()
            .unwrap()
            .contains(&json!("pw__panel_sections"))
    );
    assert_eq!(
        graph["stages"][1]["tool_routing"]["tool_regions"]["pw__panel_sections"],
        PLAN_REGION
    );
    assert_eq!(
        graph["stages"][2]["output"]["validator_tool"]["tool"],
        "pw__validate_section"
    );
    assert!(
        tools(3)
            .as_array()
            .unwrap()
            .contains(&json!("pw__panel_assemble"))
    );
    assert!(
        !tools(3)
            .as_array()
            .unwrap()
            .contains(&json!("pw__panel_sections"))
    );
    assert!(graph["stages"][4].get("tools").is_none());
    // A building stage with no tools listed gets none added.
    let mut bare = json!({"stages": [{"name": SECTION_STAGE}]});
    with_panel_tools(&mut bare, "pw");
    assert!(bare["stages"][0].get("tools").is_none());
}

#[test]
fn the_check_s_server_serves_the_tools_too() {
    let rig = Rig::new();
    rig.ok(
        ADD,
        json!({"panel": "p", "role": "element", "id": "t", "node": {"kind": "text", "text": "Hi"}}),
    );
    let lines = [
        json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}),
        json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": OUTLINE, "arguments": {"panel": "p"}}}),
    ];
    let input: String = lines.iter().map(|line| format!("{line}\n")).collect();
    let mut out = Vec::new();
    crate::panel_check::serve(&rig.validate, None, &rig.site, input.as_bytes(), &mut out).unwrap();
    let answers: Vec<Value> = String::from_utf8(out)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let listed: Vec<&str> = answers[0]["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|tool| tool["name"].as_str())
        .collect();
    assert!(
        listed.contains(&"check_panel") && listed.contains(&ITEM_EDITOR),
        "{listed:?}"
    );
    assert_eq!(answers[1]["result"]["isError"], false);
    let text = answers[1]["result"]["content"][0]["text"]
        .as_str()
        .unwrap_or_default();
    assert!(text.starts_with("panel p \"p\""), "{text}");
}

#[test]
fn what_can_t_be_done_is_said_and_changes_nothing() {
    let rig = Rig::new();
    crate::tests::designer::put(&rig.site.work, ".polywright/panels/broken.json", "{");
    assert!(
        rig.refused(NODE, json!({"panel": "broken", "id": "x"}))
            .contains("isn't a panel document")
    );
    assert!(
        rig.refused(ASSEMBLE, json!({"panel": "broken"}))
            .contains("isn't a panel document")
    );
    let submission = json!({"panel": "broken", "section": "a"}).to_string();
    let (verdict, _) = rig.call(VALIDATE_SECTION, json!({"submission": submission}));
    assert!(verdict.contains("isn't a panel document"), "{verdict}");
    // An element put first among its parent's children.
    let add = |id: &str, index: Option<u64>| {
        let mut args = json!({"panel": "p", "role": "element", "id": id, "node": {"kind": "text", "text": id}});
        if let Some(index) = index {
            args["index"] = json!(index);
        }
        args
    };
    rig.ok(ADD, add("one", None));
    rig.ok(ADD, add("two", Some(0)));
    assert_eq!(rig.doc("p")["ui"]["children"][0]["id"], "two");
    // A section the panel doesn't have.
    let mut scoped = add("three", None);
    scoped["section"] = json!("s");
    assert!(rig.refused(ADD, scoped).contains("not a section builder"));
    // A section that holds elements already takes no recipe.
    rig.ok(ADD, json!({"panel": "p", "role": "element", "id": "full", "node": {"kind": "column", "children": [{"kind": "button", "label": "x"}]}}));
    let full = rig.refused(
        FROM_RECIPE,
        json!({"panel": "p", "recipe": "log-tail", "section": "full"}),
    );
    assert!(full.contains("holds elements already"), "{full}");
    let lost = rig.refused(ITEM_EDITOR, json!({"panel": "p", "kind": "character", "section": "c", "editors": ["form"], "parent": "nowhere"}));
    assert!(lost.contains("no element nowhere"), "{lost}");
}

#[test]
fn a_plan_that_can_t_be_saved_again_is_said() {
    let rig = Rig::new();
    let sections = json!([{"id": "a", "purpose": "A."}, {"id": "b", "purpose": "B."}]);
    rig.ok(SECTIONS, json!({"panel": "p", "sections": sections}));
    // The plan, and the folder it is in, can't be written: a plan is
    // replaced whole, so its folder must take a new file (Unix) and the
    // file must take a replacement (Windows).
    let plan = rig.site.work.join(panel_sections::plan_file("p"));
    let folder = plan.parent().unwrap().to_path_buf();
    let set_readonly = |readonly: bool| {
        for path in [&plan, &folder] {
            let mut permissions = std::fs::metadata(path).unwrap().permissions();
            permissions.set_readonly(readonly);
            std::fs::set_permissions(path, permissions).unwrap();
        }
    };
    set_readonly(true);
    let submission = json!({"panel": "p", "section": "a"}).to_string();
    let (verdict, _) = rig.call(VALIDATE_SECTION, json!({"submission": submission}));
    assert!(verdict.contains("\"ok\":false"), "{verdict}");
    let again = rig.refused(SECTIONS, json!({"panel": "p", "sections": sections}));
    assert!(
        again.contains("the sections' plan can't be kept"),
        "{again}"
    );
    assert!(
        rig.refused(ASSEMBLE, json!({"panel": "p"}))
            .contains("can't be kept")
    );
    set_readonly(false);
}

#[test]
fn every_tool_refuses_a_name_that_isn_t_a_panel_id() {
    let rig = Rig::new();
    for tool in [OUTLINE, NODE, ASSEMBLE, ADD, SECTIONS] {
        let refused = rig.refused(tool, json!({"panel": "../x", "id": "x", "sections": []}));
        assert!(refused.contains("is not a panel id"), "{tool}: {refused}");
    }
    let submission = json!({"panel": "../x", "section": "a"}).to_string();
    let (verdict, _) = rig.call(VALIDATE_SECTION, json!({"submission": submission}));
    assert!(verdict.contains("is not a panel id"), "{verdict}");
}

#[test]
fn an_error_on_a_section_s_own_root_holds_it_back() {
    let rig = Rig::new();
    let sections = json!([{"id": "a", "purpose": "A."}, {"id": "b", "purpose": "B."}]);
    rig.ok(SECTIONS, json!({"panel": "p", "sections": sections}));
    let mut doc = rig.doc("p");
    doc["ui"]["children"][0]["gap"] = json!("wide");
    crate::tests::designer::put(
        &rig.site.work,
        ".polywright/panels/p.json",
        &doc.to_string(),
    );
    let judged = |section: &str| {
        let submission = json!({"panel": "p", "section": section}).to_string();
        rig.call(VALIDATE_SECTION, json!({"submission": submission}))
            .0
    };
    let held = judged("a");
    assert!(held.contains("on a: "), "{held}");
    assert_eq!(judged("b"), json!({"ok": true}).to_string());
}

#[test]
fn a_panel_is_split_again_while_none_of_its_sections_is_built_or_once_joined() {
    let rig = Rig::new();
    let three = json!([{"id": "a", "purpose": "A."}, {"id": "b", "purpose": "B."}, {"id": "c", "purpose": "C."}]);
    rig.ok(SECTIONS, json!({"panel": "p", "sections": three}));
    // Split again into two: the third's empty root goes.
    let two = json!([{"id": "a", "purpose": "A."}, {"id": "b", "purpose": "B."}]);
    rig.ok(SECTIONS, json!({"panel": "p", "sections": two}));
    let doc = rig.doc("p");
    assert!(panel_doc::find(&doc, "c", false).is_none(), "{doc}");
    // One that holds something stays.
    rig.ok(ADD, json!({"panel": "p", "section": "b", "role": "element", "id": "b-t", "parent": "b", "node": {"kind": "text", "text": "x"}}));
    rig.ok(SECTIONS, json!({"panel": "p", "sections": [{"id": "a", "purpose": "A."}, {"id": "d", "purpose": "D."}]}));
    assert!(panel_doc::find(&rig.doc("p"), "b-t", false).is_some());
    // Once joined, it may be split anew.
    let judged = |section: &str| {
        let submission = json!({"panel": "p", "section": section}).to_string();
        rig.call(VALIDATE_SECTION, json!({"submission": submission}))
            .0
    };
    // A section that shows nothing is not done.
    let held = judged("a");
    assert!(
        held.contains("smoke test: an empty area: the column a holds nothing"),
        "{held}"
    );
    rig.ok(ADD, json!({"panel": "p", "section": "a", "role": "element", "id": "a-t", "parent": "a", "node": {"kind": "text", "text": "x"}}));
    assert_eq!(judged("a"), json!({"ok": true}).to_string());
    rig.ok(ASSEMBLE, json!({"panel": "p"}));
    rig.ok(SECTIONS, json!({"panel": "p", "sections": two}));
}

#[test]
fn a_recipe_made_whole_replaces_a_plan_none_of_whose_sections_is_built() {
    let rig = Rig::new();
    let two = json!([{"id": "a", "purpose": "A."}, {"id": "b", "purpose": "B."}]);
    rig.ok(SECTIONS, json!({"panel": "p", "sections": two}));
    // The panel's file went (a fresh start); the plan is left.
    std::fs::remove_file(rig.site.work.join(".polywright/panels/p.json")).unwrap();
    rig.ok(
        FROM_RECIPE,
        json!({"panel": "p", "recipe": "file-explorer"}),
    );
    let plan = panel_sections::load(&rig.site.work, "p").unwrap();
    assert!(plan.sections.is_empty() && !plan.building());
    // With a section built, it stays.
    rig.ok(SECTIONS, json!({"panel": "q", "sections": two}));
    rig.ok(ADD, json!({"panel": "q", "section": "a", "role": "element", "id": "a-t", "parent": "a", "node": {"kind": "text", "text": "x"}}));
    let submission = json!({"panel": "q", "section": "a"}).to_string();
    rig.call(VALIDATE_SECTION, json!({"submission": submission}));
    std::fs::remove_file(rig.site.work.join(".polywright/panels/q.json")).unwrap();
    let held = rig.refused(
        FROM_RECIPE,
        json!({"panel": "q", "recipe": "file-explorer"}),
    );
    assert_eq!(held, crate::panel_edit::BUILDING);
}

#[test]
fn a_whole_recipe_keeps_a_different_asset_of_the_same_name_and_a_refusal_puts_assets_back() {
    let rig = Rig::new();
    crate::tests::designer::put(
        &rig.site.work,
        ".polywright/panels/logs/transforms/tail.js",
        "// mine",
    );
    rig.ok(FROM_RECIPE, json!({"panel": "logs", "recipe": "log-tail"}));
    let doc = rig.doc("logs");
    assert_eq!(
        doc["transforms"]["tail"]["src"],
        "transforms/log-tail-tail.js"
    );
    let folder = rig.site.work.join(".polywright/panels/logs/transforms");
    assert_eq!(
        std::fs::read_to_string(folder.join("tail.js")).unwrap(),
        "// mine"
    );
    // An edit that brings an error is refused, and the assets it wrote for
    // the check go again: columns the selection can't show.
    let before = rig.doc("logs");
    let refused = rig.refused(
        ITEM_EDITOR,
        json!({"panel": "logs", "kind": "character", "section": "cast", "editors": ["form"], "columns": [{"label": 3}]}),
    );
    assert!(refused.starts_with("Refused"), "{refused}");
    assert!(!folder.join("blank.js").exists());
    assert_eq!(rig.doc("logs"), before);
}

#[test]
fn a_command_takes_no_kind_and_a_missing_field_is_explained() {
    let rig = Rig::new();
    let add =
        |id: &str, node: Value| json!({"panel": "p", "role": "command", "id": id, "node": node});
    let said = rig.ok(
        ADD,
        add(
            "run",
            json!({"title": "Run", "argv": ["npm", "start"], "category": "run"}),
        ),
    );
    assert!(!said.contains("dropped kind"), "{said}");
    let said = rig.ok(
        ADD,
        add(
            "again",
            json!({"kind": "command", "title": "Again", "argv": ["ls"], "category": "check"}),
        ),
    );
    assert!(said.contains("dropped kind: commands have none"), "{said}");
    assert!(rig.doc("p")["commands"]["again"].get("kind").is_none());
    let refused = rig.refused(ADD, add("bad", json!({"title": "Run", "category": "run"})));
    assert!(refused.contains("- argv: The program"), "{refused}");
    assert!(
        refused.contains(r#"{"title":"Run","argv":["npm","start"]"#),
        "{refused}"
    );
    assert!(rig.doc("p")["commands"].get("bad").is_none());
}

#[test]
fn a_section_edit_without_a_plan_says_to_stop_and_changes_nothing() {
    let rig = Rig::new();
    rig.ok(ADD, json!({"panel": "p", "role": "element", "id": "one", "node": {"kind": "text", "text": "one"}}));
    let before = rig.doc("p");
    let stopped = rig.refused(
        ADD,
        json!({"panel": "p", "section": "s", "role": "element", "id": "s-two", "node": {"kind": "text", "text": "two"}}),
    );
    assert!(
        stopped.contains("This panel has no sections plan, so you are not a section builder: end your turn now without changes."),
        "{stopped}"
    );
    assert!(!stopped.contains("leave"), "{stopped}");
    assert_eq!(rig.doc("p"), before);
}

#[test]
fn a_node_sent_as_a_string_is_parsed_or_explained() {
    let rig = Rig::new();
    let add = |node: Value| json!({"panel": "p", "role": "element", "id": "hello", "node": node});
    let bad = rig.refused(ADD, add(json!(r#"{"kind": "text", "text": "Hi""#)));
    assert!(bad.contains("line 1"), "{bad}");
    assert!(bad.contains("node is a JSON object, not a string"), "{bad}");
    rig.ok(ADD, add(json!(r#"{"kind": "text", "text": "Hi"}"#)));
    assert_eq!(rig.doc("p")["ui"]["children"][0]["text"], "Hi");
}

#[test]
fn a_container_goes_in_with_its_children() {
    let rig = Rig::new();
    let add = |node: Value| json!({"panel": "p", "role": "element", "id": "halves", "node": node});
    rig.ok(ADD, json!({"panel": "p", "role": "element", "id": "top", "node": {"kind": "text", "text": "top"}}));
    let refused = rig.refused(ADD, add(json!({"kind": "split"})));
    assert!(
        refused.contains("add the container with its children in one panel_add_node"),
        "{refused}"
    );
    assert_eq!(rig.doc("p")["ui"]["children"].as_array().unwrap().len(), 1);
    let text = |id: &str| json!({"kind": "text", "id": id, "text": id});
    rig.ok(
        ADD,
        add(json!({"kind": "split", "children": [text("left"), text("right")]})),
    );
    assert_eq!(
        rig.doc("p")["ui"]["children"][1]["children"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    // Another refusal gets no hint.
    let other = rig.refused(
        ADD,
        json!({"panel": "p", "role": "element", "id": "x", "node": {"kind": "text"}, "parent": "nowhere"}),
    );
    assert!(!other.contains("one panel_add_node"), "{other}");
}

/// Whole-panel builders were refused at submission for a badge nothing
/// fed, which no answer had said while they built. Every answer now ends
/// with what the check would refuse; a pipe or a prop is answered without
/// the outline, which a reply's many pipes repeated over and over.
#[test]
fn what_the_check_would_refuse_is_left_in_every_answer_until_it_is_fixed() {
    let rig = Rig::new();
    let text = rig.ok(
        ADD,
        json!({"panel": "p", "role": "element", "id": "state", "node": {"kind": "badge", "text": "Artist"}}),
    );
    assert!(
        text.contains(
            "Left before you submit, as the check would refuse it:\n- bad-value on state: smoke \
             test: static status"
        ),
        "{text}"
    );
    let source = json!({"kind": "agent_status", "agent": "artist"});
    let text = rig.ok(
        ADD,
        json!({"panel": "p", "role": "source", "id": "artist", "node": source}),
    );
    assert!(text.contains("static status"), "{text}");
    let text = rig.ok(
        CONNECT,
        json!({"panel": "p", "from": "artist.status", "to": "state.value"}),
    );
    assert!(text.starts_with("Done: "), "{text}");
    assert!(!text.contains("panel p"), "no outline: {text}");
    assert!(text.ends_with(crate::panel_edit::READY_PANEL), "{text}");
    let text = rig.ok(
        PATCH,
        json!({"panel": "p", "id": "state", "set": {"level": "info"}}),
    );
    assert!(!text.contains("panel p"), "no outline: {text}");
    let outline = rig.ok(OUTLINE, json!({"panel": "p"}));
    assert!(outline.contains("badge state"), "{outline}");
    assert!(
        outline.ends_with(crate::panel_edit::READY_PANEL),
        "{outline}"
    );
    // A panel with an error is never called ready.
    let mut doc = rig.doc("p");
    doc["transforms"] = json!({"t": {"kind": "js", "src": "transforms/none.js"}});
    crate::tests::designer::put(
        &rig.site.work,
        ".polywright/panels/p.json",
        &doc.to_string(),
    );
    let outline = rig.ok(OUTLINE, json!({"panel": "p"}));
    assert!(
        !outline.contains(crate::panel_edit::READY_PANEL),
        "{outline}"
    );
    let joined = rig.ok(ASSEMBLE, json!({"panel": "p"}));
    assert!(joined.contains("Errors to fix:"), "{joined}");
}

/// Section builders were refused for an interface they never joined and
/// only heard of when they submitted. A section's every answer lists what
/// it has left of its interface and what the check would refuse in it; a
/// badge another section drives is that section's to feed, never its own.
#[test]
fn a_section_s_answers_list_its_interface_and_static_badges_until_they_are_done() {
    let rig = Rig::new();
    let sections = json!([
        {"id": "a", "purpose": "A.", "exports": ["a-src.value"], "inputs": ["a-badge.value"]},
        {"id": "b", "purpose": "B.", "uses": ["a-src.value", "a-badge.value"]}
    ]);
    rig.ok(SECTIONS, json!({"panel": "p", "sections": sections}));
    let in_a = |id: &str, node: Value| json!({"panel": "p", "section": "a", "role": "element", "id": id, "parent": "a", "node": node});
    let text = rig.ok(ADD, in_a("a-badge", json!({"kind": "badge", "text": "x"})));
    assert!(
        text.contains("- section a offers a-src.value, but has no a-src"),
        "{text}"
    );
    assert!(!text.contains("static status"), "b feeds it: {text}");
    let text = rig.ok(ADD, in_a("a-stale", json!({"kind": "badge", "text": "x"})));
    assert!(
        text.contains("- bad-value on a-stale: smoke test: static status"),
        "{text}"
    );
    let outline = rig.ok(OUTLINE, json!({"panel": "p", "section": "b"}));
    assert!(
        outline.contains("- section b was to use a-src.value, but no pipe of its joins it"),
        "{outline}"
    );
    assert!(!outline.contains("a-stale"), "a's, not b's: {outline}");
    // The submission is refused for what its answers listed.
    let submission = json!({"panel": "p", "section": "a", "notes": ""}).to_string();
    let (verdict, _) = rig.call(VALIDATE_SECTION, json!({"submission": submission}));
    assert!(
        verdict.contains("on a-stale: smoke test: static status"),
        "{verdict}"
    );
    assert!(!verdict.contains("on a-badge: smoke test"), "{verdict}");
    // Once fed, and its export built, nothing is left.
    let source = json!({"kind": "agent_status", "agent": "artist"});
    rig.ok(
        ADD,
        json!({"panel": "p", "section": "a", "role": "source", "id": "a-src", "node": source}),
    );
    let text = rig.ok(
        CONNECT,
        json!({"panel": "p", "section": "a", "from": "a-src.status", "to": "a-stale.value"}),
    );
    assert!(text.ends_with(crate::panel_edit::READY_SECTION), "{text}");
    let (verdict, _) = rig.call(VALIDATE_SECTION, json!({"submission": submission}));
    assert_eq!(verdict, json!({"ok": true}).to_string());
}

/// A skeleton laid out a toolbar, then declared it a section, and its
/// builder was refused for every button in it named outside it. What a
/// declared section's root holds is renamed into it when it is declared.
#[test]
fn what_a_section_s_root_held_is_renamed_into_it_when_it_is_declared() {
    let rig = Rig::new();
    let bar = json!({"kind": "row", "children": [
        {"kind": "button", "id": "go", "label": "Go"},
        {"kind": "badge", "id": "state", "text": "Artist"}
    ]});
    rig.ok(
        ADD,
        json!({"panel": "q", "role": "element", "id": "bar", "node": bar}),
    );
    let source = json!({"kind": "agent_status", "agent": "artist"});
    rig.ok(
        ADD,
        json!({"panel": "q", "role": "source", "id": "artist", "node": source}),
    );
    rig.ok(
        CONNECT,
        json!({"panel": "q", "from": "artist.status", "to": "state.value"}),
    );
    let sections = json!([
        {"id": "bar", "purpose": "The bar: go starts it, state shows it.", "exports": ["go.click"]},
        {"id": "rest", "purpose": "The rest, started by go.", "uses": ["go.click"]}
    ]);
    let text = rig.ok(SECTIONS, json!({"panel": "q", "sections": sections}));
    assert!(
        text.contains("renamed what their roots held into them: go to bar-go, state to bar-state"),
        "{text}"
    );
    let doc = rig.doc("q");
    assert_eq!(doc["ui"]["children"][0]["children"][0]["id"], "bar-go");
    assert_eq!(
        doc["pipes"][0],
        json!({"from": "artist.status", "to": "bar-state.value"})
    );
    let plan = panel_sections::load(&rig.site.work, "q").unwrap();
    assert_eq!(
        plan.sections[0].purpose,
        "The bar: bar-go starts it, bar-state shows it."
    );
    assert_eq!(plan.sections[0].exports, ["bar-go.click"]);
    assert_eq!(plan.sections[1].uses, ["bar-go.click"]);
    assert_eq!(plan.sections[1].purpose, "The rest, started by bar-go.");
    let submission = json!({"panel": "q", "section": "bar", "notes": ""}).to_string();
    let (verdict, _) = rig.call(VALIDATE_SECTION, json!({"submission": submission}));
    assert_eq!(verdict, json!({"ok": true}).to_string());
}

/// Builders told only that the blocks "come fed" kept wiring their badges
/// by hand and were refused for them again. A static badge's line in what
/// is left says the call that fixes it: plain text first when nothing
/// could feed it; the live status of the agent it names, from the panel's
/// source for it; or a pipe from a state nothing shows yet; and the
/// agent_status block put in its place stands where the badge was.
#[test]
fn a_static_badge_is_told_the_call_that_replaces_it_and_that_call_works() {
    let rig = Rig::new();
    let bar = json!({"kind": "row", "children": [
        {"kind": "button", "id": "go", "label": "Go"},
        {"kind": "badge", "id": "state", "text": "Artist"},
        {"kind": "text", "text": "after"}
    ]});
    let text = rig.ok(
        ADD,
        json!({"panel": "p", "role": "element", "id": "bar", "node": bar}),
    );
    // It says "Artist": the project's agent artist, though the panel
    // names no agent yet.
    assert!(
        text.contains(
            "Feed it a live status, one of: make it artist's live status in its place: \
             polywright__panel_block {\"block\": \"agent_status\", \"replace\": \"state\", \
             \"agent\": \"artist\"}; or make it plain text"
        ),
        "{text}"
    );
    let source = json!({"kind": "agent_status", "agent": "artist"});
    rig.ok(
        ADD,
        json!({"panel": "p", "role": "source", "id": "watch", "node": source}),
    );
    let command = json!({"title": "Build", "argv": ["make"], "category": "build"});
    let text = rig.ok(
        ADD,
        json!({"panel": "p", "role": "command", "id": "make", "node": command}),
    );
    for way in [
        "Feed it a live status, one of: show artist's live status on it, from watch: \
         polywright__panel_connect {\"from\": \"watch.status\", \"to\": \"state.value\"}",
        "or show make's state on it: polywright__panel_connect {\"from\": \"make.state\", \"to\": \
         \"state.value\"}",
        "; or make it plain text if it is a label: polywright__panel_patch {\"id\": \"state\", \
         \"set\": {\"kind\": \"text\", \"level\": null}}.",
    ] {
        assert!(text.contains(way), "{way:?} in {text}");
    }
    assert!(!text.contains("show watch's status"), "{text}");
    rig.ok(REMOVE, json!({"panel": "p", "id": "make"}));
    rig.ok(REMOVE, json!({"panel": "p", "id": "watch"}));
    let text = rig.ok(
        BLOCK,
        json!({"panel": "p", "block": "agent_status", "replace": "state", "agent": "artist"}),
    );
    assert!(
        text.starts_with(
            "Done: added the agent_status block state in place of state: removed state."
        ),
        "{text}"
    );
    let doc = rig.doc("p");
    let row = &doc["ui"]["children"][0]["children"];
    assert_eq!(row[1]["id"], "state", "{row}");
    assert_eq!(row[1]["children"][0]["id"], "state-badge", "{row}");
    assert_eq!(row[2]["text"], "after", "{row}");
    let pipes = doc["pipes"].to_string();
    assert!(
        pipes.contains(r#"{"from":"state-agent.status","to":"state-badge.value"}"#),
        "{pipes}"
    );
    assert!(!text.contains("static status"), "{text}");
    // What isn't there, or isn't an element, isn't replaced.
    let gone = rig.refused(
        BLOCK,
        json!({"panel": "p", "block": "agent_status", "replace": "nothing", "agent": "artist"}),
    );
    assert!(
        gone.contains("nothing is no element of the panel"),
        "{gone}"
    );
}

/// The live run's Workspace failed twice on one static badge: its hints
/// offered the panel's first three agents by name (audio-composer,
/// background-artist, game-coder) and never sprite-artist, the agent the
/// badge showed, so its builders rebuilt the badge by hand until their
/// turns ran out. The agent a badge names by its id or its words comes
/// first, from the panel's source for it when there is one, whatever its
/// name sorts after; and a badge nothing could feed is told plain text
/// first, with the call that makes it so, which leaves it clean.
#[test]
fn a_static_badge_is_told_the_agent_it_shows_first() {
    let rig = Rig::new();
    let named = [
        "audio-composer",
        "background-artist",
        "game-coder",
        "sprite-artist",
    ];
    let agents = named.map(|agent| (agent.to_owned(), AgentState::Ready));
    crate::panel_smoke::write_agents(&rig.site.work, &BTreeMap::from(agents));
    let badge =
        |id: &str, text: &str| json!({"kind": "badge", "id": id, "text": text, "level": "unknown"});
    let add_badge = |panel: &str, id: &str, text: &str| {
        rig.ok(
            ADD,
            json!({"panel": panel, "role": "element", "id": id, "node": badge(id, text)}),
        )
    };
    // A panel of every agent's status but sprite-artist's: a badge of its
    // is made its live status in its place.
    for (short, agent) in ["audio", "background", "coder"].iter().zip(named) {
        rig.ok(
            BLOCK,
            json!({"panel": "w", "block": "agent_status", "id": format!("status-{short}"), "agent": agent}),
        );
    }
    let text = add_badge("w", "status-sprite-badge", "Checking the agent");
    assert!(
        text.contains(
            "- bad-value on status-sprite-badge: smoke test: static status: a badge nothing \
             feeds shows the same words forever (Feed it a live status, one of: make it \
             sprite-artist's live status in its place: polywright__panel_block {\"block\": \
             \"agent_status\", \"replace\": \"status-sprite-badge\", \"agent\": \
             \"sprite-artist\"}; or make it plain text"
        ),
        "{text}"
    );
    rig.ok(
        BLOCK,
        json!({"panel": "w", "block": "agent_status", "replace": "status-sprite-badge", "agent": "sprite-artist"}),
    );
    // A second badge that says the agent's name is fed from its source, as
    // the first build's Agents tab needed; and once the block goes and a
    // badge by hand takes its place, as the rebuild left it, so is that.
    let text = add_badge("w", "tab-sprite", "sprite-artist");
    let from_source = |id: &str| {
        format!(
            "(Feed it a live status, one of: show sprite-artist's live status on it, from \
             status-sprite-badge-agent: polywright__panel_connect {{\"from\": \
             \"status-sprite-badge-agent.status\", \"to\": \"{id}.value\"}}; or make it plain text"
        )
    };
    assert!(text.contains(&from_source("tab-sprite")), "{text}");
    assert!(!text.contains("audio-composer's live status"), "{text}");
    rig.ok(
        CONNECT,
        json!({"panel": "w", "from": "status-sprite-badge-agent.status", "to": "tab-sprite.value"}),
    );
    rig.ok(REMOVE, json!({"panel": "w", "id": "status-sprite-badge"}));
    let text = add_badge("w", "status-sprite-badge", "Checking the agent");
    assert!(text.contains(&from_source("status-sprite-badge")), "{text}");
    // A badge of words no agent shares, in a panel with nothing to show.
    let draft = badge("phase", "Draft");
    let text = rig.ok(
        ADD,
        json!({"panel": "plain", "role": "element", "id": "phase", "node": draft}),
    );
    assert!(
        text.contains(
            "(Nothing in the panel has a status to show on it, and it names none of the \
             project's agents: make it plain text if it is a label: polywright__panel_patch \
             {\"id\": \"phase\", \"set\": {\"kind\": \"text\", \"level\": null}}; or, if it \
             shows an agent, make it <the agent it shows>'s live status in its place: \
             polywright__panel_block {\"block\": \"agent_status\", \"replace\": \"phase\", \
             \"agent\": \"<the agent it shows>\"}.)"
        ),
        "{text}"
    );
    let text = rig.ok(
        PATCH,
        json!({"panel": "plain", "id": "phase", "set": {"kind": "text", "level": null}}),
    );
    assert!(!text.contains("static status"), "{text}");
    assert!(!rig.doc("plain").to_string().contains("level"));
}

/// A whole-panel builder names its item editor's section, and its blocks
/// with it: the last live run's first five blocks were refused as a
/// section builder's, though the block path is the default.
#[test]
fn a_whole_panel_builder_s_block_in_its_named_section_is_added() {
    let rig = Rig::new();
    rig.ok(
        ITEM_EDITOR,
        json!({"panel": "p", "kind": "character", "section": "cast", "editors": ["form"]}),
    );
    let text = rig.ok(
        BLOCK,
        json!({"panel": "p", "section": "cast", "block": "agent_status", "id": "cast-artist",
               "agent": "artist", "parent": "cast"}),
    );
    assert!(
        text.starts_with("Done: added the agent_status block cast-artist"),
        "{text}"
    );
    assert!(rig.doc("p").to_string().contains("cast-artist-badge"));
}

/// In a section, a block replaces only an element of the section, never
/// the section's own.
#[test]
fn a_section_s_block_replaces_only_its_own() {
    let rig = Rig::new();
    let sections = json!([
        {"id": "a", "purpose": "A.", "parts": []},
        {"id": "b", "purpose": "B.", "parts": []}
    ]);
    rig.ok(SECTIONS, json!({"panel": "p", "sections": sections}));
    let badge = json!({"kind": "badge", "text": "x"});
    rig.ok(
        ADD,
        json!({"panel": "p", "section": "a", "role": "element", "id": "a-badge", "parent": "a", "node": badge}),
    );
    let replace = |section: &str, old: &str| json!({"panel": "p", "section": section, "block": "agent_status", "replace": old, "agent": "artist"});
    let own = rig.refused(BLOCK, replace("a", "a"));
    assert!(
        own.contains("a is your section's own element: it stays"),
        "{own}"
    );
    let other = rig.refused(BLOCK, replace("b", "a-badge"));
    assert!(
        other.contains("a-badge is outside your section b"),
        "{other}"
    );
    let text = rig.ok(BLOCK, replace("a", "a-badge"));
    assert!(!text.contains("static status"), "{text}");
}

/// Three of the last live run's six skeletons hand-built panels of two
/// kinds, as if an item editor took one kind only; one never finished.
/// Two kinds are two item editors in tabs, as the skeleton is told: in
/// empty columns, or in columns that hold only a tab's label, as the
/// skeletons laid them out; and the panel checks clean and works.
#[test]
fn a_panel_of_two_kinds_is_two_item_editors_in_tabs() {
    let rig = Rig::new();
    let column =
        |id: &str, children: Value| json!({"kind": "column", "id": id, "children": children});
    let tabs = json!({"kind": "tabs", "labels": ["Characters", "Levels"], "children": [
        column("cast", json!([])),
        column("maps", json!([{"kind": "text", "text": "Levels"}]))
    ]});
    rig.ok(
        ADD,
        json!({"panel": "stats", "role": "element", "id": "kinds", "node": tabs}),
    );
    let cast = rig.ok(
        ITEM_EDITOR,
        json!({"panel": "stats", "kind": "character", "section": "cast", "editors": ["form"]}),
    );
    assert!(
        cast.starts_with("Done: built the character editor cast."),
        "{cast}"
    );
    let maps = rig.ok(
        ITEM_EDITOR,
        json!({"panel": "stats", "kind": "level", "section": "maps", "editors": ["form"], "agent": "artist"}),
    );
    assert!(
        maps.starts_with("Done: built the level editor maps, in place of the label its root held."),
        "{maps}"
    );
    let doc = rig.doc("stats");
    assert_eq!(doc["ui"]["children"][0]["children"][1]["id"], "maps");
    let (report, error) = rig.checked("stats", "Stats");
    assert!(!error, "{report}");
}

#[test]
fn sections_not_built_yet_are_their_builders_to_fill_not_left_of_the_panel() {
    let rig = Rig::new();
    let two = json!([{"id": "a", "purpose": "A."}, {"id": "b", "purpose": "B."}]);
    rig.ok(SECTIONS, json!({"panel": "p", "sections": two}));
    let whole = rig.ok(OUTLINE, json!({"panel": "p"}));
    assert!(!whole.contains("an empty area"), "{whole}");
    // Each section's builder is told its own is empty, and only its own.
    let own = rig.ok(OUTLINE, json!({"panel": "p", "section": "a"}));
    assert!(own.contains("the column a holds nothing"), "{own}");
    assert!(!own.contains("the column b holds"), "{own}");
    // Once joined, an empty one is the panel's to fix.
    rig.ok(ADD, json!({"panel": "p", "section": "a", "role": "element", "id": "a-t", "parent": "a", "node": {"kind": "text", "text": "x"}}));
    rig.ok(ASSEMBLE, json!({"panel": "p"}));
    let whole = rig.ok(OUTLINE, json!({"panel": "p"}));
    assert!(whole.contains("the column b holds nothing"), "{whole}");
}
