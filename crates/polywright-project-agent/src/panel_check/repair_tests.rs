//! The deterministic repairs, on documents of the shapes real builders left
//! (camelCase ids, `*/*` outputs, scripts that pick the selected item), and
//! through the real format checker for the repairs its report leads to.

use std::sync::{Arc, OnceLock};

use pipeui_core::{Code, Diagnostic, Report};
use serde_json::{Value, json};

use super::repair::{structure, told, types};
use super::*;
use crate::PanelValidator;
use crate::tests::designer::put;

/// The JS sandbox, shared: making it compiles the engine once.
fn runner() -> &'static pipeui_wasm::WasmRunner {
    static RUNNER: OnceLock<pipeui_wasm::WasmRunner> = OnceLock::new();
    RUNNER.get_or_init(|| pipeui_wasm::WasmRunner::new(pipeui_wasm::RunnerOptions::default()))
}

/// PolyWright's own panel check, as it runs in the app.
fn real_validator() -> PanelValidator {
    let catalog = polywright_core::pipe_catalog::catalog();
    Arc::new(move |document, assets| pipeui_core::check(document, &catalog, assets, Some(runner())))
}

/// An asset reader with nothing in it.
struct Nothing;

impl pipeui_core::host::AssetReader for Nothing {
    fn read(&self, _: &str, _: &str) -> Result<Option<Arc<[u8]>>, pipeui_core::host::PortError> {
        Ok(None)
    }
}

/// The real check's report on `document`, which reads no assets.
fn report_of(document: &Value) -> Report {
    real_validator()(document, &Nothing)
}

/// Repair `document` as the check does: structure, then what its report
/// leads to. The repaired document and the notes.
fn mended(mut document: Value) -> (Value, Vec<String>) {
    let mut notes = structure(&mut document);
    for _ in 0..2 {
        let report = report_of(&document);
        notes.extend(types(&mut document, &report, &report_of));
    }
    (document, notes)
}

/// A panel around `ui`, with the rest of its members from `rest`.
fn panel(ui: Value, rest: Value) -> Value {
    let mut document = json!({"pipeui": 1, "id": "p", "title": "P", "description": "d", "ui": ui});
    for (key, value) in rest.as_object().unwrap() {
        document[key] = value.clone();
    }
    document
}

#[test]
fn ids_that_break_the_rule_are_renamed_wherever_they_are_named() {
    let document = panel(
        json!({"kind": "column", "children": [
            {"kind": "button", "id": "saveBtn", "label": "Save"},
            {"kind": "text", "id": "status"},
            {"kind": "text"}
        ]}),
        json!({
            "sources": {"myFile": {"kind": "file", "path": "a.json"}},
            "transforms": {"toRows": {"kind": "builtin", "name": "pick", "config": {"pointer": ""}}},
            "commands": {"runIt": {
                "argv": ["x"], "category": "run",
                "params": {"p": {"from": "myFile.value", "pattern": ".*"}},
                "triggers": [{"from": "saveBtn.click"}]
            }},
            "sinks": {"outFile": {"kind": "file", "path": "b.json"}},
            "pipes": [
                {"from": "myFile.value", "to": "status.value", "via": ["toRows"]},
                {"from": "saveBtn.click", "to": "runIt.run"},
                {"from": "toRows.out", "to": "outFile.write"}
            ]
        }),
    );
    let mut fixed = document.clone();
    let notes = structure(&mut fixed);
    assert_eq!(notes.len(), 5, "{notes:?}");
    assert_eq!(
        notes[0],
        "renamed the id `myFile` to `my-file` (ids are lowercase letters, digits, - and _)"
    );
    assert_eq!(fixed["sources"]["my-file"]["path"], "a.json");
    assert!(fixed["sources"].get("myFile").is_none());
    assert!(fixed["transforms"].get("to-rows").is_some());
    assert!(fixed["commands"].get("run-it").is_some());
    assert!(fixed["sinks"].get("out-file").is_some());
    assert_eq!(fixed["ui"]["children"][0]["id"], "save-btn");
    assert_eq!(
        fixed["commands"]["run-it"]["params"]["p"]["from"],
        "my-file.value"
    );
    assert_eq!(
        fixed["commands"]["run-it"]["triggers"][0]["from"],
        "save-btn.click"
    );
    assert_eq!(
        fixed["pipes"],
        json!([
            {"from": "my-file.value", "to": "status.value", "via": ["to-rows"]},
            {"from": "save-btn.click", "to": "run-it.run"},
            {"from": "to-rows.out", "to": "out-file.write"}
        ])
    );
    // Nothing more to mend: the same document again is left as it is.
    assert_eq!(structure(&mut fixed), Vec::<String>::new());
}

