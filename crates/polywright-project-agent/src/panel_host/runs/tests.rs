//! A panel's run button under each autonomy level: Autonomous runs a
//! two-way command at once; Guide me asks, and "Always allow" pins the
//! answer to the command's template; a one-way command always asks.

use panel_spec::slice::{Actor, Origin};
use polywright_core::decision::AutonomyLevel;
use polywright_core::settings::UserSettings;
use polywright_core::worker::{Event, PanelCommand, PanelEvent, RunAsk, RunVerdict};
use polywright_testkit::wait_until;
use serde_json::{Value, json};

use super::*;
use crate::panel_host::tests::wait_for;
use crate::tests::support::{Rig, Unit};

/// A unit at `autonomy` with a `command` item `command/<id>` running `argv`
/// in `category`.
fn unit_with(autonomy: AutonomyLevel, commands: &[(&str, &[&str], &str)]) -> Unit {
    let settings = UserSettings {
        autonomy,
        ..UserSettings::default()
    };
    let unit = Rig::new(Vec::new()).settings(settings).unit();
    for (id, argv, category) in commands {
        let fields = json!({"title": format!("Run {id}"), "argv": argv, "category": category});
        let create = Mutation::CreateItem {
            kind: polywright_core::kind::COMMAND.to_owned(),
            id: Some((*id).to_owned()),
            fields: fields.as_object().cloned().unwrap(),
        };
        let origin = Origin::System;
        unit.service
            .model()
            .apply(Envelope::new(create, Actor::User, origin))
            .unwrap();
    }
    unit
}

/// Press the run button of `command/<id>`.
fn press(unit: &Unit, id: &str) {
    unit.service.panel(PanelCommand::Run {
        panel: "checks".to_owned(),
        command: format!("command/{id}"),
    });
}

/// The run item that ended, once one did: its fields.
fn ended_run(unit: &Unit) -> serde_json::Map<String, Value> {
    let mut found = None;
    wait_until("a run to end", &mut || {
        let items = unit.service.model().backend().load_all_items().unwrap();
        found = items
            .into_iter()
            .filter(|record| record.kind.as_str() == RUN)
            .find(|record| record.fields.get("ended").is_some())
            .map(|record| record.fields);
        found.is_some()
    });
    found.unwrap()
}

/// The approval asked, once it is.
fn asked(unit: &Unit) -> RunAsk {
    wait_for(unit, "the approval", |event| match event {
        Event::Panel(PanelEvent::Approval { ask, .. }) => Some(ask.clone()),
        _ => None,
    })
}

#[cfg(unix)]
#[test]
fn autonomous_runs_a_check_at_once_and_records_it() {
    let unit = unit_with(
        AutonomyLevel::Autonomous,
        &[("hi", &["sh", "-c", "echo hi; exit 2"], "check")],
    );
    press(&unit, "hi");
    let run = ended_run(&unit);
    assert_eq!(run["status"], "failed");
    assert_eq!(run["exit"], 2);
    assert_eq!(run["stdout"], "hi\n");
    assert_eq!(run["title"], "Run hi");
    wait_for(&unit, "the run ended", |event| match event {
        Event::Panel(PanelEvent::Running { going: false, .. }) => Some(()),
        _ => None,
    });
}

#[cfg(unix)]
#[test]
fn guide_me_asks_first_and_always_allow_is_remembered() {
    let unit = unit_with(
        AutonomyLevel::GuideMe,
        &[("ok", &["sh", "-c", "echo ok"], "check")],
    );
    press(&unit, "ok");
    let ask = asked(&unit);
    assert_eq!(ask.argv, ["sh", "-c", "echo ok"]);
    assert_eq!(ask.category, "check");
    assert!(ask.can_remember);
    // Another panel's answer does nothing.
    unit.service.approve_run("other", ask.run, RunVerdict::Once);
    unit.service
        .approve_run("checks", ask.run, RunVerdict::Always);
    assert_eq!(ended_run(&unit)["status"], "succeeded");
    // Asked no more for the same command in the same panel.
    press(&unit, "ok");
    wait_until("the second run", &mut || {
        let items = unit.service.model().backend().load_all_items().unwrap();
        items
            .iter()
            .filter(|record| record.kind.as_str() == RUN && record.fields.contains_key("ended"))
            .count()
            == 2
    });
}

