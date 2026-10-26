//! Tests for the compiler: one per diagnostic code at least, each checking
//! the exact pointer, plus the shape of the compiled graph.

mod by_user_tests;
mod check_tests;
mod graph_tests;
mod surface_tests;

use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::{Value, json};

use super::*;
use crate::diag::{Code, Diagnostic};
use crate::host::PortError;

/// In-memory panel assets.
#[derive(Default)]
pub(super) struct Assets(pub BTreeMap<String, Vec<u8>>);

impl Assets {
    /// Assets with these (path, content) pairs.
    pub fn with(pairs: &[(&str, &str)]) -> Self {
        Self(
            pairs
                .iter()
                .map(|(path, text)| ((*path).to_owned(), text.as_bytes().to_vec()))
                .collect(),
        )
    }
}

impl AssetReader for Assets {
    fn read(&self, _panel: &str, path: &str) -> Result<Option<Arc<[u8]>>, PortError> {
        if path.starts_with("broken/") {
            return Err(PortError::new(
                crate::host::PortErrorKind::Io,
                "disk on fire",
            ));
        }
        Ok(self.0.get(path).map(|bytes| Arc::from(bytes.as_slice())))
    }
}

/// A minimal valid document with `extra` merged into its top level.
pub(super) fn doc(extra: Value) -> Value {
    let mut base = json!({
        "pipeui": 1, "id": "t", "title": "T",
        "ui": {"kind": "column", "children": []}
    });
    if let (Some(base), Some(extra)) = (base.as_object_mut(), extra.as_object()) {
        for (key, value) in extra {
            base.insert(key.clone(), value.clone());
        }
    }
    base
}

/// `ui` with `children` as a column's children.
pub(super) fn column(children: Value) -> Value {
    json!({"kind": "column", "children": children})
}

/// The errors compiling `doc` gives, with no assets.
pub(super) fn errors(doc: &Value) -> Vec<Diagnostic> {
    errors_with(doc, &Assets::default())
}

/// The errors compiling `doc` gives with `assets`.
pub(super) fn errors_with(doc: &Value, assets: &Assets) -> Vec<Diagnostic> {
    match compile(doc, &Catalog::baseline(), assets) {
        Ok(_) => Vec::new(),
        Err(report) => report.errors,
    }
}

/// The warnings of a document that compiles.
pub(super) fn warnings(doc: &Value) -> Vec<Diagnostic> {
    compile(doc, &Catalog::baseline(), &Assets::default())
        .unwrap_or_else(|report| unreachable!("{report}"))
        .warnings
        .warnings
}

/// Assert `doc` has an error of `code` at `pointer` whose message contains
/// `text`; return it.
#[track_caller]
pub(super) fn expect(doc: &Value, code: Code, pointer: &str, text: &str) -> Diagnostic {
    expect_in(&errors(doc), code, pointer, text)
}

/// [`expect`] over a list of diagnostics.
#[track_caller]
pub(super) fn expect_in(found: &[Diagnostic], code: Code, pointer: &str, text: &str) -> Diagnostic {
    found
        .iter()
        .find(|d| d.code == code && d.pointer == pointer && d.message.contains(text))
        .cloned()
        .unwrap_or_else(|| unreachable!("no {code} at {pointer:?} with {text:?} in {found:#?}"))
}

#[test]
fn a_minimal_document_compiles() {
    let compiled = compile(&doc(json!({})), &Catalog::baseline(), &Assets::default()).unwrap();
    assert!(compiled.nodes.is_empty() && compiled.edges.is_empty() && compiled.order.is_empty());
    assert!(compiled.warnings.is_ok());
    let report = check(
        &doc(json!({})),
        &Catalog::baseline(),
        &Assets::default(),
        None,
    );
    assert_eq!(report, Report::new());
}

#[test]
fn json_and_version() {
    expect(
        &json!([1]),
        Code::WrongType,
        "",
        "a panel is a JSON object, not an array",
    );
    let d = expect(
        &json!({"id": "x"}),
        Code::Version,
        "",
        "no \"pipeui\": 1 marker",
    );
    assert!(d.hint.unwrap().contains("{\"pipeui\": 1"));
    expect(&json!({"pipeui": 2}), Code::Version, "", "marker");
}

