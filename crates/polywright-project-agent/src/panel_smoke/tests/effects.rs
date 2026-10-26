//! Every kind of control a smoke run uses and every effect its fake host
//! carries out, on a panel that has one of each, and on the engine's
//! effects one by one.

use std::collections::BTreeMap;
use std::sync::Arc;

use pipeui_core::compile;
use pipeui_core::diag::{Code, Diagnostic};
use pipeui_core::engine::{Effect, Input};
use pipeui_core::host::{CommandCategory, HostCall, ResolvedCommand, TransformCall};
use pipeui_core::open::OpenRequest;
use pipeui_core::path::ProjectPath;
use pipeui_core::payload::ContentHash;
use pipeui_core::test_support::FakeAssets;
use polywright_core::pipe_catalog::catalog;
use polywright_core::pipe_status::AgentState;
use serde_json::{Value, json};

use super::super::world::samples;
use super::super::*;
use super::{entry, runner};

/// A panel with one of everything a smoke run uses: a tree and a dropdown
/// fed from state, a table nothing feeds, a form saved to a file, a New
/// that creates an item and dispatches the agent on it, buttons that
/// message the agent, notify, run a command and dispatch a request that
/// doesn't fit, and two buttons that ask for the same thing, one of them
/// twice; a timer ticks into a caption.
fn everything() -> Value {
    json!({
        "pipeui": 1, "id": "everything", "title": "Everything", "edits": ["entry"],
        "schemas": {"fields": {"type": "object", "properties": {"name": {"type": "string"}}}},
        "ui": {"kind": "column", "children": [
            {"kind": "tree", "id": "outline"},
            {"kind": "select", "id": "which", "label": "Which"},
            {"kind": "select", "id": "unfed", "label": "Unfed"},
            {"kind": "select", "id": "none", "label": "None"},
            {"kind": "button", "id": "dud", "label": "Dud"},
            {"kind": "table", "id": "never"},
            {"kind": "form", "id": "fields", "schema": "fields"},
            {"kind": "button", "id": "make", "label": "Make"},
            {"kind": "button", "id": "tell", "label": "Tell"},
            {"kind": "button", "id": "go", "label": "Go"},
            {"kind": "button", "id": "bad", "label": "Bad"},
            {"kind": "button", "id": "same", "label": "Same"},
            {"kind": "button", "id": "same-again", "label": "Same again"},
            {"kind": "text", "id": "said"}
        ]},
        "sources": {
            "entries": {"kind": "items", "of": "entry"},
            "maker": {"kind": "agent_status", "agent": "maker"},
            "tick": {"kind": "timer", "every_ms": 1000},
            "outline-state": {"kind": "state", "initial": {"items": [
                {"id": "a", "label": "A", "children": [{"id": "b", "label": "B"}]}
            ]}},
            "options": {"kind": "state", "initial": [{"value": "x", "label": "X"}, "y"]},
            "no-options": {"kind": "state", "initial": []}
        },
        "transforms": {
            "as-tree": {"kind": "builtin", "name": "pick",
                        "in": {"in": "application/json"},
                        "out": {"out": "application/vnd.pipeui.tree+json"},
                        "config": {"pointer": ""}},
            "new-one": {"kind": "js", "src": "transforms/new.js",
                        "in": {"click": {"mime": "application/vnd.pipeui.event+json", "mode": "event"}},
                        "out": {"create": {"mime": "application/json", "mode": "event"}}},
            "fill": {"kind": "js", "src": "transforms/fill.js",
                     "in": {"item": {"mime": "application/vnd.polywright.item+json", "mode": "event"}},
                     "out": {"request": {"mime": "application/json", "mode": "event"}}},
            "words": {"kind": "builtin", "name": "template",
                      "in": {"in": "application/json"}, "out": {"out": "text/plain"},
                      "config": {"template": "{{type}}"}},
            "broken": {"kind": "js", "src": "transforms/broken.js",
                       "in": {"click": {"mime": "application/vnd.pipeui.event+json", "mode": "event"}},
                       "out": {"request": {"mime": "application/json", "mode": "event"}}},
            "nothing": {"kind": "js", "src": "transforms/nothing.js",
                        "in": {"click": {"mime": "application/vnd.pipeui.event+json", "mode": "event"}},
                        "out": {"said": {"mime": "text/plain", "mode": "event"}}}
        },
        "commands": {"run": {"title": "Run", "argv": ["true"], "category": "check"}},
        "sinks": {
            "create": {"kind": "item_create", "of": "entry"},
            "start": {"kind": "dispatch", "agent": "maker", "prompt": "Fill it."},
            "saved": {"kind": "file", "path": "data/fields.json", "create": true},
            "ask": {"kind": "agent"},
            "ping": {"kind": "notify"},
            "odd": {"kind": "dispatch", "agent": "maker"},
            "one": {"kind": "dispatch", "agent": "maker", "prompt": "Again."},
            "two": {"kind": "dispatch", "agent": "maker", "prompt": "Again."},
            "three": {"kind": "dispatch", "agent": "maker", "prompt": "Again."},
            "quiet": {"kind": "notify"}
        },
        "pipes": [
            {"from": "outline-state.value", "to": "outline.value", "via": ["as-tree"]},
            {"from": "options.value", "to": "which.options"},
            {"from": "fields.submit", "to": "saved.write"},
            {"from": "make.click", "to": "new-one.click"},
            {"from": "new-one.create", "to": "create.create"},
            {"from": "create.created", "to": "fill.item"},
            {"from": "fill.request", "to": "start.dispatch"},
            {"from": "tell.click", "to": "ask.send", "via": ["words"]},
            {"from": "tell.click", "to": "ping.send", "via": ["words"]},
            {"from": "go.click", "to": "run.run"},
            {"from": "bad.click", "to": "broken.click"},
            {"from": "broken.request", "to": "odd.dispatch"},
            {"from": "same.click", "to": "one.dispatch"},
            {"from": "same.click", "to": "three.dispatch"},
            {"from": "same-again.click", "to": "two.dispatch"},
            {"from": "tick.tick", "to": "said.value", "via": ["words"]},
            {"from": "maker.status", "to": "said.value"},
            {"from": "no-options.value", "to": "none.options"},
            {"from": "dud.click", "to": "nothing.click"},
            {"from": "nothing.said", "to": "quiet.send"}
        ]
    })
}