#[test]
fn an_id_that_cannot_be_fixed_or_would_clash_is_left_for_the_error() {
    // `aB` would become `a-b`, which exists; `123` stays a bad id; `xY` and
    // `x Y` both want `x-y`, so only the first gets it.
    let document = panel(
        json!({"kind": "column", "children": [
            {"kind": "text", "id": "a-b"},
            {"kind": "text", "id": "aB"},
            {"kind": "text", "id": "123"},
            {"kind": "text", "id": "xY"},
            {"kind": "text", "id": "x Y"}
        ]}),
        json!({}),
    );
    let mut fixed = document.clone();
    let notes = structure(&mut fixed);
    assert_eq!(notes.len(), 1, "{notes:?}");
    let ids: Vec<&str> = fixed["ui"]["children"]
        .as_array()
        .unwrap()
        .iter()
        .map(|child| child["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["a-b", "aB", "123", "x-y", "x Y"]);
}

#[test]
fn an_id_with_a_dot_or_used_in_two_places_is_left_for_the_error() {
    // `a.b` would split a `node.port`; `fooBar` is an element and a sink,
    // and renaming both would still leave one id used twice.
    let document = panel(
        json!({"kind": "column", "children": [
            {"kind": "text", "id": "a.b"},
            {"kind": "text", "id": "fooBar"}
        ]}),
        json!({"sinks": {"fooBar": {"kind": "file", "path": "x.json"}}}),
    );
    let mut fixed = document.clone();
    assert_eq!(structure(&mut fixed), Vec::<String>::new());
    assert_eq!(fixed, document);
}

#[test]
fn an_id_used_twice_is_renumbered_only_when_nothing_refers_to_it() {
    let document = panel(
        json!({"kind": "column", "children": [
            {"kind": "text", "id": "note"},
            {"kind": "text", "id": "note"},
            {"kind": "text", "id": "note-2"},
            {"kind": "button", "id": "go", "label": "Go"}
        ]}),
        json!({
            "sources": {"note": {"kind": "file", "path": "n.json"}},
            "sinks": {"go": {"kind": "file", "path": "g.json"}},
            "pipes": [{"from": "go.click", "to": "go.write"}]
        }),
    );
    let mut fixed = document.clone();
    let notes = structure(&mut fixed);
    assert_eq!(notes.len(), 2, "{notes:?}");
    assert_eq!(
        notes[0],
        "renamed a second use of the id `note` to `note-3`; nothing referred to it"
    );
    assert_eq!(
        notes[1],
        "renamed the sources entry `note`, a second use of that id, to `note-4`; nothing \
         referred to it"
    );
    assert_eq!(fixed["ui"]["children"][1]["id"], "note-3");
    assert!(fixed["sources"].get("note-4").is_some());
    // `go` is a button and a sink and the pipe names it: the error says so.
    assert!(fixed["sinks"].get("go").is_some());
    assert_eq!(fixed["ui"]["children"][3]["id"], "go");
}

/// A list of heroes, a table to pick one, a form for it, and a script that
/// picks the selected hero by its file's name.
fn by_script(pipes: Value) -> Value {
    panel(
        json!({"kind": "column", "children": [
            {"kind": "table", "id": "list"},
            {"kind": "form", "id": "fields", "schema": "hero"}
        ]}),
        json!({
            "edits": ["hero"],
            "sources": {"heroes": {"kind": "items", "of": "hero"}},
            "transforms": {
                "chooser": {"kind": "js", "src": "transforms/selected_hero.js"},
                "other": {"kind": "js", "src": "transforms/other.js"}
            },
            "pipes": pipes
        }),
    )
}

#[test]
fn a_script_that_picks_the_selected_item_gives_way_to_the_selection_builtin() {
    let pipes = json!([
        {"from": "heroes.value", "to": "chooser.items"},
        {"from": "list.select", "to": "chooser.select"},
        {"from": "chooser.rows", "to": "list.value"},
        {"from": "chooser.subject", "to": "fields.subject"}
    ]);
    let mut fixed = by_script(pipes);
    let notes = structure(&mut fixed);
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert_eq!(
        notes[0],
        "removed the script `chooser`, which picked the selected item, and piped its ports \
         through the selection builtin `selection` (added it); its file is unused"
    );
    assert!(fixed["transforms"].get("chooser").is_none());
    assert!(fixed["transforms"].get("other").is_some());
    assert_eq!(
        fixed["transforms"]["selection"],
        json!({"kind": "builtin", "name": "selection"})
    );
    assert_eq!(
        fixed["pipes"],
        json!([
            {"from": "heroes.value", "to": "selection.items"},
            {"from": "list.select", "to": "selection.select"},
            {"from": "selection.rows", "to": "list.value"},
            {"from": "selection.subject", "to": "fields.subject"}
        ])
    );
}

#[test]
fn a_command_that_reads_the_script_follows_it_to_the_builtin() {
    let mut document = by_script(json!([
        {"from": "heroes.value", "to": "chooser.items"},
        {"from": "chooser.subject", "to": "fields.subject"}
    ]));
    document["commands"] = json!({"go": {
        "argv": ["x", "{key}"], "category": "run",
        "params": {"key": {"from": "chooser.key", "pattern": ".*"},
                   "other": {"from": "heroes.value", "pattern": ".*"},
                   "bare": {"from": "elsewhere", "pattern": ".*"}},
        "triggers": [{"from": "chooser.item"}]
    }});
    let notes = structure(&mut document);
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert_eq!(
        document["commands"]["go"]["params"]["key"]["from"],
        "selection.key"
    );
    assert_eq!(
        document["commands"]["go"]["triggers"][0]["from"],
        "selection.item"
    );
}

#[test]
fn the_selection_builtin_the_panel_has_is_used_and_repeated_pipes_are_dropped() {
    // The script is found by its id, too, and the builtin is `open`.
    let mut document = by_script(json!([
        {"from": "heroes.value", "to": "open.items"},
        {"from": "heroes.value", "to": "selected-hero.items"},
        {"from": "selected-hero.subject", "to": "fields.subject"}
    ]));
    document["transforms"]["open"] = json!({"kind": "builtin", "name": "selection"});
    document["transforms"]["selected-hero"] = document["transforms"]["chooser"].clone();
    document["transforms"]["selected-hero"]["src"] = json!("transforms/hero.js");
    document["transforms"]
        .as_object_mut()
        .unwrap()
        .remove("chooser");
    let notes = structure(&mut document);
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert!(notes[0].ends_with("the selection builtin `open` (used it); its file is unused"));
    assert_eq!(
        document["pipes"],
        json!([
            {"from": "heroes.value", "to": "open.items"},
            {"from": "open.subject", "to": "fields.subject"}
        ])
    );
}

#[test]
fn a_script_is_left_when_the_builtin_could_not_stand_in_for_it() {
    let each = |document: Value| {
        let mut fixed = document.clone();
        assert_eq!(structure(&mut fixed), Vec::<String>::new());
        assert_eq!(fixed, document);
    };
    // It is also a `via`.
    each(by_script(json!([
        {"from": "heroes.value", "to": "fields.value", "via": ["chooser"]},
        {"from": "chooser.rows", "to": "list.value"}
    ])));
    // It has a port the builtin hasn't, in or out.
    each(by_script(json!([
        {"from": "heroes.value", "to": "chooser.heroes"},
        {"from": "chooser.rows", "to": "list.value"}
    ])));
    each(by_script(json!([
        {"from": "heroes.value", "to": "chooser.items"},
        {"from": "chooser.table", "to": "list.value"}
    ])));
    // Nothing leaves it.
    each(by_script(
        json!([{"from": "heroes.value", "to": "chooser.items"}]),
    ));
    // The panel has two selection builtins already.
    let mut two = by_script(json!([
        {"from": "heroes.value", "to": "chooser.items"},
        {"from": "chooser.rows", "to": "list.value"}
    ]));
    two["transforms"]["one"] = json!({"kind": "builtin", "name": "selection"});
    two["transforms"]["two"] = json!({"kind": "builtin", "name": "selection"});
    each(two);
    // No `items` feed: nothing says what it picks from.
    each(by_script(json!([
        {"from": "list.select", "to": "chooser.select"},
        {"from": "chooser.rows", "to": "list.value"}
    ])));
    // A command reads a port the builtin hasn't.
    let mut command = by_script(json!([
        {"from": "heroes.value", "to": "chooser.items"},
        {"from": "chooser.rows", "to": "list.value"}
    ]));
    command["commands"] = json!({"go": {"argv": ["x"], "category": "run",
        "params": {"p": {"from": "chooser.table", "pattern": ".*"}}}});
    each(command);
    // The script declares a port the builtin hasn't.
    let mut declared = by_script(json!([
        {"from": "heroes.value", "to": "chooser.items"},
        {"from": "chooser.rows", "to": "list.value"}
    ]));
    declared["transforms"]["chooser"]["in"] =
        json!({"items": "application/json", "extra": "text/plain"});
    each(declared.clone());
    declared["transforms"]["chooser"]["in"] = json!({"items": "application/json"});
    declared["transforms"]["chooser"]["out"] = json!({"table": "application/json"});
    each(declared.clone());
    // The selection the panel has is fed by something else already.
    let mut crowded = by_script(json!([
        {"from": "heroes.value", "to": "chooser.items"},
        {"from": "other-heroes.value", "to": "open.items"},
        {"from": "chooser.rows", "to": "list.value"}
    ]));
    crowded["transforms"]["open"] = json!({"kind": "builtin", "name": "selection"});
    each(crowded);
    // Only a name that starts the word is a stand-in.
    let mut named = by_script(json!([
        {"from": "heroes.value", "to": "selectedness.items"},
        {"from": "selectedness.rows", "to": "list.value"}
    ]));
    named["transforms"]
        .as_object_mut()
        .unwrap()
        .remove("chooser");
    named["transforms"]["selectedness"] = json!({"kind": "js", "src": "transforms/x.js"});
    each(named);
    // A builtin or a script of another name is not a stand-in.
    let mut other = by_script(json!([
        {"from": "heroes.value", "to": "other.items"},
        {"from": "other.rows", "to": "list.value"}
    ]));
    other["transforms"]
        .as_object_mut()
        .unwrap()
        .remove("chooser");
    other["transforms"]["selected-too"] = json!({"kind": "builtin", "name": "pick"});
    each(other);
}

#[test]
fn a_transform_output_left_as_any_type_takes_the_type_its_pipe_takes() {
    // `*/*` is no media type for a port to carry: the check says bad-mime
    // at the output. One pipe takes only a series, one takes JSON, and one
    // takes several types, so that one is left for its builder.
    let document = panel(
        json!({"kind": "column", "children": [
            {"kind": "chart", "id": "graph"},
            {"kind": "table", "id": "rows"},
            {"kind": "badge", "id": "tag"}
        ]}),
        json!({
            "sources": {"data": {"kind": "file", "path": "data/x.json"}},
            "transforms": {
                "to-graph": {"kind": "builtin", "name": "pick", "config": {"pointer": ""},
                             "out": {"out": "*/*"}},
                "to-rows": {"kind": "builtin", "name": "pick", "config": {"pointer": ""},
                            "out": {"out": {"mime": "*/*", "mode": "value"}}},
                "to-tag": {"kind": "builtin", "name": "pick", "config": {"pointer": ""},
                           "out": {"out": "*/*"}}
            },
            "pipes": [
                {"from": "data.value", "to": "graph.value", "via": ["to-graph"]},
                {"from": "data.value", "to": "rows.value", "via": ["to-rows"]},
                {"from": "data.value", "to": "tag.value", "via": ["to-tag"]}
            ]
        }),
    );
    let report = report_of(&document);
    assert!(
        report
            .errors
            .iter()
            .any(|e| e.code == Code::BadMime && e.pointer == "/transforms/to-graph/out/out"),
        "{}",
        report.grouped()
    );
    let mut fixed = document.clone();
    let notes = types(&mut fixed, &report, &report_of);
    assert_eq!(
        notes,
        [
            "declared the output `to-graph.out` as `application/vnd.pipeui.series+json`, the \
             type its pipe takes, in place of `*/*`",
            "declared the output `to-rows.out` as `application/json`, the type its pipe takes, \
             in place of `*/*`"
        ]
    );
    assert_eq!(
        fixed["transforms"]["to-graph"]["out"]["out"],
        "application/vnd.pipeui.series+json"
    );
    assert_eq!(
        fixed["transforms"]["to-rows"]["out"]["out"],
        json!({"mime": "application/json", "mode": "value"})
    );
    assert_eq!(fixed["transforms"]["to-tag"]["out"]["out"], "*/*");
    // Nothing is left to change in what the report names, and an output
    // that is not `*/*` is never touched.
    let again = types(&mut fixed.clone(), &report_of(&fixed), &report_of);
    assert_eq!(again, Vec::<String>::new());
    let mut json_out = fixed.clone();
    json_out["transforms"]["to-rows"]["out"]["out"] = json!("text/plain");
    let fake = Report {
        errors: vec![Diagnostic::new(
            Code::BadMime,
            "/transforms/to-rows/out/out",
            "\"*/*\" is not a media type",
        )],
        ..Report::default()
    };
    assert_eq!(
        types(&mut json_out, &fake, &report_of),
        Vec::<String>::new()
    );
    // A pointer that is not an output of a transform names no output.
    let elsewhere = Report {
        errors: vec![Diagnostic::new(Code::BadMime, "/sources/data/mime", "bad")],
        ..Report::default()
    };
    assert_eq!(
        types(&mut json_out, &elsewhere, &report_of),
        Vec::<String>::new()
    );
}

/// A JSON file, piped to a chart: a series, which the `to-series` builtin
/// alone makes of JSON.
fn json_to_chart(via: Value) -> Value {
    panel(
        json!({"kind": "column", "children": [{"kind": "chart", "id": "graph"}]}),
        json!({
            "sources": {"data": {"kind": "file", "path": "data/x.json"}},
            "transforms": {"keep": {"kind": "builtin", "name": "pick", "config": {"pointer": ""}}},
            "pipes": [{"from": "data.value", "to": "graph.value", "via": via}]
        }),
    )
}

#[test]
fn a_pipe_that_needs_the_one_converting_builtin_gets_it() {
    let (fixed, notes) = mended(json_to_chart(json!([])));
    assert_eq!(
        fixed["transforms"]["bridge-to-series"],
        json!({"kind": "builtin", "name": "to-series"})
    );
    assert_eq!(fixed["pipes"][0]["via"], json!(["bridge-to-series"]));
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert!(
        notes[0].starts_with(
            "added the `to-series` builtin as `bridge-to-series` to the pipe from `data.value`"
        ),
        "{notes:?}"
    );
    assert!(report_of(&fixed).is_ok(), "{}", report_of(&fixed).grouped());
    // After a transform already in the pipe, where the types fail.
    let (fixed, _) = mended(json_to_chart(json!(["keep"])));
    assert_eq!(
        fixed["pipes"][0]["via"],
        json!(["keep", "bridge-to-series"])
    );
    assert!(report_of(&fixed).is_ok());
    // A bridge the panel has already is shared.
    let mut twice = json_to_chart(json!([]));
    twice["ui"] = json!({"kind": "column", "children": [
        {"kind": "chart", "id": "graph"}, {"kind": "chart", "id": "again"}
    ]});
    let more = json!({"from": "data.value", "to": "again.value"});
    twice["pipes"].as_array_mut().unwrap().push(more);
    let (fixed, notes) = mended(twice);
    assert_eq!(notes.len(), 2, "{notes:?}");
    assert_eq!(fixed["pipes"][1]["via"], json!(["bridge-to-series"]));
    assert_eq!(fixed["transforms"].as_object().unwrap().len(), 2);
    // Another node of that name is not shared.
    let mut taken = json_to_chart(json!([]));
    taken["transforms"]["bridge-to-series"] =
        json!({"kind": "builtin", "name": "pick", "config": {"pointer": ""}});
    let (fixed, _) = mended(taken);
    assert_eq!(fixed["pipes"][0]["via"], json!(["bridge-to-series-2"]));
    // A panel with no transforms at all gets its first.
    let mut bare = json_to_chart(json!([]));
    bare.as_object_mut().unwrap().remove("transforms");
    let (fixed, _) = mended(bare);
    assert_eq!(fixed["transforms"].as_object().unwrap().len(), 1);
}

#[test]
fn a_mismatch_with_no_single_converter_is_left_for_the_error() {
    // CSV into a badge: no builtin turns it into a status or text.
    let document = panel(
        json!({"kind": "badge", "id": "tag"}),
        json!({
            "sources": {"data": {"kind": "file", "path": "data/x.csv"}},
            "pipes": [{"from": "data.value", "to": "tag.value"}]
        }),
    );
    let report = report_of(&document);
    assert!(report.errors.iter().any(|e| e.code == Code::MimeMismatch));
    let mut same = document.clone();
    assert_eq!(types(&mut same, &report, &report_of), Vec::<String>::new());
    assert_eq!(same, document);
    // A message that isn't worded as a mismatch, or points at no pipe.
    let odd = |pointer: &str, message: &str| Report {
        errors: vec![Diagnostic::new(Code::MimeMismatch, pointer, message)],
        ..Report::default()
    };
    let words = "data.value emits application/json, which graph.value doesn't accept; it \
                 accepts application/vnd.pipeui.series+json";
    let mut chart = json_to_chart(json!([]));
    for report in [
        odd("/pipes/0", "something else"),
        odd("/pipes/0", "a emits b"),
        odd("/pipes/0", "a emits b, which c is odd"),
        odd("/ui", words),
        odd("/pipes/x", words),
        odd("/pipes/9", words),
    ] {
        assert_eq!(types(&mut chart, &report, &report_of), Vec::<String>::new());
    }
    assert!(chart["transforms"].get("bridge-to-series").is_none());
}

#[test]
fn the_notes_are_told_as_a_list() {
    let notes = ["did a".to_owned(), "did b".to_owned()];
    let text = told(&notes, true);
    assert_eq!(
        text,
        "PolyWright repaired these in your file (already done; check again, don't redo them):\n\
         - did a\n- did b"
    );
    assert_eq!(
        told(&notes, false),
        "PolyWright repaired these while checking (your file is as you left it; the panel \
         lands with them):\n- did a\n- did b"
    );
}

/// The check's arguments for the panel `p`, whose file holds `document`.
fn written(site: &CheckSite, document: &Value) -> Value {
    let file = crate::pipeline::panel_file(site.storage, "p");
    put(&site.work, &file, &document.to_string());
    json!({"id": "p", "title": "P", "description": "d"})
}

/// The check's arguments for the panel `p`, whose file is already written.
fn written_args() -> Value {
    json!({"id": "p", "title": "P", "description": "d"})
}

/// A site for a workspace in `root`.
fn site(root: &std::path::Path) -> CheckSite {
    CheckSite {
        work: root.join("work"),
        project: root.join("project"),
        storage: polywright_core::panel::PanelStorage::Committed,
        look_wait: std::time::Duration::ZERO,
    }
}

#[test]
fn the_check_repairs_what_it_can_and_says_so_whether_the_panel_is_clean_or_not() {
    let temp = tempfile::tempdir().unwrap();
    let site = site(temp.path());
    let validate = real_validator();
    // Clean once repaired: a camelCase id, and a series the bridge makes.
    let mut document = json_to_chart(json!([]));
    document["ui"]["children"][0]["id"] = json!("chartView");
    document["pipes"][0]["to"] = json!("chartView.value");
    let (text, error) = check(&validate, None, &site, &written(&site, &document));
    assert!(!error, "{text}");
    assert!(text.starts_with(&format!("p: {CLEAN}")), "{text}");
    assert!(
        text.contains("PolyWright repaired these in your file"),
        "{text}"
    );
    assert!(
        text.contains("- renamed the id `chartView` to `chart-view`"),
        "{text}"
    );
    assert!(text.contains("- added the `to-series` builtin"), "{text}");
    // The repairs are in the builder's own file, so its next edit sees them.
    let file = std::fs::read_to_string(site.work.join(".polywright/panels/p.yaml")).unwrap();
    assert!(
        file.contains("chart-view") && !file.contains("chartView"),
        "{file}"
    );
    assert!(file.contains("bridge-to-series"), "{file}");
    // Checked again, nothing is left to repair.
    let (again, error) = check(&validate, None, &site, &written_args());
    assert!(!error && !again.contains("repaired"), "{again}");

    // Not clean: the format's errors come first, then what was repaired,
    // and the pipe is named by its ends.
    let mut broken = json_to_chart(json!([]));
    broken["ui"]["children"][0]["id"] = json!("chartView");
    broken["pipes"][0]["to"] = json!("chartView.value");
    broken["pipes"][0]["from"] = json!("daat.value");
    let (text, error) = check(&validate, None, &site, &written(&site, &broken));
    assert!(error, "{text}");
    assert!(
        text.contains("pipe \"daat.value\" -> \"chart-view.value\""),
        "{text}"
    );
    assert!(
        text.contains("Patch: change this pipe's \"from\" to an end that exists"),
        "{text}"
    );
    assert!(!text.contains("/pipes/0"), "{text}");
    assert!(text.contains("- renamed the id `chartView`"), "{text}");
    let errors = text.find("error[").unwrap();
    assert!(errors < text.find("PolyWright repaired").unwrap(), "{text}");
}

#[test]
fn an_editor_without_its_subject_is_refused_after_the_repairs_are_told() {
    let temp = tempfile::tempdir().unwrap();
    let site = site(temp.path());
    let document = panel(
        json!({"kind": "column", "children": [
            {"kind": "form", "id": "heroForm", "schema": "hero"}
        ]}),
        json!({
            "edits": ["hero"],
            "schemas": {"hero": {"type": "object", "properties": {"name": {"type": "string"}}}},
            "sinks": {"update": {"kind": "item_update", "of": "hero"}},
            "pipes": [{"from": "heroForm.submit", "to": "update.update"}]
        }),
    );
    let (text, error) = check(&real_validator(), None, &site, &written(&site, &document));
    assert!(error, "{text}");
    assert!(
        text.contains("pipe `selection.subject` to `hero-form.subject`"),
        "{text}"
    );
    assert!(
        text.contains("- renamed the id `heroForm` to `hero-form`"),
        "{text}"
    );
}

#[test]
fn a_type_left_as_any_is_repaired_by_the_check_itself() {
    let temp = tempfile::tempdir().unwrap();
    let site = site(temp.path());
    let document = panel(
        json!({"kind": "column", "children": [{"kind": "chart", "id": "graph"}]}),
        json!({
            "sources": {"data": {"kind": "file", "path": "data/x.json"}},
            "transforms": {"to-graph": {"kind": "builtin", "name": "pick",
                "config": {"pointer": ""}, "out": {"out": "*/*"}}},
            "pipes": [{"from": "data.value", "to": "graph.value", "via": ["to-graph"]}]
        }),
    );
    let (text, error) = check(&real_validator(), None, &site, &written(&site, &document));
    assert!(!error, "{text}");
    assert!(
        text.contains(
            "- declared the output `to-graph.out` as `application/vnd.pipeui.series+json`"
        ),
        "{text}"
    );
}

#[test]
fn the_checkers_own_mismatch_is_what_the_repair_reads() {
    // The repair reads the checker's English; this holds that its wording
    // and the parse stay together.
    let document = panel(
        json!({"kind": "badge", "id": "tag"}),
        json!({
            "sources": {"data": {"kind": "file", "path": "data/x.csv"}},
            "pipes": [{"from": "data.value", "to": "tag.value"}]
        }),
    );
    let report = report_of(&document);
    let error = report
        .errors
        .iter()
        .find(|e| e.code == Code::MimeMismatch)
        .unwrap();
    let found = super::repair::Mismatch::parse(&error.message).unwrap();
    assert_eq!(found.from, "data.value");
    assert_eq!(found.produced, ["text/csv"]);
    assert!(
        found.accepts.contains(&"text/plain".to_owned()),
        "{:?}",
        found.accepts
    );
}

#[test]
fn only_a_builtin_that_needs_no_configuration_is_inserted_unasked() {
    // `template` turns JSON into Markdown, but it needs a template: the
    // error hints at it, and the repair leaves it.
    let words = "data.value emits application/json, which view.value doesn't accept; it \
                 accepts text/markdown";
    let mut document = panel(
        json!({"kind": "markdown", "id": "view"}),
        json!({
            "sources": {"data": {"kind": "file", "path": "data/x.json"}},
            "pipes": [{"from": "data.value", "to": "view.value"}]
        }),
    );
    let before = document.clone();
    let report = Report {
        errors: vec![Diagnostic::new(Code::MimeMismatch, "/pipes/0", words)],
        ..Report::default()
    };
    assert_eq!(
        types(&mut document, &report, &report_of),
        Vec::<String>::new()
    );
    assert_eq!(document, before);
    // A pipe whose modes fail too needs more than a converter.
    let mut chart = json_to_chart(json!([]));
    let both = Report {
        errors: vec![
            Diagnostic::new(
                Code::MimeMismatch,
                "/pipes/0",
                "data.value emits application/json, which graph.value doesn't accept; it \
                 accepts application/vnd.pipeui.series+json",
            ),
            Diagnostic::new(Code::ModeMismatch, "/pipes/0", "a stream"),
        ],
        ..Report::default()
    };
    assert_eq!(types(&mut chart, &both, &report_of), Vec::<String>::new());
    assert!(chart["transforms"].get("bridge-to-series").is_none());
}

#[test]
fn a_type_left_as_any_is_not_made_json_unless_the_pipe_says_json() {
    // A sink that takes anything says nothing about JSON: the error stays.
    let document = panel(
        json!({"kind": "button", "id": "go", "label": "Go"}),
        json!({
            "sources": {"data": {"kind": "file", "path": "data/x.json"}},
            "transforms": {"loose": {"kind": "builtin", "name": "pick",
                "config": {"pointer": ""}, "out": {"out": "*/*"}}},
            "sinks": {"ask": {"kind": "agent"}},
            "pipes": [{"from": "data.value", "to": "ask.send", "via": ["loose"]}]
        }),
    );
    let report = report_of(&document);
    let mut same = document.clone();
    assert_eq!(types(&mut same, &report, &report_of), Vec::<String>::new());
    assert_eq!(same["transforms"]["loose"]["out"]["out"], "*/*");
}

#[test]
fn a_file_that_cannot_be_written_is_checked_as_it_is_and_one_named_by_path_is_not_touched() {
    let temp = tempfile::tempdir().unwrap();
    let site = site(temp.path());
    let mut document = json_to_chart(json!([]));
    document["ui"]["children"][0]["id"] = json!("chartView");
    document["pipes"][0]["to"] = json!("chartView.value");
    let args = written(&site, &document);
    let file = site.work.join(".polywright/panels/p.yaml");
    let original = std::fs::read_to_string(&file).unwrap();
    // Named by path, it is another file, not the panel's own.
    let by_path = json!({"path": ".polywright/panels/p.yaml", "id": "p"});
    let (text, error) = check(&real_validator(), None, &site, &by_path);
    assert!(!error, "{text}");
    assert!(
        !text.contains("in your file") && text.contains("while checking"),
        "{text}"
    );
    assert_eq!(std::fs::read_to_string(&file).unwrap(), original);
    // A read-only file keeps the builder's text; the check still repairs
    // what it checks, and says nothing about the file.
    let mut permissions = std::fs::metadata(&file).unwrap().permissions();
    permissions.set_readonly(true);
    std::fs::set_permissions(&file, permissions).unwrap();
    let _trace = polywright_testkit::tracing_guard();
    let (text, error) = check(&real_validator(), None, &site, &args);
    assert!(!error && text.contains("while checking"), "{text}");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), original);
}