#[test]
fn unknown_and_missing_keys() {
    let d = expect(
        &doc(json!({"titel": "x"})),
        Code::UnknownKey,
        "/titel",
        "the panel doesn't take \"titel\"",
    );
    assert_eq!(d.hint.as_deref(), Some("did you mean \"title\"?"));
    let d = expect(
        &doc(json!({"zzzzzz": 1})),
        Code::UnknownKey,
        "/zzzzzz",
        "it takes pipeui, id",
    );
    assert_eq!(d.hint, None);
    let mut no_title = doc(json!({}));
    no_title.as_object_mut().unwrap().remove("title");
    let d = expect(&no_title, Code::MissingKey, "", "the panel needs \"title\"");
    assert_eq!(d.hint.as_deref(), Some("title: The panel's title."));
    expect(
        &doc(json!({"sources": {"s": {"path": "a"}}})),
        Code::MissingKey,
        "/sources/s",
        "\"s\" needs a \"kind\"",
    );
    expect(
        &doc(json!({"ui": {"children": []}})),
        Code::MissingKey,
        "/ui",
        "the element has no \"kind\"",
    );
    expect(
        &doc(json!({"ui": column(json!([{"kind": "button"}]))})),
        Code::MissingKey,
        "/ui/children/0",
        "a button needs \"label\"",
    );
    expect(
        &doc(json!({"sources": {"s": {"kind": "file", "path": "a", "extra": 1}}})),
        Code::UnknownKey,
        "/sources/s/extra",
        "a file \"s\" doesn't take \"extra\"",
    );
}

#[test]
fn wrong_types() {
    let cases = [
        (
            json!({"title": 3}),
            "/title",
            "title is a string, not a number 3",
        ),
        (json!({"ui": 3}), "/ui", "an element is an object"),
        (json!({"ui": {"kind": 3}}), "/ui/kind", "kind is a string"),
        (
            json!({"ui": {"kind": "column", "children": 3}}),
            "/ui/children",
            "children is an array of elements",
        ),
        (json!({"sources": 3}), "/sources", "sources is an object"),
        (json!({"sources": {"s": 3}}), "/sources/s", "s is an object"),
        (
            json!({"sources": {"s": {"kind": 3}}}),
            "/sources/s/kind",
            "kind is a string",
        ),
        (
            json!({"sources": {"s": {"kind": "timer", "every_ms": "1"}}}),
            "/sources/s/every_ms",
            "every_ms is a whole number",
        ),
        (
            json!({"sources": {"s": {"kind": "timer", "every_ms": 100, "immediate": 1}}}),
            "/sources/s/immediate",
            "immediate is true or false",
        ),
        (
            json!({"sources": {"s": {"kind": "files", "globs": "a"}}}),
            "/sources/s/globs",
            "globs is an array",
        ),
        (json!({"pipes": [3]}), "/pipes/0", "pipes is an object"),
        (
            json!({"transforms": {"t": {"kind": "builtin", "name": "pick", "in": {"a": 3}}}}),
            "/transforms/t/in/a",
            "a is a media type or {\"mime\": ...}",
        ),
        (
            json!({"transforms": {"t": {"kind": "builtin", "name": "pick", "tests": [{"inputs": {"in": 3}, "expect": {}}]}}}),
            "/transforms/t/tests/0/inputs/in",
            "in is an object",
        ),
        (
            json!({"commands": {"c": {"argv": "x", "category": "make"}}}),
            "/commands/c/argv",
            "argv is an array",
        ),
        (
            json!({"commands": {"c": {"argv": ["x"], "category": 3}}}),
            "/commands/c/category",
            "category is a string",
        ),
        (
            json!({"sources": {"f": {"kind": "file", "path": 3}}}),
            "/sources/f/path",
            "path is a string, not a number 3",
        ),
        (
            json!({"ui": {"kind": "webview", "serve": {"dir": "s"}, "fill": true, "ports": 3}}),
            "/ui/ports",
            "ports is an object",
        ),
    ];
    for (extra, pointer, text) in cases {
        expect(&doc(extra), Code::WrongType, pointer, text);
    }
}

