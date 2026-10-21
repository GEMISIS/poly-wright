//! Tests for the live-view rules: surface command ports, the `live_view`
//! shorthand and placement, descriptor origins, the fast path, and the
//! warnings.

use serde_json::json;

use super::*;

/// The assets these documents name.
fn assets() -> Assets {
    Assets::with(&[("transforms/t.js", "x"), ("web/a.html", "x")])
}

/// Compile `doc`, which must succeed.
fn ok(doc: &Value) -> Compiled {
    compile(doc, &Catalog::baseline(), &assets()).unwrap_or_else(|report| unreachable!("{report}"))
}

/// The errors compiling `doc` gives.
fn errs(doc: &Value) -> Vec<Diagnostic> {
    errors_with(doc, &assets())
}

/// A game command with `surface`, and `extra` merged into it.
fn game(extra: Value) -> Value {
    let mut command = json!({"argv": ["game"], "category": "run", "surface": {}});
    if let (Some(command), Some(extra)) = (command.as_object_mut(), extra.as_object()) {
        command.extend(extra.clone());
    }
    command
}

/// A view of `src` and a button that runs `game`.
fn viewed(view: Value) -> Value {
    column(json!([view, {"kind": "button", "id": "go", "label": "Go"}]))
}

/// The pipe that runs `game`.
fn runs() -> Value {
    json!({"from": "go.click", "to": "game.run"})
}

/// The names of the ports `node` accepts and emits.
fn names(compiled: &Compiled, node: &str) -> (Vec<String>, Vec<String>) {
    let node = &compiled.nodes[node];
    let list = |ports: &[ResolvedPort]| ports.iter().map(|p| p.name.clone()).collect();
    (list(&node.accepts), list(&node.emits))
}

/// The edges as `from -> to` text, with `!` for a fast one.
fn edges(compiled: &Compiled) -> Vec<String> {
    compiled
        .edges
        .iter()
        .map(|e| format!("{} -> {}{}", e.from, e.to, if e.fast { " !" } else { "" }))
        .collect()
}

#[test]
fn a_surface_command_has_live_view_and_declared_ports() {
    let compiled = ok(&doc(json!({
        "schemas": {"entity": {"type": "object"}},
        "ui": viewed(json!({"kind": "live_view", "id": "view", "src": "game", "fill": true})),
        "commands": {"game": game(json!({"ports": {
            "in": {"level": "text/plain"},
            "out": {"selection": "application/json; schema=entity"}
        }}))},
        "pipes": [runs()]
    })));
    let (accepts, emits) = names(&compiled, "game");
    assert_eq!(accepts, ["run", "cancel", "input", "size", "level"]);
    assert_eq!(
        emits,
        [
            "stdout",
            "stderr",
            "output",
            "exit",
            "state",
            "surface",
            "title",
            "cursor",
            "selection"
        ]
    );
    let selection = compiled.nodes["game"].emits.last().unwrap();
    assert_eq!(selection.schema.as_deref(), Some("entity"));
    let plain = ok(&doc(json!({
        "ui": viewed(json!({"kind": "text", "id": "out"})),
        "commands": {"game": {"argv": ["game"], "category": "run"}},
        "pipes": [runs(), {"from": "game.stdout", "to": "out.value", "collect": true}]
    })));
    assert_eq!(names(&plain, "game").0, ["run", "cancel"]);
}