/// Its scripts.
fn assets() -> FakeAssets {
    FakeAssets::new()
        .with(
            "everything",
            "transforms/new.js",
            "export function run() { return { create: { json: { fields: {} } } }; }",
        )
        .with(
            "everything",
            "transforms/fill.js",
            "export function run(i) { const k = i.item.json.key; \
             return { request: { json: { items: [k], target: k } } }; }",
        )
        .with(
            "everything",
            "transforms/broken.js",
            "export function run() { return { request: { json: { items: 7 } } }; }",
        )
        .with(
            "everything",
            "transforms/nothing.js",
            "export function run() { return {}; }",
        )
}

fn world() -> World {
    let items = BTreeMap::from([("entry".to_owned(), samples(&entry()))]);
    let agents = BTreeMap::from([("maker".to_owned(), AgentState::Ready)]);
    World::new(items, Some(agents), Arc::new(|_| None))
}

#[test]
fn a_panel_with_one_of_everything_is_used_through_and_through() {
    let assets = assets();
    let compiled = compile(&everything(), &catalog(), &assets).unwrap();
    let smoke = smoke(&compiled, &assets, runner(), &world());
    let messages: Vec<&str> = smoke
        .report
        .errors
        .iter()
        .map(|error| error.message.as_str())
        .collect();
    // The request that doesn't fit is said; New both makes an item and
    // dispatches, but on the item it made, which is no fan-out.
    assert!(
        messages
            .iter()
            .any(|m| m.starts_with(Rule::IllFormed.word()) && m.contains("odd")),
        "{messages:?}"
    );
    assert!(!messages.iter().any(|m| m.starts_with(Rule::FanOut.word())));
    // Dud reaches a sink it never fires, first row picked or last.
    assert!(
        messages.iter().any(|m| m.starts_with(Rule::Unfired.word())
            && m.contains("Dud (dud) is piped to quiet")
            && m.contains("the transform `nothing` ran but its output stayed empty")),
        "{messages:?}"
    );
    // Same and Same again ask for the same thing: said once, for the two.
    let same: Vec<&&str> = messages
        .iter()
        .filter(|m| m.starts_with(Rule::Duplicate.word()))
        .collect();
    assert_eq!(same.len(), 1, "{messages:?}");
    assert!(same[0].contains("Same and Same again"));
    // The tree's and the dropdown's first picks reached the engine.
    assert!(!smoke.populated.is_empty());
}