#[test]
fn bad_values() {
    let cases = [
        (json!({"title": ""}), "/title", "title is empty"),
        (
            json!({"commands": {"c": {"argv": ["x"], "category": "buld"}}}),
            "/commands/c/category",
            "category is \"buld\"; it must be one of check",
        ),
        (
            json!({"sources": {"s": {"kind": "timer", "every_ms": 5}}}),
            "/sources/s/every_ms",
            "every_ms is 5; it must be from 100 to 86400000",
        ),
        (
            json!({"sources": {"s": {"kind": "fiel", "path": "a"}}}),
            "/sources/s/kind",
            "\"s\" has the kind \"fiel\"; it must be one of file",
        ),
        (
            json!({"commands": {"c": {"argv": ["x"], "category": "make", "env": {"1X": "a"}}}}),
            "/commands/c/env/1X",
            "not an environment variable name",
        ),
        (
            json!({"commands": {"c": {"argv": ["x"], "category": "make", "params": {"p": {"from": "a.b", "pointer": "x", "enum": ["a"]}}}}}),
            "/commands/c/params/p/pointer",
            "\"x\" is not a JSON Pointer: it is \"\" or starts with \"/\"",
        ),
        (
            json!({"commands": {"c": {"argv": ["x"], "category": "make", "params": {"p": {"from": "a.b", "pointer": "/~2", "enum": ["a"]}}}}}),
            "/commands/c/params/p/pointer",
            "\"/~2\" is not a JSON Pointer: every \"~\"",
        ),
        (
            json!({"transforms": {"t": {"kind": "builtin", "name": "pick", "tests": [{"inputs": {"in": {"json": 1, "text": "x"}}, "expect": {}}]}}}),
            "/transforms/t/tests/0/inputs/in",
            "in is one literal",
        ),
    ];
    for (extra, pointer, text) in cases {
        expect(&doc(extra), Code::BadValue, pointer, text);
    }
    let d = expect(
        &doc(json!({"sources": {"s": {"kind": "fiel", "path": "a"}}})),
        Code::BadValue,
        "/sources/s/kind",
        "fiel",
    );
    assert_eq!(d.hint.as_deref(), Some("did you mean \"file\"?"));
    expect(
        &doc(
            json!({"transforms": {"t": {"kind": "builtin", "name": "pick", "tests": [{"inputs": {"in": {"jsn": 1}}, "expect": {}}]}}}),
        ),
        Code::UnknownKey,
        "/transforms/t/tests/0/inputs/in/jsn",
        "in doesn't take \"jsn\"",
    );
}

#[test]
fn bad_ids() {
    expect(
        &doc(json!({"id": "Bad"})),
        Code::BadId,
        "/id",
        "\"Bad\" is not a panel id",
    );
    expect(
        &doc(json!({"sources": {"Bad": {"kind": "panel"}}})),
        Code::BadId,
        "/sources/Bad",
        "\"Bad\" is not an id",
    );
    expect(
        &doc(json!({"ui": {"kind": "text", "id": "1x"}})),
        Code::BadId,
        "/ui/id",
        "\"1x\" is not an id",
    );
    expect(
        &doc(json!({"sources": {"s": {"kind": "state", "key": "K"}}})),
        Code::BadId,
        "/sources/s/key",
        "\"K\" is not an id",
    );
}

#[test]
fn duplicate_ids() {
    let d = expect(
        &doc(json!({
            "ui": {"kind": "text", "id": "s"},
            "sources": {"s": {"kind": "panel"}}
        })),
        Code::DuplicateId,
        "/sources/s",
        "the id \"s\" is already used at /ui",
    );
    assert!(d.hint.unwrap().contains("its own id"));
    let twice = doc(json!({"ui": column(json!([
        {"kind": "text", "id": "a"}, {"kind": "text", "id": "a"}
    ]))}));
    expect(
        &twice,
        Code::DuplicateId,
        "/ui/children/1",
        "already used at /ui/children/0",
    );
}

#[test]
fn unknown_kinds_and_props() {
    let d = expect(
        &doc(json!({"ui": {"kind": "buton"}})),
        Code::UnknownKind,
        "/ui/kind",
        "there is no element \"buton\"",
    );
    assert_eq!(d.hint.as_deref(), Some("did you mean \"button\"?"));
    let d = expect(
        &doc(json!({"ui": {"kind": "text", "styl": "body"}})),
        Code::UnknownProp,
        "/ui/styl",
        "a text doesn't take \"styl\"; its props are text, style, wrap",
    );
    assert_eq!(d.hint.as_deref(), Some("did you mean \"style\"?"));
    expect(
        &doc(json!({"ui": {"kind": "divider", "ports": {}}})),
        Code::UnknownProp,
        "/ui/ports",
        "its props are none",
    );
}

