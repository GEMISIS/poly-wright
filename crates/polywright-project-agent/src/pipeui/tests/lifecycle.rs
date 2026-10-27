//! The driver's life: started lazily, synced, stopped for good; panels
//! that talk to the Project Agent; and the service as the ports see it.

use std::collections::BTreeSet;
use std::sync::{Arc, Weak};

use pipeui_core::diag::{Code, Diagnostic};
use pipeui_core::engine::RunId;
use polywright_core::worker::Subject;
use polywright_core::{ActivityId, ActivityOutcome};

use super::*;
use crate::pipeui::runner::RunHost;
use crate::pipeui::{ServiceHost, driver_sink};
use crate::service::Target;
use crate::tests::support::reply;

/// A panel whose button sends to the Project Agent and notifies.
fn talk_doc() -> Value {
    json!({
        "pipeui": 1, "id": "talk", "title": "Talk",
        "ui": {"kind": "button", "id": "go", "label": "Go"},
        "sinks": {
            "tell": {"kind": "agent", "label": "From Talk"},
            "ping": {"kind": "notify", "title": "Ping"}
        },
        "pipes": [
            {"from": "go.click", "to": "tell.send"},
            {"from": "go.click", "to": "ping.send"}
        ]
    })
}

fn last_input(harness: &mut Harness, count: usize) -> String {
    let requests = harness.requests(count);
    format!("{:?}", requests[count - 1].history.last())
}

#[test]
fn a_panel_command_starts_the_driver() {
    let doc = runner_doc(&["true"], "testing");
    let mut harness = rig(Vec::new(), AutonomyLevel::Balanced, vec![view(doc, true)]).start();
    harness.send(Command::Pipe(PipeCommand::Visible {
        panel: "runner".to_owned(),
        visible: true,
    }));
    harness.next("the pipeui panels", &|event| {
        matches!(event, Event::PipePanels(_))
    });
    harness.stop();
}

#[test]
fn a_panel_talks_to_the_project_agent_only_in_an_open_conversation() {
    let steps = vec![reply("On it."), reply("Fixing it.")];
    let mut harness = rig(steps, AutonomyLevel::Balanced, vec![view(talk_doc(), true)]).start();
    panels(&mut harness);
    element(&harness, "talk", click("go"));
    let refusal = harness.refused(&Subject::View("talk".to_owned()));
    assert!(refusal.starts_with("Open a conversation"), "{refusal}");
    harness.open();
    element(&harness, "talk", click("go"));
    let sent = last_input(&mut harness, 1);
    assert!(sent.contains("[panel \\\"Title talk\\\" · tell]"), "{sent}");
    harness.until("the notification", &|seen| {
        seen.iter().any(|event| {
            matches!(event, Event::Pipe(pipeui_core::driver::DriverEvent::Notify { title, .. }) if title == "Ping")
        })
    });
    harness.turn_finished();
    let diagnostic = Diagnostic::new(Code::Json, "/ui", "the button has no label");
    harness.send(Command::Pipe(PipeCommand::AskFix {
        panel: "unknown".to_owned(),
        node: "go".to_owned(),
        diagnostic,
    }));
    let asked = last_input(&mut harness, 2);
    assert!(
        asked.contains("The \\\"unknown\\\" panel (unknown)"),
        "{asked}"
    );
    assert!(asked.contains("the button has no label"), "{asked}");
    harness.stop();
}

#[test]
fn a_mock_s_change_request_reaches_the_agent_framed_as_one() {
    let steps = vec![reply("Dispatching the change.")];
    let unit = rig(steps, AutonomyLevel::Balanced, vec![view(talk_doc(), true)]).unit();
    unit.service.handle(Command::OpenConversation);
    unit.events();
    let changes = Payload::new(
        Mime::parse("text/plain").unwrap(),
        Arc::from(&b"title: Calc"[..]),
    );
    unit.service.pipe_event(DriverEvent::Agent {
        panel: "talk".to_owned(),
        node: "apply".to_owned(),
        mode: pipeui_core::doc::AgentMode::Change,
        message: changes,
    });
    unit.events();
    let requests = unit.rig.reasoner.requests();
    let sent = format!("{:?}", requests[0].history.last());
    assert!(
        sent.contains(
            "[from panel talk] [change request from panel \\\"talk\\\" (talk) · apply] \
             title: Calc"
        ),
        "{sent}"
    );
}