#[cfg(unix)]
#[test]
fn a_denied_or_cancelled_run_does_not_run_on() {
    let unit = unit_with(
        AutonomyLevel::Balanced,
        &[
            ("slow", &["sleep", "30"], "check"),
            ("deploy", &["sh", "-c", "echo shipped"], "external"),
        ],
    );
    press(&unit, "slow");
    let ask = asked(&unit);
    unit.service
        .approve_run("checks", ask.run, RunVerdict::Deny);
    wait_for(&unit, "the approval closed", |event| match event {
        Event::Panel(PanelEvent::ApprovalClosed { run, .. }) if *run == ask.run => Some(()),
        _ => None,
    });
    // Answering it again finds nothing waiting.
    unit.service
        .approve_run("checks", ask.run, RunVerdict::Once);

    // A one-way command can't be always allowed: it runs this once.
    press(&unit, "deploy");
    let deploy = asked(&unit);
    assert!(!deploy.can_remember);
    unit.service
        .approve_run("checks", deploy.run, RunVerdict::Always);
    let refusal = wait_for(&unit, "the refusal", |event| match event {
        Event::Panel(PanelEvent::Refused { errors, .. }) => Some(errors[0].message.clone()),
        _ => None,
    });
    assert!(refusal.contains("one-way doors"), "{refusal}");
    assert_eq!(ended_run(&unit)["stdout"], "shipped\n");

    // A waiting approval goes away when cancelled; a going run stops.
    press(&unit, "slow");
    let waiting = asked(&unit);
    unit.service.cancel_run("checks", waiting.run);
    press(&unit, "slow");
    let go = asked(&unit);
    unit.service.approve_run("checks", go.run, RunVerdict::Once);
    wait_for(&unit, "the run going", |event| match event {
        Event::Panel(PanelEvent::Running { going: true, .. }) => Some(()),
        _ => None,
    });
    unit.service.cancel_run("other", go.run);
    unit.service.cancel_run("checks", go.run);
    wait_until("the slow run cancelled", &mut || {
        let items = unit.service.model().backend().load_all_items().unwrap();
        items
            .iter()
            .any(|record| record.fields.get("status") == Some(&json!("cancelled")))
    });
    unit.service.stop_panels();
}

#[test]
fn what_is_not_a_runnable_command_is_refused() {
    let unit = unit_with(
        AutonomyLevel::Autonomous,
        &[
            ("empty", &[], "check"),
            ("nowhere", &["polywright-no-such-program"], "check"),
        ],
    );
    let note = Mutation::CreateItem {
        kind: polywright_core::kind::COLLECTION.to_owned(),
        id: Some("notes".to_owned()),
        fields: Default::default(),
    };
    unit.service
        .model()
        .apply(Envelope::new(note, Actor::User, Origin::System))
        .unwrap();
    for command in [
        "command/missing",
        "not a key",
        "collection/notes",
        "command/empty",
    ] {
        unit.service.panel(PanelCommand::Run {
            panel: "checks".to_owned(),
            command: command.to_owned(),
        });
        wait_for(&unit, command, |event| match event {
            Event::Panel(PanelEvent::Refused { .. }) => Some(()),
            _ => None,
        });
    }
    press(&unit, "nowhere");
    let why = wait_for(&unit, "the start failure", |event| match event {
        Event::Panel(PanelEvent::Refused { errors, .. }) => Some(errors[0].message.clone()),
        _ => None,
    });
    assert!(why.contains("couldn't start"), "{why}");
    assert_eq!(ended_run(&unit)["status"], "failed");
}

#[cfg(unix)]
#[test]
fn a_run_stopped_before_its_process_starts_stops_as_it_starts() {
    let unit = unit_with(
        AutonomyLevel::Autonomous,
        &[("slow", &["sleep", "30"], "check")],
    );
    let next = unit.service.panels.runs.next.load(Ordering::SeqCst);
    lock(&unit.service.panels.runs.stopped).insert(next);
    press(&unit, "slow");
    assert_eq!(ended_run(&unit)["status"], "cancelled");
    assert!(lock(&unit.service.panels.runs.stopped).is_empty());
}

#[cfg(unix)]
#[test]
fn a_run_going_when_the_host_stops_is_stopped_with_it() {
    let unit = unit_with(
        AutonomyLevel::Autonomous,
        &[("slow", &["sleep", "30"], "check")],
    );
    press(&unit, "slow");
    let runs = &unit.service.panels.runs;
    wait_until("the run's process to start", &mut || {
        !lock(&runs.going).is_empty()
    });
    unit.service.stop_panels();
    assert!(lock(&runs.going).is_empty(), "nothing is left going");
    assert_eq!(ended_run(&unit)["status"], "cancelled");
}