/// A run of the plain panel `doc`.
fn plain_run(doc: &Value) -> (Compiled, FakeAssets, World) {
    let assets = FakeAssets::new();
    let compiled = compile(doc, &catalog(), &assets).unwrap();
    let world = World::new(
        BTreeMap::new(),
        None,
        Arc::new(|path| match path {
            "here.md" => Some(Arc::from(&b"here"[..])),
            _ => None,
        }),
    );
    (compiled, assets, world)
}

#[test]
fn every_effect_is_carried_out_as_the_fake_host() {
    let doc = json!({"pipeui": 1, "id": "p", "title": "P",
                     "ui": {"kind": "button", "id": "b", "label": "B"}});
    let (compiled, assets, world) = plain_run(&doc);
    let mut run = Run::new(&compiled, &assets, runner(), &world);
    let path = |p: &str| ProjectPath::new(p).unwrap();
    let read = run.effect(Effect::ReadFile {
        node: "f".to_owned(),
        path: path("here.md"),
    });
    assert!(matches!(
        &read[0],
        Input::FileRead {
            result: Ok(Some(_)),
            ..
        }
    ));
    let listed = run.effect(Effect::ListFiles {
        node: "fs".to_owned(),
        globs: Vec::new(),
    });
    assert!(matches!(&listed[0], Input::FilesListed { result: Ok(files), .. } if files.is_empty()));
    let loaded = run.effect(Effect::LoadState {
        node: "s".to_owned(),
        key: pipeui_core::host::StateKey {
            panel: "p".to_owned(),
            key: "k".to_owned(),
            storage: Default::default(),
            attach: None,
        },
    });
    assert!(matches!(
        &loaded[0],
        Input::StateLoaded {
            result: Ok(None),
            ..
        }
    ));
    let written = run.effect(Effect::WriteFile {
        node: "w".to_owned(),
        path: path("out.json"),
        data: Arc::from(&b"{\"a\": 1}"[..]),
        base: pipeui_core::host::Base::Any,
    });
    assert!(matches!(
        &written[0],
        Input::FileWritten { result: Ok(_), .. }
    ));
    let command = ResolvedCommand {
        panel: "p".to_owned(),
        node: "run".to_owned(),
        title: "Run".to_owned(),
        argv: vec!["true".to_owned()],
        cwd: None,
        env: BTreeMap::new(),
        category: CommandCategory::Check,
        timeout_ms: None,
        template: ContentHash::of(b""),
    };
    let ran = run.effect(Effect::RequestRun {
        run: pipeui_core::engine::RunId(1),
        command: command.clone(),
        surface: None,
        approved: false,
    });
    assert!(ran.is_empty());
    let call = HostCall {
        panel: "p".to_owned(),
        node: "gone".to_owned(),
        kind: "item_delete".to_owned(),
        config: serde_json::Map::new(),
        bound: Vec::new(),
        by_user: false,
    };
    let sent = run.effect(Effect::HostSend {
        run: pipeui_core::engine::RunId(2),
        call,
        input: Named {
            port: "delete".to_owned(),
            payload: Payload::text("entry/a"),
        },
        approval: Some(command),
    });
    assert!(matches!(&sent[0], Input::Approval { .. }));
    let Input::HostDone {
        result: Ok(done), ..
    } = &sent[1]
    else {
        panic!("{sent:?}");
    };
    assert_eq!(done[0].port, "deleted");
    assert_eq!(done[0].payload.as_json().unwrap()["key"], "item/smoke");
    run.effect(Effect::Agent {
        node: "ask".to_owned(),
        mode: Default::default(),
        message: Payload::text("hi"),
    });
    run.effect(Effect::Notify {
        node: "ping".to_owned(),
        title: "T".to_owned(),
        body: "B".to_owned(),
    });
    run.effect(Effect::Open {
        node: "opener".to_owned(),
        request: OpenRequest::file(path("here.md")),
    });
    let unprepared = run.effect(Effect::RunTransform {
        run: pipeui_core::engine::RunId(3),
        node: "nobody".to_owned(),
        call: TransformCall::Value(Vec::new()),
    });
    assert!(matches!(
        &unprepared[0],
        Input::TransformDone { result: Err(_), .. }
    ));
    // A script that isn't there can't be prepared.
    let def = serde_json::from_value(json!({"kind": "js", "src": "transforms/gone.js"})).unwrap();
    let spec = pipeui_core::host::TransformSpec {
        panel: "p".to_owned(),
        node: "gone".to_owned(),
        def,
    };
    let prepared = run.effect(Effect::PrepareTransform(spec));
    assert!(matches!(
        &prepared[0],
        Input::TransformReady { error: Some(_), .. }
    ));
    assert!(run.effect(Effect::SetTimer { at_ms: 5 }).is_empty());
    assert_eq!(run.timer, Some(5));
    run.effect(Effect::Diagnostic(Diagnostic::new(
        Code::BadValue,
        "/x",
        "broke",
    )));
    assert!(
        run.effect(Effect::CancelRun {
            run: pipeui_core::engine::RunId(9)
        })
        .is_empty()
    );
    let acted: Vec<&str> = run
        .fired
        .acts
        .iter()
        .map(|(node, _)| node.as_str())
        .collect();
    assert_eq!(acted, ["w", "run", "gone", "ask", "ping", "opener"]);
    assert_eq!(run.fired.errors, [("/x".to_owned(), "broke".to_owned())]);
    // An item_update and an item_create are answered as saved.
    let answered = |kind: &str, value: Value| {
        let call = HostCall {
            panel: "p".to_owned(),
            node: "n".to_owned(),
            kind: kind.to_owned(),
            config: json!({"of": "entry"}).as_object().cloned().unwrap(),
            bound: Vec::new(),
            by_user: false,
        };
        host_answer(&call, Some(&value))
    };
    assert_eq!(
        answered("item_update", json!({"key": "entry/a"}))[0].port,
        "updated"
    );
    let made = answered("item_create", json!({}));
    assert_eq!(made[0].payload.as_json().unwrap()["key"], "entry/smoke");
    assert!(answered("item_part", json!({"key": "entry/a"})).is_empty());
}