#[test]
fn what_a_panel_tried_on_its_own_is_logged_and_shown() {
    let unit = rig(
        Vec::new(),
        AutonomyLevel::Balanced,
        vec![view(talk_doc(), true)],
    )
    .unit();
    let mut report = pipeui_core::Report::new();
    let message = "This panel tried to set off \"Paint\" (paint.dispatch) on its own";
    report.error(Diagnostic::new(Code::NotByUser, "/sinks/paint", message));
    report.error(Diagnostic::new(
        Code::Runtime,
        "/sinks/save",
        "the disk is full",
    ));
    unit.service.pipe_event(DriverEvent::Diagnostics {
        panel: "talk".to_owned(),
        report: report.clone(),
    });
    let shown = unit.events().into_iter().any(|event| {
        matches!(&event, Event::Pipe(DriverEvent::Diagnostics { panel, report: said })
            if panel == "talk" && *said == report)
    });
    assert!(shown);
    unit.service.pipe_event(DriverEvent::ApprovalClosed {
        panel: "talk".to_owned(),
        run: RunId(1),
    });
    assert!(!unit.events().is_empty());
}

#[test]
fn the_driver_starts_once_and_stays_stopped() {
    let unit = rig(
        Vec::new(),
        AutonomyLevel::Balanced,
        vec![view(talk_doc(), true)],
    )
    .unit();
    let service = &unit.service;
    service.pipe_sync(BTreeSet::new());
    assert!(
        unit.events().is_empty(),
        "nothing syncs before the driver starts"
    );
    unit.rig.store.fail.set("load_workspace");
    service.start_pipeui();
    service.start_pipeui();
    polywright_testkit::wait_until("the sync ends", &mut || {
        !service.pipeui.dirty.lock().unwrap().running
    });
    assert!(
        !unit
            .events()
            .iter()
            .any(|event| matches!(event, Event::PipePanels(_))),
        "a workspace that can't be read syncs nothing"
    );
    unit.rig.store.fail.clear("load_workspace");
    service.pipe_sync(BTreeSet::from(["talk".to_owned()]));
    wait_until_panels(&unit);
    service.stop_pipeui();
    service.stop_pipeui();
    service.start_pipeui();
    assert!(service.pipeui.driver.lock().unwrap().is_none());
    // A command to a stopped driver goes nowhere.
    service.pipe(PipeCommand::Visible {
        panel: "talk".to_owned(),
        visible: false,
    });
}

/// A bug in syncing the panels ends just that sync and is told; the sync
/// is no longer marked running, so the next ask syncs.
#[test]
fn a_bug_in_a_sync_is_told_and_the_next_sync_still_runs() {
    let unit = rig(
        Vec::new(),
        AutonomyLevel::Balanced,
        vec![view(talk_doc(), true)],
    )
    .unit();
    let service = &unit.service;
    unit.rig.store.fail.set("panic:load_workspace");
    service.start_pipeui();
    let mut seen = Vec::new();
    polywright_testkit::wait_until("the bug's notice", &mut || {
        seen.extend(unit.link.drain());
        seen.iter().any(|event| {
            matches!(event, Event::Notice { text, .. } if text.contains("while syncing the panels"))
        })
    });
    assert!(!service.pipeui.dirty.lock().unwrap().running);
    unit.rig.store.fail.clear("panic:load_workspace");
    service.pipe_sync(BTreeSet::new());
    wait_until_panels(&unit);
    service.stop_pipeui();
}

fn wait_until_panels(unit: &crate::tests::support::Unit) {
    let mut seen = Vec::new();
    polywright_testkit::wait_until("the panels", &mut || {
        seen.extend(unit.link.drain());
        seen.iter()
            .any(|event| matches!(event, Event::PipePanels(_)))
    });
}