#[test]
fn declared_ports_need_a_surface_and_names_of_their_own() {
    let found = errs(&doc(json!({
        "commands": {
            "plain": {"argv": ["x"], "category": "run", "ports": {"in": {"a": "text/plain"}}},
            "game": game(json!({"ports": {"in": {"run": "text/plain"}, "out": {"title": "text/plain"}}}))
        }
    })));
    let hint = expect_in(
        &found,
        Code::CommandPorts,
        "/commands/plain/ports",
        "plain declares ports but has no surface",
    )
    .hint
    .unwrap();
    assert!(hint.contains("add \"surface\""));
    expect_in(
        &found,
        Code::CommandPorts,
        "/commands/game/ports/in/run",
        "game already has a port \"run\"",
    );
    expect_in(
        &found,
        Code::CommandPorts,
        "/commands/game/ports/out/title",
        "already has a port \"title\"",
    );
    let unknown = errs(&doc(json!({
        "commands": {"game": game(json!({"ports": {"in": {"a": "application/json; schema=nope"}}}))}
    })));
    expect_in(
        &unknown,
        Code::UnknownSchema,
        "/commands/game/ports/in/a",
        "there is no schema \"nope\"",
    );
    let shapes = errs(&doc(json!({
        "commands": {"game": game(json!({"surface": {"profiles": ["vulkan"], "hiden": "stop"}}))}
    })));
    expect_in(
        &shapes,
        Code::BadValue,
        "/commands/game/surface/profiles/0",
        "vulkan",
    );
    expect_in(
        &shapes,
        Code::UnknownKey,
        "/commands/game/surface/hiden",
        "hiden",
    );
}

#[test]
fn src_expands_into_the_wiring_once() {
    let compiled = ok(&doc(json!({
        "ui": viewed(json!({"kind": "live_view", "id": "view", "src": "game", "fill": true})),
        "commands": {"game": game(json!({}))},
        "pipes": [runs(), {"from": "view.size", "to": "game.size"}]
    })));
    assert_eq!(
        edges(&compiled),
        [
            "go.click -> game.run",
            "view.size -> game.size",
            "game.surface -> view.src",
            "view.input -> game.input !"
        ]
    );
    let shorthand = &compiled.edges[2];
    assert_eq!(shorthand.pointer, "/ui/children/0/src");
    assert!(!shorthand.collect && shorthand.min_interval_ms.is_none());
    let mirror = ok(&doc(json!({
        "ui": viewed(json!({"kind": "live_view", "id": "view", "src": "game", "height": 200,
                            "interactive": false})),
        "commands": {"game": game(json!({}))},
        "pipes": [runs()]
    })));
    assert_eq!(
        edges(&mirror),
        ["go.click -> game.run", "game.surface -> view.src"]
    );
    let by_hand = ok(&doc(json!({
        "ui": viewed(json!({"kind": "live_view", "id": "view", "fill": true})),
        "commands": {"game": game(json!({}))},
        "pipes": [runs(), {"from": "game.surface", "to": "view.src"},
                  {"from": "view.input", "to": "game.input"}]
    })));
    assert_eq!(
        edges(&by_hand),
        [
            "go.click -> game.run",
            "game.surface -> view.src",
            "view.input -> game.input !"
        ]
    );
}

#[test]
fn src_names_a_surface_command() {
    let found = errs(&doc(json!({
        "ui": column(json!([
            {"kind": "live_view", "id": "a", "src": "plain", "fill": true},
            {"kind": "live_view", "id": "b", "src": "game.surface", "fill": true},
            {"kind": "live_view", "id": "c", "src": "gmae", "fill": true},
            {"kind": "live_view", "id": "d", "src": "nothing.at", "fill": true}
        ])),
        "commands": {"game": game(json!({})), "plain": {"argv": ["x"], "category": "run"}}
    })));
    let plain = expect_in(
        &found,
        Code::BadProp,
        "/ui/children/0/src",
        "plain has no surface",
    );
    assert_eq!(
        plain.hint.as_deref(),
        Some("add \"surface\": {} to the command plain")
    );
    let dotted = expect_in(&found, Code::BadProp, "/ui/children/1/src", "game.surface");
    assert_eq!(
        dotted.hint.as_deref(),
        Some("src is the command's id alone: \"game\"")
    );
    let typo = expect_in(&found, Code::BadProp, "/ui/children/2/src", "gmae");
    assert_eq!(typo.hint.as_deref(), Some("did you mean \"game\"?"));
    let none = expect_in(&found, Code::BadProp, "/ui/children/3/src", "nothing.at");
    assert_eq!(none.hint, None);
}

