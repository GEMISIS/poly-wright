//! Mending a panel file that isn't JSON: exact edits, at most two rounds,
//! with the parser's error and the text around it; a builder's broken
//! panel mended before it is checked.

use std::cell::RefCell;

use polywright_core::panel::PanelStorage;
use serde_json::json;

use super::*;
use crate::tests::designer::put;
use crate::tests::support::{Rig, reply};

/// The Spells panel's slip: a missing `]` before the next member.
const BROKEN: &str =
    r#"{"pipeui": 1, "tests": [{"expect": {"name": "New spell"}}, "inputs": {"click": 1}}"#;

/// A slip only a model mends: a missing closing quote.
const UNQUOTED: &str = r#"{"pipeui": 1, "title": "Spells, "tests": []}"#;

/// Muse's edit for [`UNQUOTED`].
const QUOTED: &str = r#"[{"old": "\"Spells, ", "new": "\"Spells\", "}]"#;

#[test]
fn edits_apply_only_where_they_are_exact_and_once() {
    let edits = [Edit {
        old: "b".to_owned(),
        new: "c".to_owned(),
    }];
    assert_eq!(apply("abd", &edits).as_deref(), Some("acd"));
    assert_eq!(apply("abb", &edits), None, "twice");
    assert_eq!(apply("ad", &edits), None, "nowhere");
    let empty = [Edit {
        old: String::new(),
        new: "x".to_owned(),
    }];
    assert_eq!(apply("ad", &empty), None);
    assert_eq!(
        edits_of("Here: [{\"old\": \"a\", \"new\": \"b\"}] done")
            .unwrap()
            .len(),
        1
    );
    assert!(edits_of("none").is_none());
    assert!(edits_of("] [").is_none());
    assert!(edits_of("[ never closed").is_none());
}

