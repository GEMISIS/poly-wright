//! Crash restarts: backoff, the cap and its sliding window, and what
//! forgets a pending restart.

use super::*;
use crate::catalog::Catalog;

/// A panel running `game` live with `surface`, started by Go and stopped
/// by Stop.
fn panel(surface: Value, on_busy: &str) -> Compiled {
    let doc = json!({
        "pipeui": 1, "id": "panel", "title": "Panel",
        "ui": {"kind": "column", "children": [
            {"kind": "button", "id": "go", "label": "Go"},
            {"kind": "button", "id": "stop", "label": "Stop"},
            {"kind": "app_view", "id": "view", "src": "game", "fill": true}
        ]},
        "commands": {"game": {
            "argv": ["game"], "category": "build", "on_busy": on_busy, "surface": surface
        }},
        "pipes": [
            {"from": "go.click", "to": "game.run"},
            {"from": "stop.click", "to": "game.cancel"}
        ]
    });
    let reader = crate::recipes::get("game-preview").unwrap().reader();
    crate::compile::compile(&doc, &Catalog::baseline(), &reader).unwrap()
}

/// An engine on a panel whose app restarts on a crash.
fn on_crash() -> Engine {
    open(panel(json!({"restart": "on_crash"}), "ignore")).0
}

/// The run asked for, and whether it came approved.
fn asked(effects: &[Effect]) -> Option<(RunId, bool)> {
    effects.iter().find_map(|effect| match effect {
        Effect::RequestRun { run, approved, .. } => Some((*run, *approved)),
        _ => None,
    })
}

/// The timer the effects set.
fn timer(effects: &[Effect]) -> Option<u64> {
    effects.iter().find_map(|effect| match effect {
        Effect::SetTimer { at_ms } => Some(*at_ms),
        _ => None,
    })
}

/// Click Go and let the run start.
fn go(engine: &mut Engine) -> RunId {
    let (run, approved) = asked(&engine.input(element("go", "click", json!({})))).unwrap();
    assert!(!approved, "a click asks as usual");
    started(engine, run);
    run
}

/// `run` was allowed.
fn started(engine: &mut Engine, run: RunId) {
    engine.input(Input::Approval {
        run,
        approval: Approval::Allow,
    });
}

/// `run` crashed at `now_ms`.
fn crash(engine: &mut Engine, run: RunId, now_ms: u64) -> Vec<Effect> {
    engine.input(Input::Tick { now_ms });
    engine.input(Input::CommandExit {
        run,
        exit: Exit {
            code: Some(101),
            ..Exit::default()
        },
    })
}

/// The time moved to `now_ms`.
fn at(engine: &mut Engine, now_ms: u64) -> Vec<Effect> {
    engine.input(Input::Tick { now_ms })
}

/// The issue on `game`, if one was set.
fn issue(effects: &[Effect]) -> Option<String> {
    issues(effects)
        .into_iter()
        .find_map(|(node, message)| (node == "game").then_some(message).flatten())
}

#[test]
fn a_crash_restarts_after_one_two_then_four_seconds_approved() {
    let mut engine = on_crash();
    let mut run = go(&mut engine);
    let mut now = 0;
    for delay in [1_000, 2_000, 4_000] {
        let crashed = crash(&mut engine, run, now);
        assert_eq!(timer(&crashed), Some(now + delay));
        assert_eq!(asked(&crashed), None);
        assert_eq!(asked(&at(&mut engine, now + delay - 1)), None);
        let (next, approved) = asked(&at(&mut engine, now + delay)).unwrap();
        assert!(approved, "a restart reuses the approval");
        started(&mut engine, next);
        (run, now) = (next, now + delay);
    }
    let fourth = crash(&mut engine, run, now);
    assert_eq!(
        issue(&fourth).as_deref(),
        Some(
            "the app crashed 4 times in a minute, so it wasn't restarted; \
             press Run to start it again"
        )
    );
    assert_eq!(asked(&at(&mut engine, now + 60_000)), None);
}

#[test]
fn the_window_slides_so_old_restarts_stop_counting() {
    let mut engine = on_crash();
    let mut run = go(&mut engine);
    let mut now = 0;
    for delay in [1_000, 2_000] {
        crash(&mut engine, run, now);
        (run, _) = asked(&at(&mut engine, now + delay)).unwrap();
        started(&mut engine, run);
        now += delay;
    }
    // The restarts were at 1 s and 3 s; at 61.5 s only the second counts.
    let crashed = crash(&mut engine, run, 61_500);
    assert_eq!(timer(&crashed), Some(63_500));
    let (next, _) = asked(&at(&mut engine, 63_500)).unwrap();
    started(&mut engine, next);
    // Then 3 s has gone too: the restart at 63.5 s is the only one left.
    let crashed = crash(&mut engine, next, 64_000);
    assert_eq!(timer(&crashed), Some(66_000));
}

#[test]
fn a_run_or_a_cancel_forgets_a_pending_restart() {
    let mut engine = on_crash();
    let run = go(&mut engine);
    crash(&mut engine, run, 0);
    let stopped = engine.input(element("stop", "click", json!({})));
    assert!(asks(&stopped).is_empty(), "nothing is running");
    assert_eq!(asked(&at(&mut engine, 5_000)), None);
    let run = go(&mut engine);
    crash(&mut engine, run, 6_000);
    let (clicked, approved) = asked(&engine.input(element("go", "click", json!({})))).unwrap();
    assert!(!approved);
    started(&mut engine, clicked);
    assert_eq!(asked(&at(&mut engine, 8_000)), None, "only the click ran");
}

#[test]
fn only_a_crash_of_an_on_crash_app_restarts() {
    let mut engine = on_crash();
    let ends = [
        Exit {
            success: true,
            code: Some(0),
            ..Exit::default()
        },
        Exit {
            cancelled: true,
            ..Exit::default()
        },
        Exit {
            timed_out: true,
            ..Exit::default()
        },
    ];
    for exit in ends {
        let run = go(&mut engine);
        engine.input(Input::CommandExit { run, exit });
        assert_eq!(asked(&at(&mut engine, 100_000)), None);
    }
    let run = go(&mut engine);
    let failed = engine.input(Input::RunFailed {
        run,
        error: PortError::new(crate::host::PortErrorKind::NotFound, "no such program"),
    });
    assert_eq!(timer(&failed), None, "a spawn failure is no crash");
    let mut manual = open(panel(json!({}), "ignore")).0;
    let run = go(&mut manual);
    assert_eq!(timer(&crash(&mut manual, run, 0)), None);
}

#[test]
fn a_queued_run_takes_the_place_of_a_restart() {
    let mut engine = open(panel(json!({"restart": "on_crash"}), "queue")).0;
    let run = go(&mut engine);
    engine.input(element("go", "click", json!({})));
    let crashed = crash(&mut engine, run, 0);
    let (queued, approved) = asked(&crashed).unwrap();
    assert!(!approved);
    assert_ne!(queued, run);
    assert_eq!(timer(&crashed), None);
}

#[test]
fn a_reload_that_changes_the_command_forgets_a_pending_restart() {
    let mut engine = on_crash();
    let run = go(&mut engine);
    crash(&mut engine, run, 0);
    let changed = panel(json!({"restart": "on_crash", "max_fps": 30}), "ignore");
    engine.input(Input::Reload(Box::new(changed)));
    assert_eq!(asked(&at(&mut engine, 5_000)), None);
}