#[test]
fn the_ports_see_the_service_while_it_lives() {
    let unit = rig(Vec::new(), AutonomyLevel::Autonomous, Vec::new()).unit();
    let host = ServiceHost(Arc::downgrade(&unit.service));
    assert_eq!(host.preferences().autonomy, AutonomyLevel::Autonomous);
    let id = host.started("Work".to_owned(), "runner", RunId(4)).unwrap();
    assert!(matches!(
        unit.service.state().targets.get(&id),
        Some(Target::Pipe(panel, RunId(4))) if panel == "runner"
    ));
    host.finished(id, ActivityOutcome::Succeeded);
    assert!(!unit.service.state().targets.contains_key(&id));
    let events = unit.events();
    assert!(events.iter().any(|event| matches!(
        event,
        Event::ActivityFinished { id: done, outcome: ActivityOutcome::Succeeded } if *done == id
    )));
    let gone = ServiceHost(Weak::new());
    assert_eq!(gone.preferences().autonomy, AutonomyLevel::GuideMe);
    assert_eq!(gone.started("Work".to_owned(), "runner", RunId(1)), None);
    gone.finished(ActivityId(1), ActivityOutcome::Cancelled);
    driver_sink(Weak::new())(DriverEvent::ApprovalClosed {
        panel: "runner".to_owned(),
        run: RunId(1),
    });
}

#[test]
fn a_message_that_isnt_text_is_described() {
    let unit = rig(Vec::new(), AutonomyLevel::Balanced, Vec::new()).unit();
    let bytes = Payload::new(
        Mime::parse("application/octet-stream").unwrap(),
        Arc::from(&[0xff][..]),
    );
    unit.service.pipe_event(DriverEvent::Agent {
        panel: "raw".to_owned(),
        node: "tell".to_owned(),
        mode: pipeui_core::doc::AgentMode::Ask,
        message: bytes,
    });
    let events = unit.events();
    assert!(
        events
            .iter()
            .any(|event| matches!(event, Event::Refused { .. }))
    );
    assert!(
        events
            .iter()
            .any(|event| matches!(event, Event::Pipe(DriverEvent::Agent { .. })))
    );
}

/// The ids and titles of the panels the UI is sent next, once `ready`
/// says they are what was asked for.
fn listed(
    harness: &mut Harness,
    ready: &dyn Fn(&[PipePanel]) -> bool,
) -> Vec<(String, String, bool)> {
    let event = harness.next(
        "the pipeui panels",
        &|event| matches!(event, Event::PipePanels(panels) if ready(panels)),
    );
    let Event::PipePanels(panels) = event else {
        unreachable!("waited for it")
    };
    panels
        .into_iter()
        .map(|panel| (panel.id, panel.title, panel.accepted))
        .collect()
}

#[test]
fn the_panel_list_commands_work_on_pipeui_panels() {
    let mut second = runner_doc(&["true"], "testing");
    second["id"] = json!("second");
    let views = vec![
        view(runner_doc(&["true"], "testing"), false),
        view(second, true),
    ];
    let mut harness = rig(Vec::new(), AutonomyLevel::Balanced, views).start();
    panels(&mut harness);
    let row = |id: &str, title: &str, accepted: bool| (id.to_owned(), title.to_owned(), accepted);

    harness.send(Command::AcceptView("runner".to_owned()));
    let accepted = listed(&mut harness, &|panels| panels[0].accepted);
    assert_eq!(
        accepted,
        [
            row("runner", "Title runner", true),
            row("second", "Title second", true)
        ]
    );

    harness.send(Command::RenameView {
        view: "runner".to_owned(),
        title: "Builds".to_owned(),
    });
    let renamed = listed(&mut harness, &|panels| panels[0].title == "Builds");
    assert_eq!(
        renamed,
        [
            row("runner", "Builds", true),
            row("second", "Title second", true)
        ]
    );

    harness.send(Command::MoveView {
        view: "second".to_owned(),
        index: 0,
    });
    let moved = listed(&mut harness, &|panels| panels[0].id == "second");
    assert_eq!(
        moved,
        [
            row("second", "Title second", true),
            row("runner", "Builds", true)
        ]
    );

    harness.send(Command::RemoveView("runner".to_owned()));
    let removed = listed(&mut harness, &|panels| panels.len() == 1);
    assert_eq!(removed, [row("second", "Title second", true)]);
    harness.stop();
}