#[test]
fn the_ask_holds_the_exact_error_and_the_text_around_it() {
    let error = serde_json::from_str::<serde_json::Value>(BROKEN).unwrap_err();
    let asked = asking(BROKEN, &error);
    assert!(asked.contains("expected `,` or `]`"), "{asked}");
    assert!(asked.contains("A comma is missing"), "{asked}");
    assert!(asked.contains(r#""inputs": {"click": 1}"#), "{asked}");
    let long = format!("[{}\n,,]", " ".repeat(5_000));
    let error = serde_json::from_str::<serde_json::Value>(&long).unwrap_err();
    let asked = asking(&long, &error);
    assert!(asked.contains("(characters 3502 to 5005)"), "{asked}");
}

#[test]
fn a_file_is_mended_in_at_most_two_rounds() {
    let fixed = QUOTED;
    let asked = RefCell::new(Vec::new());
    let ask = |request: String| {
        asked.borrow_mut().push(request);
        Some(fixed.to_owned())
    };
    let mended = mend(UNQUOTED, &ask).unwrap();
    assert!(
        serde_json::from_str::<serde_json::Value>(&mended).is_ok(),
        "{mended}"
    );
    assert_eq!(asked.borrow().len(), 1);
    // A first edit that leaves it broken gets a second round.
    let half = r#"[{"old": "\"pipeui\": 1,", "new": "\"pipeui\": 1, "}]"#;
    let answers = RefCell::new(vec![fixed.to_owned(), half.to_owned()]);
    let ask = |_: String| answers.borrow_mut().pop();
    assert!(mend(UNQUOTED, &ask).is_some());
    // Two rounds that never fix it, an answer with no edits, edits that
    // don't apply, and no answer all give up.
    assert!(mend(UNQUOTED, &|_| Some(half.to_owned())).is_none());
    assert!(mend(UNQUOTED, &|_| Some("I can't.".to_owned())).is_none());
    assert!(
        mend(UNQUOTED, &|_| Some(
            r#"[{"old": "zzz", "new": ""}]"#.to_owned()
        ))
        .is_none()
    );
    assert!(mend(UNQUOTED, &|_| None).is_none());
    assert_eq!(
        mend("{}", &|_| None).as_deref(),
        Some("{}"),
        "nothing to mend"
    );
}

#[test]
fn a_builder_s_broken_panel_file_is_mended_before_it_is_checked() {
    let fixed = QUOTED;
    // Its reply carries a reasoning item beside its text.
    let reasoned = crate::tests::support::Step {
        gate: crate::tests::support::Gate::Open,
        events: Vec::new(),
        outcome: crate::tests::support::outcome(
            vec![
                TurnItem::Opaque {
                    item: json!({"type": "reasoning"}),
                },
                TurnItem::Agent {
                    text: fixed.to_owned(),
                },
            ],
            polywright_backend::StopReason::EndTurn,
        ),
    };
    let unit = Rig::new(vec![reasoned, reply("no")]).unit();
    let work = tempfile::tempdir().unwrap();
    let at = PanelAt::own(work.path(), PanelStorage::Committed);
    // No file, or a file that parses, asks nothing.
    assert!(!unit.service.mend_panel(&at, "spells"));
    put(
        work.path(),
        &at.file("spells"),
        &json!({"pipeui": 1}).to_string(),
    );
    assert!(!unit.service.mend_panel(&at, "spells"));
    assert_eq!(unit.rig.reasoner.request_count(), 0);
    put(work.path(), &at.file("spells"), UNQUOTED);
    assert!(unit.service.mend_panel(&at, "spells"));
    let text = at.text("spells").unwrap();
    assert!(serde_json::from_str::<serde_json::Value>(&text).is_ok());
    let asked = unit.rig.reasoner.requests();
    assert_eq!(asked[0].instructions, MEND);
    assert_eq!(asked[0].max_output_tokens, Some(MEND_TOKENS));
    // One Muse can't mend is left as it is.
    put(work.path(), &at.file("spells"), UNQUOTED);
    assert!(!unit.service.mend_panel(&at, "spells"));
    assert_eq!(at.text("spells").as_deref(), Some(UNQUOTED));
}

#[test]
fn a_mended_file_that_can_t_be_written_back_stays_refused() {
    let fixed = QUOTED;
    let unit = Rig::new(vec![reply(fixed)]).unit();
    let work = tempfile::tempdir().unwrap();
    put(work.path(), "broken.json", UNQUOTED);
    let at = PanelAt {
        work: work.path(),
        storage: PanelStorage::Committed,
        path: Some("broken.json"),
    };
    let file = work.path().join("broken.json");
    let mut permissions = std::fs::metadata(&file).unwrap().permissions();
    permissions.set_readonly(true);
    std::fs::set_permissions(&file, permissions).unwrap();
    assert!(!unit.service.mend_panel(&at, "spells"));
}

#[test]
fn the_common_slips_are_mended_without_a_model() {
    // A brace too many before the next item, as a builder's Overview had.
    let extra = r#"{"tests": [{"inputs": {"in": {"json": {"type": "click"}}}}}], "b": 1}"#;
    let mended = mend_locally(extra).unwrap();
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&mended).unwrap(),
        json!({"tests": [{"inputs": {"in": {"json": {"type": "click"}}}}], "b": 1})
    );
    // A missing comma, and brackets missing at the end.
    let comma = r#"{"a": 1 "b": 2}"#;
    assert_eq!(mend_locally(comma).as_deref(), Some(r#"{"a": 1 ,"b": 2}"#));
    let short = r#"{"a": [1, {"b": 2}"#;
    let mended = mend_locally(short).unwrap();
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&mended).unwrap(),
        json!({"a": [1, {"b": 2}]})
    );
    // What one character can't fix is left for the model.
    assert_eq!(mend_locally(UNQUOTED), None);
    assert_eq!(mend_locally(r#"{"a" 1}"#), None);
    // As many slips as it mends, and one more.
    let six = r#"{"a": 1 "b": 2 "c": 3 "d": 4 "e": 5 "f": 6 "g": 7}"#;
    assert!(parses(&mend_locally(six).unwrap()));
    let seven = r#"{"a": 1 "b": 2 "c": 3 "d": 4 "e": 5 "f": 6 "g": 7 "h": 8}"#;
    assert_eq!(mend_locally(seven), None);
    // Cut short, even inside a string: what is open is closed.
    let cut = r#"{"a": [{"b": "x\"y"#;
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&mend_locally(cut).unwrap()).unwrap(),
        json!({"a": [{"b": "x\"y"}]})
    );
    // A text that parses is its own mend, and a multi-line one is read by
    // line and column.
    assert_eq!(mend_locally("[1]").as_deref(), Some("[1]"));
    let lines = "{\n  \"a\": 1\n  \"b\": 2\n}";
    assert!(parses(&mend_locally(lines).unwrap()));
}