#[test]
fn a_panel_that_never_settles_stops_at_the_limit_and_timers_run_out() {
    let doc = json!({
        "pipeui": 1, "id": "p", "title": "P",
        "ui": {"kind": "column", "children": [
            {"kind": "button", "id": "b", "label": "B"},
            {"kind": "text", "id": "t"}
        ]},
        "sources": {"tick": {"kind": "timer", "every_ms": 1000, "immediate": true}},
        "sinks": {"ping": {"kind": "notify"}},
        "transforms": {"words": {"kind": "builtin", "name": "template",
                                 "in": {"in": "application/json"}, "out": {"out": "text/plain"},
                                 "config": {"template": "{{type}}"}}},
        "pipes": [
            {"from": "b.click", "to": "ping.send", "via": ["words"]},
            {"from": "tick.tick", "to": "t.value", "via": ["words"]}
        ]
    });
    let (compiled, assets, world) = plain_run(&doc);
    let mut run = Run::new(&compiled, &assets, runner(), &world);
    // The timer kept asking for ticks, and they ran out.
    assert!(run.effects > MAX_TIMERS, "{}", run.effects);
    run.limit = 0;
    let control = Control {
        id: "b".to_owned(),
        kind: "button".to_owned(),
        label: "B".to_owned(),
        at: "/ui".to_owned(),
        starts_disabled: false,
    };
    let fired = run.use_control(run.act_event(&control));
    assert_eq!(fired.errors.len(), 1);
    assert!(fired.errors[0].1.contains("past the smoke test's limit"));
}

#[test]
fn panel_states_draw_a_panel_with_every_agent_ready() {
    let recipe = polywright_core::pipe_recipes::get("item-board").unwrap();
    let items = BTreeMap::from([("entry".to_owned(), samples(&entry()))]);
    let states = panel_states(&recipe.document(), &recipe.reader(), runner(), items);
    assert!(states.compiled.is_some());
    assert!(states.report.is_ok(), "{}", states.report);
    assert!(!states.empty.is_empty());
    let none = panel_states(&json!({}), &FakeAssets::new(), runner(), BTreeMap::new());
    assert!(none.compiled.is_none());
}

