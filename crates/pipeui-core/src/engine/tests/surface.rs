//! Live app views: the session a run asks for, what reaches the app before
//! and after it is live, what the app reports, and the session's end.

use super::*;
use crate::catalog::Catalog;
use crate::host::{LogLevel, PortErrorKind, SurfaceEvent};
use crate::wellknown::{Cursor, SurfaceDescriptor, SurfaceStatus};

/// A panel running `game` live, with a level tree, an entity form, and
/// probes for what the app emits.
fn panel() -> Compiled {
    let doc = json!({
        "pipeui": 1, "id": "panel", "title": "Panel",
        "schemas": {"entity": {"type": "object", "required": ["id"]}},
        "ui": {"kind": "column", "children": [
            {"kind": "button", "id": "go", "label": "Go"},
            {"kind": "app_view", "id": "view", "src": "game", "fill": true},
            {"kind": "tree", "id": "levels", "height": 100},
            {"kind": "form", "id": "entity", "schema": "entity"},
            {"kind": "text", "id": "title"},
            {"kind": "text", "id": "cursor"},
            {"kind": "text", "id": "picked"},
            {"kind": "log", "id": "log", "height": 100}
        ]},
        "commands": {"game": {
            "argv": ["game"], "category": "build", "on_busy": "restart", "surface": {},
            "ports": {
                "in": {"level": "application/json",
                       "patch": {"mime": "application/json", "mode": "event"}},
                "out": {"selection": "application/json; schema=entity",
                        "pick": {"mime": "application/json", "mode": "event"},
                        "trace": {"mime": "text/plain", "mode": "stream"}}
            }
        }},
        "pipes": [
            {"from": "go.click", "to": "game.run"},
            {"from": "levels.select", "to": "game.level"},
            {"from": "entity.submit", "to": "game.patch"},
            {"from": "game.selection", "to": "entity.value"},
            {"from": "game.pick", "to": "picked.value"},
            {"from": "game.title", "to": "title.value"},
            {"from": "game.cursor", "to": "cursor.value"},
            {"from": "game.output", "to": "log.append"},
            {"from": "game.trace", "to": "log.append"}
        ]
    });
    let reader = crate::recipes::get("game-preview").unwrap().reader();
    crate::compile::compile(&doc, &Catalog::baseline(), &reader).unwrap()
}

/// A descriptor of `game`'s view with `status`.
fn descriptor(status: SurfaceStatus) -> SurfaceDescriptor {
    SurfaceDescriptor {
        surface: "s1".to_owned(),
        panel: "panel".to_owned(),
        producer: "game".to_owned(),
        width: 640,
        height: 480,
        scale: 2.0,
        status,
        ..SurfaceDescriptor::default()
    }
}

/// `run`'s session reported `event`.
fn report(run: RunId, event: SurfaceEvent) -> Input {
    Input::Surface { run, event }
}

/// Every value sent to an app: port and JSON (or text).
fn sends(effects: &[Effect]) -> Vec<(String, Value)> {
    effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::SurfaceSend { port, payload, .. } => {
                let text = || Value::String(payload.as_text().unwrap().to_owned());
                Some((port.clone(), payload.as_json().unwrap_or_else(|_| text())))
            }
            _ => None,
        })
        .collect()
}

/// Click Go: the run it asks for and its session.
fn run(engine: &mut Engine) -> (RunId, Option<crate::host::SurfaceRequest>) {
    let effects = engine.input(element("go", "click", json!({})));
    let ask = effects.iter().find_map(|effect| match effect {
        Effect::RequestRun { run, surface, .. } => Some((*run, surface.clone())),
        _ => None,
    });
    ask.unwrap()
}

/// The issue message set on `game`, if any.
fn issue(effects: &[Effect]) -> Option<String> {
    issues(effects)
        .into_iter()
        .find_map(|(node, message)| (node == "game").then_some(message).flatten())
}

#[test]
fn a_run_asks_for_its_session_and_values_wait_until_it_is_live() {
    let (mut engine, _) = open(panel());
    let (run, surface) = run(&mut engine);
    let surface = surface.unwrap();
    assert_eq!(
        (surface.panel.as_str(), surface.node.as_str()),
        ("panel", "game")
    );
    assert_eq!(surface.run, run);
    assert!(surface.ports.inputs.contains_key("level"));
    assert_eq!(surface.options, crate::doc::SurfaceOptions::default());
    let size = json!({"width": 1280, "height": 720, "scale": 2.0});
    let before = [
        engine.input(element("view", "size", size.clone())),
        engine.input(element(
            "levels",
            "select",
            json!({"type": "select", "hit": "a"}),
        )),
        engine.input(element("entity", "submit", json!({"id": "e1"}))),
        engine.input(element(
            "view",
            "input",
            json!({"t": "focus", "focused": true}),
        )),
    ];
    assert!(before.iter().all(|effects| sends(effects).is_empty()));
    engine.input(Input::Approval {
        run,
        approval: Approval::Allow,
    });
    let live = engine.input(report(
        run,
        SurfaceEvent::Descriptor(descriptor(SurfaceStatus::Waiting)),
    ));
    assert_eq!(json_at(&live, "view.src")[0]["status"], "waiting");
    let replayed = sends(&live);
    assert_eq!(replayed[0], ("size".to_owned(), size));
    assert_eq!(replayed[1].0, "level");
    assert_eq!(replayed.len(), 2, "events aren't replayed");
    let again = engine.input(report(
        run,
        SurfaceEvent::Descriptor(descriptor(SurfaceStatus::Live)),
    ));
    assert!(sends(&again).is_empty());
    assert_eq!(json_at(&again, "view.src")[0]["status"], "live");
    let input = json!({"t": "key", "kind": "down", "code": "KeyW", "repeat": false, "mods": []});
    let effects = engine.input(element("view", "input", input.clone()));
    assert_eq!(sends(&effects), [("input".to_owned(), input)]);
    let effects = engine.input(element("entity", "submit", json!({"id": "e2"})));
    assert_eq!(sends(&effects), [("patch".to_owned(), json!({"id": "e2"}))]);
}