#[test]
fn a_live_view_is_placed_like_a_web_surface() {
    let found = errs(&doc(json!({
        "ui": column(json!([
            {"kind": "scroll", "children": [{"kind": "live_view", "id": "a", "height": 200}]},
            {"kind": "live_view", "id": "b"},
            {"kind": "live_view", "src": "game", "fill": true},
            {"kind": "live_view", "id": "c", "fill": true, "resolution": "wide"},
            {"kind": "live_view", "id": "d", "fill": true, "resolution": "0x10"},
            {"kind": "live_view", "id": "e", "fill": true, "resolution": "+5x10"},
            {"kind": "live_view", "id": "f", "fill": true, "resolution": "10x99999"},
            {"kind": "live_view", "id": "g", "fill": true, "resolution": "1280x720"},
            {"kind": "live_view", "id": "h", "fill": true, "resolution": "auto"}
        ]))
    })));
    expect_in(
        &found,
        Code::WebLayout,
        "/ui/children/0/children/0",
        "a live_view is a live picture and can't sit inside a scroll",
    );
    expect_in(
        &found,
        Code::WebLayout,
        "/ui/children/1",
        "a live_view needs a height or fill",
    );
    expect_in(
        &found,
        Code::MissingKey,
        "/ui/children/2",
        "a live_view whose src names a command needs an id",
    );
    for index in 3..=6 {
        expect_in(
            &found,
            Code::BadProp,
            &format!("/ui/children/{index}/resolution"),
            "it is \"auto\" or \"WxH\"",
        );
    }
    assert!(!found.iter().any(
        |d| d.pointer.starts_with("/ui/children/7") || d.pointer.starts_with("/ui/children/8")
    ));
}

#[test]
fn only_a_surface_command_makes_a_live_view() {
    let surface = "application/vnd.pipeui.surface+json";
    let found = errs(&doc(json!({
        "ui": column(json!([
            {"kind": "webview", "id": "page", "src": "web/a.html", "note": "custom", "fill": true,
             "ports": {"out": {"fake": surface}}},
            {"kind": "live_view", "id": "view", "fill": true}
        ])),
        "sources": {"saved": {"kind": "file", "path": "view.json", "mime": surface}},
        "transforms": {"forge": {"kind": "js", "src": "transforms/t.js",
                                 "in": {"a": "text/plain"}, "out": {"v": surface}}},
        "commands": {"game": game(json!({"ports": {"out": {"other": surface}}}))},
        "sinks": {"keep": {"kind": "file", "path": "keep.json", "mime": surface}},
        "pipes": [
            {"from": "saved.value", "to": "view.src"},
            {"from": "game.stdout", "to": "forge.a"},
            {"from": "forge.v", "to": "keep.write"},
            {"from": "page.fake", "to": "keep.write"}
        ]
    })));
    for (pointer, what) in [
        ("/sources/saved/mime", "saved.value"),
        ("/transforms/forge/out/v", "forge.v"),
        ("/commands/game/ports/out/other", "game.other"),
        ("/sinks/keep/mime", "keep.conflict"),
        ("/ui/children/0/ports/out/fake", "page.fake"),
    ] {
        let found = expect_in(&found, Code::SurfaceOrigin, pointer, what);
        assert!(
            found
                .hint
                .unwrap()
                .contains("only a command with \"surface\"")
        );
    }
    assert!(
        !found
            .iter()
            .any(|d| d.code == Code::SurfaceOrigin && d.pointer.contains("/game/surface"))
    );
    let passed_on = ok(&doc(json!({
        "ui": viewed(json!({"kind": "live_view", "id": "view", "fill": true})),
        "transforms": {"pass": {"kind": "js", "src": "transforms/t.js",
                                "in": {"a": surface}, "out": {"v": surface}}},
        "commands": {"game": game(json!({}))},
        "pipes": [runs(), {"from": "game.surface", "to": "pass.a"},
                  {"from": "pass.v", "to": "view.src"}]
    })));
    assert!(passed_on.warnings.is_ok());
}