/// A panel `p` whose file is read-only, so that the check can only repair
/// what it reads of it.
fn locked(site: &CheckSite, document: &Value) -> Value {
    let args = written(site, document);
    let file = site.work.join(".polywright/panels/p.yaml");
    let mut permissions = std::fs::metadata(&file).unwrap().permissions();
    permissions.set_readonly(true);
    std::fs::set_permissions(&file, permissions).unwrap();
    args
}

#[test]
fn repairs_the_file_cannot_hold_are_still_made_in_what_the_check_reads() {
    let _trace = polywright_testkit::tracing_guard();
    let temp = tempfile::tempdir().unwrap();
    let site = site(temp.path());
    // A `*/*` output the file keeps, and the pipe's type found by a trial.
    let document = panel(
        json!({"kind": "column", "children": [{"kind": "chart", "id": "graph"}]}),
        json!({
            "sources": {"data": {"kind": "file", "path": "data/x.json"}},
            "transforms": {"to-graph": {"kind": "builtin", "name": "pick",
                "config": {"pointer": ""}, "out": {"out": "*/*"}}},
            "pipes": [{"from": "data.value", "to": "graph.value", "via": ["to-graph"]}]
        }),
    );
    let args = locked(&site, &document);
    let (text, error) = check(&real_validator(), None, &site, &args);
    assert!(!error, "{text}");
    assert!(
        text.contains("while checking") && text.contains("- declared the output `to-graph.out`"),
        "{text}"
    );
}

#[test]
fn a_panel_that_still_fails_says_what_was_repaired_in_what_it_read() {
    let _trace = polywright_testkit::tracing_guard();
    let temp = tempfile::tempdir().unwrap();
    let site = site(temp.path());
    let mut document = json_to_chart(json!([]));
    document["ui"]["children"][0]["id"] = json!("chartView");
    document["pipes"][0]["to"] = json!("chartView.value");
    document["pipes"][0]["from"] = json!("daat.value");
    let args = locked(&site, &document);
    let (text, error) = check(&real_validator(), None, &site, &args);
    assert!(error, "{text}");
    assert!(
        text.contains("while checking") && text.contains("- renamed the id `chartView`"),
        "{text}"
    );
}