/// The panel files builders wrote in a live run that didn't parse, each
/// mended without a model into a document that keeps a panel's shape.
#[test]
fn builders_broken_panel_files_are_mended_into_panels() {
    let files = [
        // A closer too many in a transform's test, again and again.
        include_str!("fixtures/overview-0163.json"),
        include_str!("fixtures/cut-0641.json"),
        include_str!("fixtures/levels-0090.json"),
        // A test's object left open before its list ends.
        include_str!("fixtures/overview-0091.json"),
        // A closer too many at the very end: removing the nearest one
        // would close `ui` early and hoist its `gap` and `kind`.
        include_str!("fixtures/levels-0102.json"),
    ];
    for text in files {
        assert!(!parses(text));
        let mended = mend_locally(text).expect("mended without a model");
        let doc: serde_json::Value = serde_json::from_str(&mended).unwrap();
        assert!(kept_shape(&doc), "{mended}");
        assert!(doc["ui"].is_object(), "{mended}");
    }
}

#[test]
fn a_mend_that_breaks_a_panel_s_shape_is_not_taken() {
    // Parses, but `gap` has left `ui` for the top.
    let hoisted = json!({"pipeui": 1, "ui": {"kind": "column"}, "gap": 10});
    assert!(!kept_shape(&hoisted));
    // An element's children are elements.
    let flat = json!({"ui": {"kind": "column", "children": [{"kind": "text"}, "gap"]}});
    assert!(!kept_shape(&flat));
    assert!(!kept_shape(&json!({"pipeui": 1, "ui": {"children": 3}})));
    // A document whose `ui` was closed into something else has none.
    assert!(!kept_shape(
        &json!({"pipeui": 1, "transforms": {"t": {"ui": {}}}})
    ));
    // Any JSON but a panel keeps its shape, and a wrapped answer does.
    assert!(kept_shape(&json!({"gap": 10, "items": [1, "a"]})));
    assert!(kept_shape(
        &json!({"id": "a", "title": "A", "pipeui": {"pipeui": 1}})
    ));
    // A tail closer too many: the nearest removal would hoist `gap`.
    let tail =
        r#"{"pipeui": 1, "ui": {"children": [{"kind": "text"}]}], "gap": 10, "kind": "column"}}"#;
    let mended: serde_json::Value = serde_json::from_str(&mend_locally(tail).unwrap()).unwrap();
    assert_eq!(
        mended,
        json!({"pipeui": 1, "ui": {"children": [{"kind": "text"}], "gap": 10, "kind": "column"}})
    );
    // A search that runs out of errors to look at gives up.
    let mut none = 0;
    assert_eq!(search("{\"a\" 1}".to_string(), 3, &mut none), None);
}

#[test]
fn containers_that_name_no_kind_get_the_one_their_fields_say() {
    let mut doc = json!({"ui": {"kind": "column", "children": [
        {"title": "Levels", "children": [{"kind": "table", "id": "t"}]},
        {"children": [{"title": "Inner", "children": []}]},
        {"text": "no children, left for the check"},
        7,
        {"ratio": 0.3, "children": []}
    ]}});
    let given = mend_kinds(&mut doc);
    assert_eq!(
        given,
        [
            "/ui/children/0: card",
            "/ui/children/1: column",
            "/ui/children/1/children/0: card",
            "/ui/children/4: split"
        ]
    );
    assert_eq!(doc["ui"]["children"][0]["kind"], "card");
    assert_eq!(doc["ui"]["children"][1]["kind"], "column");
    assert!(doc["ui"]["children"][2].get("kind").is_none());
    assert!(mend_kinds(&mut json!({"pipeui": 1})).is_empty());
}