#[test]
fn a_view_nothing_shows_and_views_that_share_an_app_are_warned_about() {
    let found = warnings(&doc(json!({
        "ui": viewed(json!({"kind": "text", "id": "out"})),
        "commands": {"game": game(json!({}))},
        "pipes": [runs(), {"from": "game.title", "to": "out.value"}]
    })));
    expect_in(
        &found,
        Code::Unused,
        "/commands/game",
        "nothing shows game's live view",
    );
    let input = "application/vnd.pipeui.surface-input+json";
    let stream = json!({"mime": input, "mode": "stream"});
    let shared = ok(&doc(json!({
        "ui": column(json!([
            {"kind": "live_view", "id": "big", "src": "game", "fill": true},
            {"kind": "live_view", "id": "mini", "height": 120},
            {"kind": "live_view", "id": "solo", "src": "game", "height": 120, "interactive": false},
            {"kind": "button", "id": "go", "label": "Go"}
        ])),
        "transforms": {"relay": {"kind": "js", "src": "transforms/t.js",
                                 "in": {"a": stream}, "out": {"b": stream, "c": stream}}},
        "commands": {"game": game(json!({}))},
        "pipes": [runs(), {"from": "game.surface", "to": "mini.src"},
                  {"from": "mini.input", "to": "relay.a"},
                  {"from": "relay.b", "to": "game.input"},
                  {"from": "relay.c", "to": "game.input"}]
    })));
    let found = expect_in(
        &shared.warnings.warnings,
        Code::SurfaceInput,
        "/commands/game",
        "big, mini all send input to game",
    );
    assert!(found.message.contains("\"interactive\": false"));
    let relayed: Vec<bool> = shared
        .edges
        .iter()
        .filter(|e| e.to.port == "input")
        .map(|e| e.fast)
        .collect();
    assert_eq!(relayed, [false, false, true]);
}

#[test]
fn only_a_view_wired_straight_to_the_app_it_shows_takes_the_fast_path() {
    let input = "application/vnd.pipeui.surface-input+json";
    let stream = json!({"mime": input, "mode": "stream"});
    let relay = json!({"kind": "js", "src": "transforms/t.js",
                       "in": {"a": stream}, "out": {"b": stream}});
    let surface = "application/vnd.pipeui.surface+json";
    let pass = json!({"kind": "js", "src": "transforms/t.js",
                      "in": {"a": surface}, "out": {"v": surface}});
    let compiled = ok(&doc(json!({
        "ui": column(json!([
            {"kind": "live_view", "id": "big", "src": "game", "fill": true},
            {"kind": "live_view", "id": "mini", "height": 120},
            {"kind": "live_view", "id": "solo", "src": "game", "height": 120, "interactive": false},
            {"kind": "live_view", "id": "tapped", "src": "game", "height": 120},
            {"kind": "live_view", "id": "passed", "height": 120},
            {"kind": "button", "id": "go", "label": "Go"}
        ])),
        "transforms": {"relay": relay, "pass": pass},
        "commands": {"game": game(json!({}))},
        "pipes": [runs(), {"from": "game.surface", "to": "mini.src"},
                  {"from": "mini.input", "to": "relay.a"},
                  {"from": "relay.b", "to": "game.input"},
                  {"from": "tapped.input", "to": "relay.a"},
                  {"from": "game.surface", "to": "pass.a"},
                  {"from": "pass.v", "to": "passed.src"},
                  {"from": "passed.input", "to": "game.input"}]
    })));
    let fast: Vec<&str> = ["big", "mini", "solo", "tapped", "passed", "go", "nope"]
        .into_iter()
        .filter(|view| compiled.fast_input(view))
        .collect();
    assert_eq!(fast, ["big"]);
}
