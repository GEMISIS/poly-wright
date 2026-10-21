//! Live app views through a real driver: the session opens as the run
//! spawns, its variables join the environment, values reach the app, and
//! the session closes with the run.

use super::*;
use crate::catalog::Catalog;
use crate::compile::NodeKind;
use crate::host::SurfaceEvent;
use crate::wellknown::{SurfaceDescriptor, SurfaceStatus};

/// A button runs `game`, shown live in `view`.
fn panel() -> Compiled {
    let doc = json!({
        "pipeui": 1, "id": "p", "title": "P",
        "ui": {"kind": "column", "children": [
            {"kind": "button", "id": "go", "label": "Go"},
            {"kind": "app_view", "id": "view", "src": "game", "fill": true}
        ]},
        "commands": {"game": {"argv": ["game"], "category": "build", "surface": {}}},
        "pipes": [{"from": "go.click", "to": "game.run"}, {"from": "game.state", "to": "go.busy"}]
    });
    let reader = crate::recipes::get("game-preview").unwrap().reader();
    crate::compile::compile(&doc, &Catalog::baseline(), &reader).unwrap()
}

/// Pump `rig` until `check` holds.
fn eventually(rig: &Rig, check: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !check() {
        assert!(Instant::now() < deadline, "timed out");
        rig.pump();
    }
}

/// Whether `update` shows `go` busy with a run `state`.
fn busy(update: &Update, state: &str) -> bool {
    port_json(update, "go", "busy").is_some_and(|value| value["state"] == json!(state))
}

#[test]
fn a_run_opens_its_view_as_it_spawns_and_closes_it_when_it_ends() {
    let rig = rig(FakeFs::new(), FakeTransforms::new());
    rig.surfaces.env("PIPEUI_VIEW", "unix:/tmp/pw/s");
    rig.runner.hold(&["game"], vec![]);
    rig.driver.open("p", panel(), EngineMode::Live);
    rig.driver.element("p", event("go", "click", json!({})));
    rig.updates_until(|u| busy(u, "running"));
    eventually(&rig, || !rig.runner.spawned().is_empty());
    let spawned = rig.runner.spawned();
    assert_eq!(spawned[0].env["PIPEUI_VIEW"], "unix:/tmp/pw/s");
    let opened = rig.surfaces.opened();
    assert_eq!(opened[0].node, "game");
    let run = opened[0].run;
    let live = SurfaceDescriptor {
        surface: "s1".to_owned(),
        status: SurfaceStatus::Live,
        ..SurfaceDescriptor::default()
    };
    assert!(rig.surfaces.report(run, SurfaceEvent::Descriptor(live)));
    rig.wait_value("view.src", |value| value["status"] == "live");
    let focus = json!({"t": "focus", "focused": true});
    rig.driver
        .element("p", event("view", "input", focus.clone()));
    eventually(&rig, || !rig.surfaces.sent().is_empty());
    let (to, port, payload) = rig.surfaces.sent()[0].clone();
    assert_eq!((to, port.as_str()), (run, "input"));
    assert_eq!(payload.as_json().unwrap(), focus);
    rig.runner.send(run, exited(0));
    eventually(&rig, || rig.surfaces.closed() == [run]);
    assert!(
        !rig.surfaces
            .report(run, SurfaceEvent::Title("gone".to_owned()))
    );
    rig.driver.shutdown().join().unwrap();
}

#[test]
fn a_view_that_cant_open_is_reported_and_the_run_still_starts() {
    let rig = rig(FakeFs::new(), FakeTransforms::new());
    rig.runner.approve_with(Approval::Ask);
    rig.runner.hold(&["game"], vec![]);
    rig.surfaces.fail_open(PortError::new(
        PortErrorKind::Unsupported,
        "live views aren't available yet",
    ));
    rig.driver.open("p", panel(), EngineMode::Live);
    rig.driver.element("p", event("go", "click", json!({})));
    let events = rig.until(|e| matches!(e, DriverEvent::Approval { .. }));
    let Some(DriverEvent::Approval { request, .. }) = events.last() else {
        unreachable!()
    };
    rig.driver
        .approve("p", request.run, ApprovalAnswer::RunOnce);
    let events = rig.until(|e| matches!(e, DriverEvent::Diagnostics { .. }));
    let Some(DriverEvent::Diagnostics { report, .. }) = events.last() else {
        unreachable!()
    };
    assert_eq!(
        report.errors[0].message,
        "the live view failed: live views aren't available yet"
    );
    eventually(&rig, || rig.runner.spawned().len() == 1);
    assert!(rig.surfaces.opened().is_empty());
    rig.driver.shutdown().join().unwrap();
}

#[test]
fn a_crashed_app_restarts_without_asking_again() {
    let rig = rig(FakeFs::new(), FakeTransforms::new());
    rig.runner.approve_with(Approval::Ask);
    rig.runner.hold(&["game"], vec![]);
    let mut compiled = panel();
    let NodeKind::Command(def) = &mut compiled.nodes.get_mut("game").unwrap().kind else {
        unreachable!()
    };
    def.surface.as_mut().unwrap().restart = crate::doc::Restart::OnCrash;
    rig.driver.open("p", compiled, EngineMode::Live);
    rig.driver.element("p", event("go", "click", json!({})));
    let events = rig.until(|e| matches!(e, DriverEvent::Approval { .. }));
    let Some(DriverEvent::Approval { request, .. }) = events.last() else {
        unreachable!()
    };
    rig.driver
        .approve("p", request.run, ApprovalAnswer::RunOnce);
    eventually(&rig, || rig.runner.running().len() == 1);
    let first = rig.runner.running()[0];
    rig.runner.send(first, exited(1));
    let mut asked = 0;
    let deadline = Instant::now() + Duration::from_secs(10);
    while rig.runner.spawned().len() < 2 {
        assert!(Instant::now() < deadline, "timed out");
        let approval = rig
            .pump()
            .is_some_and(|e| matches!(e, DriverEvent::Approval { .. }));
        asked += usize::from(approval);
    }
    assert_eq!(asked, 0, "the restart reuses the approval");
    assert_ne!(rig.runner.running(), [first]);
    rig.driver.shutdown().join().unwrap();
}