#[test]
fn bad_props() {
    let leaf = |element: Value| doc(json!({"ui": column(json!([element]))}));
    let cases = [
        (
            json!({"kind": "text", "text": 3}),
            "text",
            "text's text is a string, not a number 3",
        ),
        (
            json!({"kind": "text", "wrap": "yes"}),
            "wrap",
            "text's wrap is true or false",
        ),
        (
            json!({"kind": "split", "ratio": "half", "children": [{"kind": "divider"}, {"kind": "divider"}]}),
            "ratio",
            "split's ratio is a number",
        ),
        (
            json!({"kind": "column", "gap": 99}),
            "gap",
            "column's gap is a whole number from 0 to 64",
        ),
        (
            json!({"kind": "text", "style": "huge"}),
            "style",
            "text's style is one of body, title",
        ),
        (
            json!({"kind": "text", "style": 1}),
            "style",
            "text's style is one of body",
        ),
        (
            json!({"kind": "image", "src": 1}),
            "src",
            "image's src is a path",
        ),
        (
            json!({"kind": "tabs", "labels": "a"}),
            "labels",
            "tabs's labels is a list of strings",
        ),
        (
            json!({"kind": "form", "schema": 3}),
            "schema",
            "form's schema is the name of a schema in schemas, not a number 3",
        ),
    ];
    for (element, prop, text) in cases {
        expect(
            &leaf(element),
            Code::BadProp,
            &format!("/ui/children/0/{prop}"),
            text,
        );
    }
    let d = errors(&leaf(json!({"kind": "text", "style": "titel"})));
    assert_eq!(d[0].hint.as_deref(), Some("did you mean \"title\"?"));
    expect(
        &doc(
            json!({"ui": {"kind": "webview", "src": "web/a.html", "serve": {"dir": "site"}, "note": "n", "fill": true}}),
        ),
        Code::BadProp,
        "/ui",
        "a webview takes src or serve, not both",
    );
    // A JSON prop with a shape checks it; others take anything.
    expect(
        &doc(json!({"ui": {"kind": "webview", "serve": {"dir": "site", "port": 1}, "fill": true}})),
        Code::UnknownKey,
        "/ui/serve/port",
        "serve doesn't take \"port\"",
    );
    expect(
        &doc(
            json!({"ui": {"kind": "webview", "serve": {"dir": "site"}, "fill": true, "capabilities": {"files": ["../x"]}}}),
        ),
        Code::BadGlob,
        "/ui/capabilities/files/0",
        "the glob \"../x\" can't be used",
    );
    expect(
        &doc(json!({"ui": {"kind": "graph", "edit": {"move": true, "drag": true}}})),
        Code::UnknownKey,
        "/ui/edit/drag",
        "edit doesn't take \"drag\"",
    );
    assert!(errors(&doc(json!({"ui": {"kind": "table", "columns": [1, "x"]}}))).is_empty());
}

#[test]
fn bad_children() {
    expect(
        &doc(json!({"ui": {"kind": "text", "children": [{"kind": "text"}]}})),
        Code::BadChildren,
        "/ui/children",
        "a text takes no children",
    );
    expect(
        &doc(json!({"ui": {"kind": "split", "children": [{"kind": "text"}]}})),
        Code::BadChildren,
        "/ui/children",
        "a split takes exactly 2 children; it has 1",
    );
    expect(
        &doc(json!({"ui": {"kind": "tabs", "labels": ["a", "b"], "children": [{"kind": "text"}]}})),
        Code::BadChildren,
        "/ui/children",
        "tabs has 2 labels and 1 children",
    );
}