#[test]
fn a_builder_s_panel_whose_cards_name_no_kind_is_mended_without_a_model() {
    let unit = Rig::new(Vec::new()).unit();
    let work = tempfile::tempdir().unwrap();
    let at = PanelAt::own(work.path(), PanelStorage::Committed);
    let doc = json!({"pipeui": 1, "ui": {"kind": "column", "children": [
        {"title": "Levels", "children": []}
    ]}});
    put(work.path(), &at.file("levels"), &doc.to_string());
    assert!(unit.service.mend_panel(&at, "levels"));
    let text = at.text("levels").unwrap();
    let mended: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(mended["ui"]["children"][0]["kind"], "card");
    // Broken and kind-less at once: both are mended, still without a model.
    let broken =
        r#"{"pipeui": 1, "ui": {"kind": "column", "children": [{"title": "T", "children": []}}]}}"#;
    put(work.path(), &at.file("levels"), broken);
    assert!(unit.service.mend_panel(&at, "levels"));
    let mended: serde_json::Value = serde_json::from_str(&at.text("levels").unwrap()).unwrap();
    assert_eq!(mended["ui"]["children"][0]["kind"], "card");
    assert_eq!(unit.rig.reasoner.request_count(), 0);
}

#[test]
fn test_values_that_aren_t_literals_are_wrapped_as_json() {
    let mut doc = json!({"transforms": {
        "tiles": {"tests": [{
            "inputs": {
                "items": {"kind": "sprite", "items": []},
                "count": 3,
                "said": {"text": "hi"},
                "lined": {"lines": ["a"]},
                "both": {"json": 1, "text": "x"}
            },
            "expect": {"files": {"json": {"files": []}}, "bare": [1]}
        }]},
        "none": {"kind": "builtin"},
        "odd": {"tests": [{"inputs": 3}]}
    }});
    let wrapped = mend_tests(&mut doc);
    assert_eq!(
        wrapped,
        [
            "/transforms/tiles/tests/0/inputs/both",
            "/transforms/tiles/tests/0/inputs/count",
            "/transforms/tiles/tests/0/inputs/items",
            "/transforms/tiles/tests/0/expect/bare",
        ]
    );
    let test = &doc["transforms"]["tiles"]["tests"][0];
    assert_eq!(
        test["inputs"]["items"],
        json!({"json": {"kind": "sprite", "items": []}})
    );
    assert_eq!(test["inputs"]["said"], json!({"text": "hi"}));
    assert_eq!(test["expect"]["bare"], json!({"json": [1]}));
    assert!(mend_tests(&mut json!({"pipeui": 1})).is_empty());
    // Both slips at once are one shape to mend.
    let mut both = json!({"ui": {"title": "T", "children": []},
                          "transforms": {"t": {"tests": [{"inputs": {"in": 1}, "expect": {}}]}}});
    assert_eq!(mend_shape(&mut both).len(), 2);
}

#[test]
fn transforms_get_their_engine_and_a_command_in_the_root_loses_its_cwd() {
    let mut doc = json!({
        "transforms": {
            "rows": {"src": "transforms/rows.js"},
            "fast": {"src": "transforms/fast.wasm"},
            "pick": {"name": "pick"},
            "kept": {"kind": "js", "src": "a.js"},
            "nothing": {"in": {}},
            "odd": 3
        },
        "commands": {
            "export": {"argv": ["bash", "cut/export.sh"], "cwd": "."},
            "build": {"argv": ["make"], "cwd": "src"},
            "plain": {"argv": ["make"]}
        }
    });
    let mended = mend_nodes(&mut doc);
    assert_eq!(
        mended,
        [
            "/transforms/fast: wasm",
            "/transforms/pick: builtin",
            "/transforms/rows: js",
            "/commands/export/cwd",
        ]
    );
    assert_eq!(doc["transforms"]["rows"]["kind"], "js");
    assert!(doc["transforms"]["nothing"].get("kind").is_none());
    assert!(doc["commands"]["export"].get("cwd").is_none());
    assert_eq!(doc["commands"]["build"]["cwd"], "src");
    assert!(mend_nodes(&mut json!({"pipeui": 1})).is_empty());
}