#[test]
fn a_value_that_stopped_is_blamed_on_the_first_transform_that_gave_nothing() {
    // `waits` needs an input nothing sends, so it never runs; `after` would
    // run, but nothing reaches it either.
    let doc = json!({"pipeui": 1, "id": "p", "title": "P",
    "ui": {"kind": "column", "children": [
        {"kind": "button", "id": "go", "label": "Go"},
        {"kind": "button", "id": "direct", "label": "Direct"}
    ]},
    "transforms": {
        "waits": {"kind": "js", "src": "transforms/waits.js", "fire": ["click"],
                  "in": {"click": {"mime": "application/vnd.pipeui.event+json", "mode": "event"},
                         "other": "application/json"},
                  "out": {"said": {"mime": "text/plain", "mode": "event"}}}
    },
    "sinks": {"quiet": {"kind": "notify"}, "loud": {"kind": "notify"}},
    "pipes": [
        {"from": "go.click", "to": "waits.click"},
        {"from": "waits.said", "to": "quiet.send"},
        {"from": "direct.click", "to": "loud.send"}
    ]});
    let assets = FakeAssets::new().with(
        "p",
        "transforms/waits.js",
        "export function run() { return { said: { text: 'x' } }; }",
    );
    let compiled = compile(&doc, &catalog(), &assets).unwrap();
    let world = World::new(BTreeMap::new(), None, Arc::new(|_| None));
    let smoke = smoke(&compiled, &assets, runner(), &world);
    let messages: Vec<&str> = smoke
        .report
        .errors
        .iter()
        .map(|error| error.message.as_str())
        .filter(|message| message.starts_with(Rule::Unfired.word()))
        .collect();
    assert_eq!(messages.len(), 1, "{}", smoke.report);
    assert!(
        messages[0].contains(
            "Go (go) is piped to quiet, but using it with the first or the last item picked \
             never reached quiet: the transform `waits` never ran: nothing reached it from `go`"
        ),
        "{messages:?}"
    );
}

#[test]
fn where_a_value_stopped_is_told_from_the_nodes_it_reached() {
    use super::super::blame::stopped;
    let next: BTreeMap<String, std::collections::BTreeSet<String>> = [
        ("go", vec!["a", "go", "dead"]),
        ("a", vec!["b", "sink"]),
        ("b", vec!["sink"]),
        ("dead", vec!["y", "x"]),
        ("y", vec!["w"]),
        ("x", vec!["w"]),
        ("side", vec!["z"]),
        ("z", vec!["elsewhere"]),
    ]
    .into_iter()
    .map(|(from, to)| (from.to_owned(), to.into_iter().map(str::to_owned).collect()))
    .collect();
    let transforms = ["a", "b", "z", "dead"].map(str::to_owned).into();
    let ran = |entries: &[(&str, bool)]| -> BTreeMap<String, bool> {
        entries
            .iter()
            .map(|(node, produced)| ((*node).to_owned(), *produced))
            .collect()
    };
    let at = |ran: BTreeMap<String, bool>| stopped(&next, &transforms, &ran, "go", "sink");
    assert!(at(ran(&[])).starts_with("the transform `a` never ran: nothing reached it from `go`"));
    assert!(
        at(ran(&[("a", false)])).starts_with("the transform `a` ran but its output stayed empty")
    );
    // Past a transform that produced, the next that did not is the one.
    assert!(
        at(ran(&[("a", true)]))
            .starts_with("the transform `b` never ran: nothing reached it from `a`")
    );
    // Every transform it reached produced: the pipe into the sink is next.
    let all = at(ran(&[("a", true), ("b", true)]));
    assert!(
        all.contains("check that `a`'s output is piped to the port `sink` accepts"),
        "{all}"
    );
    // A transform on a path from some other control, or one that cannot
    // reach the sink, is never blamed.
    let beside = stopped(&next, &transforms, &BTreeMap::new(), "side", "sink");
    assert!(beside.contains("check that `side`'s output"), "{beside}");
    let none = stopped(
        &next,
        &transforms,
        &ran(&[("a", true), ("b", true)]),
        "go",
        "nowhere",
    );
    assert!(none.contains("check that `go`'s output"), "{none}");
}