#[test]
fn what_the_app_reports_reaches_the_panel_checked() {
    let (mut engine, _) = open(panel());
    let (run, _) = run(&mut engine);
    let emit = |port: &str, payload: Payload| SurfaceEvent::Emit {
        port: port.to_owned(),
        payload,
    };
    let fits = engine.input(report(
        run,
        emit("selection", Payload::json(&json!({"id": "e1"}))),
    ));
    assert_eq!(json_at(&fits, "entity.value"), [json!({"id": "e1"})]);
    let event = engine.input(report(run, emit("pick", Payload::json(&json!(3)))));
    let three = Signal::Event(Payload::json(&json!(3)));
    assert_eq!(signals(&event, "picked.value"), [three]);
    let streamed = engine.input(report(run, emit("trace", Payload::text("t1\n"))));
    assert_eq!(text_at(&streamed, "log.append"), "t1\n");
    let unfit = engine.input(report(run, emit("selection", Payload::json(&json!({})))));
    assert!(
        issue(&unfit)
            .unwrap()
            .contains("doesn't fit application/json; schema=entity")
    );
    let mistyped = engine.input(report(run, emit("selection", Payload::text("e1"))));
    assert!(
        issue(&mistyped)
            .unwrap()
            .contains("which is declared as application/json")
    );
    let unknown = engine.input(report(run, emit("nope", Payload::text("x"))));
    assert!(
        issue(&unknown)
            .unwrap()
            .contains("\"nope\", which isn't one of game's ports.out")
    );
    let title = engine.input(report(run, SurfaceEvent::Title("Level 3".to_owned())));
    assert_eq!(text_at(&title, "title.value"), "Level 3");
    let cursor = engine.input(report(run, SurfaceEvent::Cursor(Cursor::Grab)));
    assert_eq!(json_at(&cursor, "cursor.value"), [json!("grab")]);
    let mut logged = String::new();
    for (level, text) in [
        (LogLevel::Info, "loaded\n"),
        (LogLevel::Warn, "slow"),
        (LogLevel::Error, "lost"),
    ] {
        let text = text.to_owned();
        let effects = engine.input(report(run, SurfaceEvent::Log { level, text }));
        logged.push_str(&text_at(&effects, "log.append"));
    }
    assert_eq!(logged, "loaded\nwarning: slow\nerror: lost\n");
    let error = PortError::new(PortErrorKind::Io, "the app never connected");
    let failed = engine.input(report(run, SurfaceEvent::Error(error)));
    assert_eq!(
        issue(&failed).as_deref(),
        Some("the live view failed: the app never connected")
    );
    let stray = engine.input(report(RunId(999), SurfaceEvent::Title("x".to_owned())));
    assert!(stray.is_empty());
}

#[test]
fn a_session_ends_with_its_run_or_its_panel() {
    let (mut engine, _) = open(panel());
    let (first, _) = run(&mut engine);
    engine.input(Input::Approval {
        run: first,
        approval: Approval::Allow,
    });
    engine.input(report(
        first,
        SurfaceEvent::Descriptor(descriptor(SurfaceStatus::Live)),
    ));
    let restarted = engine.input(element("go", "click", json!({})));
    let asked = asks(&restarted);
    assert!(asked.contains(&Effect::CancelRun { run: first }));
    assert!(asked.contains(&Effect::CloseSurface { run: first }));
    assert_eq!(json_at(&restarted, "view.src")[0]["status"], "ended");
    let second = asked
        .iter()
        .find_map(|effect| match effect {
            Effect::RequestRun { run, .. } => Some(*run),
            _ => None,
        })
        .unwrap();
    engine.input(Input::Approval {
        run: second,
        approval: Approval::Allow,
    });
    let exited = engine.input(Input::CommandExit {
        run: second,
        exit: crate::wellknown::Exit {
            success: true,
            ..Default::default()
        },
    });
    assert!(asks(&exited).contains(&Effect::CloseSurface { run: second }));
    assert!(json_at(&exited, "view.src").is_empty(), "already ended");
    let (third, _) = run(&mut engine);
    let closed = engine.input(Input::Close);
    assert_eq!(
        asks(&closed),
        [
            Effect::CancelRun { run: third },
            Effect::CloseSurface { run: third }
        ]
    );
}