#[test]
fn bad_paths_globs_mimes_refs_patterns_and_schemas() {
    expect(
        &doc(json!({"sources": {"f": {"kind": "file", "path": "../x"}}})),
        Code::BadPath,
        "/sources/f/path",
        "\"../x\" can't be used",
    );
    expect(
        &doc(json!({"transforms": {"t": {"kind": "js", "src": "/abs.js", "in": {}, "out": {}}}})),
        Code::BadPath,
        "/transforms/t/src",
        "name a file in the panel's folder",
    );
    expect(
        &doc(json!({"ui": {"kind": "image", "src": ".git/x.png"}})),
        Code::BadPath,
        "/ui/src",
        "it points into .git/",
    );
    expect(
        &doc(json!({"sources": {"f": {"kind": "files", "globs": ["../**"]}}})),
        Code::BadGlob,
        "/sources/f/globs/0",
        "the glob \"../**\" can't be used",
    );
    expect(
        &doc(json!({"ui": {"kind": "markdown", "files": ["/x"]}})),
        Code::BadGlob,
        "/ui/files/0",
        "the glob \"/x\"",
    );
    expect(
        &doc(json!({"sources": {"f": {"kind": "file", "path": "a", "mime": "text"}}})),
        Code::BadMime,
        "/sources/f/mime",
        "\"text\" is not a media type",
    );
    expect(
        &doc(json!({"pipes": [{"from": "run", "to": "x.y"}]})),
        Code::BadPortRef,
        "/pipes/0/from",
        "write \"node.port\"",
    );
    expect(
        &doc(
            json!({"commands": {"c": {"argv": ["x"], "category": "make", "params": {"p": {"from": "a.b", "pattern": "("}}}}}),
        ),
        Code::BadPattern,
        "/commands/c/params/p/pattern",
        "\"(\" is not a regular expression",
    );
    expect(
        &doc(json!({"schemas": {"s": {"properties": {"a": {"type": "int"}}}}})),
        Code::BadSchema,
        "/schemas/s/properties/a/type",
        "the schema \"s\" is not usable: \"int\" is not a type",
    );
}

#[test]
fn limits_over_their_caps() {
    expect(
        &doc(
            json!({"transforms": {"t": {"kind": "js", "src": "transforms/t.js", "in": {}, "out": {}, "limits": {"time_ms": 60000}}}}),
        ),
        Code::Limit,
        "/transforms/t/limits/time_ms",
        "time_ms is 60000; it must be from 1 to 30000",
    );
    expect(
        &doc(json!({"commands": {"c": {"argv": ["x"], "category": "make", "timeout_s": 100000}}})),
        Code::Limit,
        "/commands/c/timeout_s",
        "timeout_s is 100000",
    );
    expect(
        &doc(json!({"commands": {"c": {"argv": ["x"], "category": "make", "timeout_s": 0}}})),
        Code::BadValue,
        "/commands/c/timeout_s",
        "timeout_s is 0",
    );
}

#[test]
fn web_surfaces_follow_the_layout_rules() {
    let d = expect(
        &doc(json!({"ui": {"kind": "scroll", "children": [{"kind": "video", "height": 200}]}})),
        Code::WebLayout,
        "/ui/children/0",
        "a video is a web surface and can't sit inside a scroll",
    );
    assert!(d.hint.unwrap().contains("move it out"));
    expect(
        &doc(
            json!({"ui": {"kind": "card", "children": [{"kind": "scroll", "children": [{"kind": "column", "children": [{"kind": "audio", "fill": true}]}]}]}}),
        ),
        Code::WebLayout,
        "/ui/children/0/children/0/children/0",
        "inside a scroll",
    );
    expect(
        &doc(json!({"ui": {"kind": "model3d"}})),
        Code::WebLayout,
        "/ui",
        "a model3d needs a height or fill",
    );
    expect(
        &doc(json!({"ui": {"kind": "video", "fill": false}})),
        Code::WebLayout,
        "/ui",
        "needs a height or fill",
    );
    assert!(errors(&doc(json!({"ui": {"kind": "video", "height": 200}}))).is_empty());
    let d = expect(
        &doc(json!({"ui": {"kind": "webview", "fill": true}})),
        Code::MissingKey,
        "/ui",
        "a webview needs src",
    );
    assert!(d.hint.unwrap().contains("serve"));
    let d = expect(
        &doc(json!({"ui": {"kind": "webview", "src": "web/a.html", "fill": true}})),
        Code::WebNote,
        "/ui",
        "needs a note saying why",
    );
    assert!(d.hint.unwrap().contains("only when no element fits"));
}

#[test]
fn the_structural_pass_reports_many_errors_at_once() {
    let bad = doc(json!({
        "title": "",
        "ui": {"kind": "buton"},
        "sources": {"Bad": {"kind": "panel"}},
        "pipes": [{"from": "x", "to": "y"}]
    }));
    let found = errors(&bad);
    let codes: Vec<Code> = found.iter().map(|d| d.code).collect();
    for code in [
        Code::BadValue,
        Code::UnknownKind,
        Code::BadId,
        Code::BadPortRef,
    ] {
        assert!(codes.contains(&code), "{code} in {codes:?}");
    }
}
