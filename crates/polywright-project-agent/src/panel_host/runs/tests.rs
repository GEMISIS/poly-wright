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
fn a_run_that_makes_another_commands_program_turns_its_button_on() {
    // A build makes `./build/game`: Run is off until it ran, and on as
    // soon as it ended, with no Check again.
    let build = "mkdir build && printf '#!/bin/sh\\n' > build/game && chmod +x build/game";
    let unit = unit_with(
        AutonomyLevel::Autonomous,
        &[
            ("build", &["sh", "-c", build], "check"),
            ("play", &["./build/game"], "run"),
        ],
    );
    let blocked = || unit.service.panels.availability.blocked();
    unit.service.check_agents(None);
    assert_eq!(
        blocked().get("command/play").map(String::as_str),
        Some("./build/game isn't there yet")
    );
    press(&unit, "build");
    assert_eq!(ended_run(&unit)["status"], "succeeded");
    wait_until("the play button to come on", &mut || blocked().is_empty());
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
    // A program that isn't there is refused before anything starts.
    press(&unit, "nowhere");
    let why = wait_for(&unit, "the missing program", |event| match event {
        Event::Panel(PanelEvent::Refused { errors, .. }) => Some(errors[0].message.clone()),
        Event::Panel(PanelEvent::Approval { .. }) => panic!("never asked"),
        _ => None,
    });
    assert_eq!(
        why,
        "“Run nowhere” can't run: polywright-no-such-program isn't installed"
    );
    let items = unit.service.model().backend().load_all_items().unwrap();
    assert!(items.iter().all(|record| record.kind.as_str() != RUN));
}

#[cfg(unix)]
#[test]
fn a_program_that_is_there_but_cant_start_says_why() {
    // Its program is there, but its arguments are longer than the system
    // takes: it won't start it.
    let long = "x".repeat(4 << 20);
    let unit = unit_with(
        AutonomyLevel::Autonomous,
        &[("garbage", &["true", &long], "check")],
    );
    press(&unit, "garbage");
    let key = panel_spec::ActionKey::command("command/garbage");
    let (mut refused, mut failed) = (None, None);
    wait_until(
        "the start failure, on the panel and its button",
        &mut || {
            for event in unit.link.drain() {
                match event {
                    Event::Panel(PanelEvent::Refused { errors, .. }) => {
                        refused = Some(errors[0].message.clone());
                    }
                    Event::Panel(PanelEvent::Actions { actions, .. }) => {
                        let found = actions.into_iter().find(|action| action.key == key);
                        if let Some(ActionState::Failed { reason }) =
                            found.map(|action| action.state)
                        {
                            failed = Some(reason);
                        }
                    }
                    _ => {}
                }
            }
            refused.is_some() && failed.is_some()
        },
    );
    for why in [refused.unwrap(), failed.unwrap()] {
        assert!(why.contains("couldn't start"), "{why}");
    }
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

#[cfg(unix)]
#[test]
fn a_second_press_while_a_command_waits_or_goes_starts_nothing() {
    let unit = unit_with(
        AutonomyLevel::Balanced,
        &[("slow", &["sleep", "30"], "check")],
    );
    press(&unit, "slow");
    let first = asked(&unit);
    // A double press while it waits: told, not asked again.
    press(&unit, "slow");
    let told = wait_for(&unit, "the notice", |event| match event {
        Event::Notice { text, .. } if text.contains("already running") => Some(text.clone()),
        _ => None,
    });
    assert_eq!(told, "“Run slow” is already running.");
    assert_eq!(lock(&unit.service.panels.runs.waiting).len(), 1);
    // Another panel's press of the same command is its own.
    unit.service.panel(PanelCommand::Run {
        panel: "other".to_owned(),
        command: "command/slow".to_owned(),
    });
    let other = asked(&unit);
    unit.service.cancel_run("other", other.run);
    // Denied, it can be pressed again; going, a press starts nothing.
    unit.service
        .approve_run("checks", first.run, RunVerdict::Deny);
    press(&unit, "slow");
    let again = asked(&unit);
    unit.service
        .approve_run("checks", again.run, RunVerdict::Once);
    wait_for(&unit, "the run going", |event| match event {
        Event::Panel(PanelEvent::Running { going: true, .. }) => Some(()),
        _ => None,
    });
    press(&unit, "slow");
    wait_for(&unit, "the notice", |event| match event {
        Event::Notice { text, .. } if text.contains("already running") => Some(()),
        _ => None,
    });
    assert!(lock(&unit.service.panels.runs.waiting).is_empty());
    // Once it ended, a press runs it again.
    unit.service.cancel_run("checks", again.run);
    ended_run(&unit);
    wait_until("the command freed", &mut || {
        lock(&unit.service.panels.runs.busy).is_empty()
    });
    press(&unit, "slow");
    asked(&unit);
    unit.service.stop_panels();
}

#[cfg(unix)]
#[test]
fn a_run_that_ends_before_it_is_noted_going_leaves_nothing_going() {
    let unit = unit_with(AutonomyLevel::Autonomous, &[("quick", &["true"], "check")]);
    // The process ends while its start is still on the way.
    *lock(&unit.service.panels.runs.pause) = std::time::Duration::from_millis(300);
    press(&unit, "quick");
    assert_eq!(ended_run(&unit)["status"], "succeeded");
    wait_for(&unit, "the run ended", |event| match event {
        Event::Panel(PanelEvent::Running { going: false, .. }) => Some(()),
        _ => None,
    });
    // The press's work is done too.
    wait_until("the press handled", &mut || {
        unit.service.busy.load(Ordering::SeqCst) == 0
    });
    assert!(
        lock(&unit.service.panels.runs.going).is_empty(),
        "a run that ended is not left going"
    );
    // The approval card says what the command runs.
    let unit = unit_with(
        AutonomyLevel::GuideMe,
        &[("ok", &["sh", "-c", "echo ok"], "check")],
    );
    press(&unit, "ok");
    let ask = asked(&unit);
    assert_eq!((ask.cwd, ask.timeout_s), (None, None));
    assert!(ask.env.is_empty() && ask.scripts.is_empty());
}

#[cfg(unix)]
#[test]
fn a_run_whose_end_is_heard_before_it_is_noted_running_stays_ended() {
    let unit = unit_with(AutonomyLevel::Autonomous, &[("quick", &["true"], "check")]);
    // It ends while its start is on the way to saying it runs.
    *lock(&unit.service.panels.runs.noting) = std::time::Duration::from_millis(500);
    press(&unit, "quick");
    let told = told_until_ended(&unit, "quick");
    assert_eq!(told.last().unwrap().state, ActionState::Done);
    wait_until("the press handled", &mut || {
        unit.service.busy.load(Ordering::SeqCst) == 0
    });
    // Its start went on to say it runs: the button heard nothing of it.
    let key = panel_spec::ActionKey::command("command/quick");
    let running_again = unit.link.drain().into_iter().any(|event| match event {
        Event::Panel(PanelEvent::Actions { actions, .. }) => actions
            .iter()
            .any(|action| action.key == key && action.state.is_live()),
        _ => false,
    });
    assert!(!running_again, "a run that ended never runs again");
}

/// The state of `command/<id>` told to the checks panel next whose word
/// is `word`.
fn state_told(unit: &Unit, id: &str, word: &'static str) -> panel_spec::Action {
    let key = panel_spec::ActionKey::command(&format!("command/{id}"));
    wait_for(unit, word, |event| match event {
        Event::Panel(PanelEvent::Actions { panel, actions }) if panel == "checks" => actions
            .iter()
            .find(|action| action.key == key && action.state.word() == word)
            .cloned(),
        _ => None,
    })
}

/// Press Stop beside `command/<id>` on the checks panel.
fn stop(unit: &Unit, id: &str) {
    unit.service.panel(PanelCommand::Stop {
        panel: "checks".to_owned(),
        action: panel_spec::ActionKey::command(&format!("command/{id}")),
    });
}

#[cfg(unix)]
#[test]
fn a_run_buttons_state_follows_its_run_and_stop_stops_it() {
    let unit = unit_with(
        AutonomyLevel::Balanced,
        &[("slow", &["sleep", "30"], "check")],
    );
    press(&unit, "slow");
    let waiting = state_told(&unit, "slow", "waiting");
    assert_eq!(waiting.title, "Run slow");
    // Stop while it waits closes its approval.
    stop(&unit, "slow");
    state_told(&unit, "slow", "stopped");
    // Denied is stopped too.
    press(&unit, "slow");
    let ask = asked(&unit);
    unit.service
        .approve_run("checks", ask.run, RunVerdict::Deny);
    state_told(&unit, "slow", "stopped");
    // Going, Stop ends it.
    press(&unit, "slow");
    let ask = asked(&unit);
    unit.service
        .approve_run("checks", ask.run, RunVerdict::Once);
    state_told(&unit, "slow", "running");
    stop(&unit, "slow");
    state_told(&unit, "slow", "stopped");
    // Nothing going: Stop does nothing.
    stop(&unit, "slow");
    unit.service.stop_panels();
}

#[cfg(unix)]
#[test]
fn a_failed_run_says_why_on_its_button() {
    let unit = unit_with(
        AutonomyLevel::Autonomous,
        &[
            (
                "bad",
                &[
                    "sh",
                    "-c",
                    "echo first >&2; echo 'no such file' >&2; exit 3",
                ],
                "check",
            ),
            ("good", &["true"], "check"),
        ],
    );
    press(&unit, "bad");
    let failed = state_told(&unit, "bad", "failed");
    assert_eq!(
        failed.state,
        ActionState::Failed {
            reason: "no such file".to_owned()
        }
    );
    // Its button says what happened in words, with the error's first line
    // (issue #268: a run too short to see seemed to do nothing).
    assert_eq!(failed.said, "Run bad failed: no such file");
    assert_eq!(
        last_run(&unit, "bad")["said"],
        "Run bad failed: no such file"
    );
    press(&unit, "good");
    let done = state_told(&unit, "good", "done");
    assert_eq!(done.said, "Passed in under a second");
    assert_eq!(last_run(&unit, "good")["said"], "Passed in under a second");
}

#[test]
fn a_run_that_failed_saying_no_error_line_says_why_its_button_does() {
    let ended = Ended {
        panel: "checks".to_owned(),
        run: 1,
        command: "command/build".to_owned(),
        item: "run/build-1".to_owned(),
        title: "Build".to_owned(),
        activity: polywright_core::ActivityId(1),
        spec: polywright_core::command::workflow::from_text("build", "make all").unwrap(),
        started: std::time::Instant::now(),
    };
    let failed = |reason: &str| ActionState::Failed {
        reason: reason.to_owned(),
    };
    let said = |state: &ActionState| said_of(&ended, RunStatus::Failed, state, &[]);
    assert_eq!(
        said(&failed("It exited with code 2.")),
        "Build failed: it exited with code 2."
    );
    assert_eq!(said(&failed("")), "Build failed");
    // A line the program printed goes in as it printed it.
    assert_eq!(
        said(&failed("CMake Error at CMakeLists.txt:3")),
        "Build failed: CMake Error at CMakeLists.txt:3"
    );
    let first = ["error: one".to_owned(), "error: two".to_owned()];
    assert_eq!(
        said_of(&ended, RunStatus::Failed, &failed("x"), &first),
        "Build failed: error: one"
    );
    assert_eq!(
        said_of(&ended, RunStatus::Succeeded, &ActionState::Done, &[]),
        "Built in under a second"
    );
}

#[test]
fn how_a_run_ended_is_said_in_a_line() {
    let exit = |code: Option<i32>, (success, cancelled, timed_out)| Exit {
        code,
        success,
        cancelled,
        timed_out,
        duration_ms: 1,
    };
    let failed = |reason: &str| ActionState::Failed {
        reason: reason.to_owned(),
    };
    let ok = exit(Some(0), (true, false, false));
    assert_eq!(ended_state(&ok, "", &[]), ActionState::Done);
    let cancelled = exit(None, (false, true, false));
    assert_eq!(ended_state(&cancelled, "", &[]), ActionState::Stopped);
    let late = exit(None, (false, false, true));
    assert_eq!(ended_state(&late, "x", &[]), failed("It ran out of time."));
    let code = exit(Some(2), (false, false, false));
    assert_eq!(
        ended_state(&code, " \n", &[]),
        failed("It exited with code 2.")
    );
    let signal = exit(None, (false, false, false));
    assert_eq!(
        ended_state(&signal, "", &[]),
        failed("It was ended by a signal.")
    );
}

/// The `command` item `command/<id>`'s last run, once it says one ended.
fn last_run(unit: &Unit, id: &str) -> Value {
    let key = ItemKey::parse(&format!("command/{id}")).unwrap();
    let mut found = None;
    wait_until("the command to say how it last ran", &mut || {
        let record = unit.service.model().backend().load_item(&key).unwrap();
        found = record.and_then(|record| record.fields.get("last_run").cloned());
        found.as_ref().is_some_and(|run| run.get("ended").is_some())
    });
    found.unwrap()
}

#[cfg(unix)]
#[test]
fn a_command_keeps_how_it_last_ran_with_its_error_lines() {
    // Live run 13: Godot exited 0 having said a dozen errors, the run
    // item kept them, and the command's card said "Never run": the card
    // reads the command, which never heard of its runs.
    let script = "echo 'Godot Engine v4.5' ; \
                  echo 'ERROR: No loader found for resource: res://a.png' >&2; \
                  echo '   at: _load (core/io/resource_loader.cpp:358)' >&2; \
                  echo 'SCRIPT ERROR: Cannot call method on a null value.' >&2; \
                  exit 0";
    let unit = unit_with(
        AutonomyLevel::Autonomous,
        &[("check", &["sh", "-c", script], "check")],
    );
    press(&unit, "check");
    let run = ended_run(&unit);
    let last = last_run(&unit, "check");
    // Exit 0 having said errors is a failure.
    assert_eq!(last["status"], "failed");
    assert_eq!(run["status"], "failed");
    assert_eq!(last["exit"], 0);
    assert_eq!(last["ended"], run["ended"]);
    assert_eq!(
        last["errors"],
        json!([
            "ERROR: No loader found for resource: res://a.png",
            "SCRIPT ERROR: Cannot call method on a null value."
        ])
    );
    let item = last["run"].as_str().unwrap_or_default();
    assert!(item.starts_with("run/check-"), "{item}");
    // What it last did is not what it runs: it runs as it did.
    let key = ItemKey::parse("command/check").unwrap();
    let record = unit.service.model().backend().load_item(&key).unwrap();
    let spec = CommandSpec::from_fields(&record.unwrap().fields).unwrap();
    assert_eq!(spec.argv[0], "sh");
}

#[cfg(unix)]
#[test]
fn a_run_whose_only_problem_is_an_exit_notice_fails_with_those_lines() {
    // Issue 146: 120 clean frames, then the engine's exit notices.
    let script = "echo 'Godot Engine v4.5'; echo '120 frames'; \
                  echo 'ERROR: 1 resources still in use at exit.' >&2; \
                  echo 'Resource still in use: res://m.mp3 (AudioStreamMP3)' >&2; \
                  echo 'Leaked instance: AudioStreamPlaybackMP3:-92' >&2; exit 0";
    let unit = unit_with(
        AutonomyLevel::Autonomous,
        &[("check", &["sh", "-c", script], "check")],
    );
    press(&unit, "check");
    let last = last_run(&unit, "check");
    assert_eq!(last["status"], "failed");
    assert_eq!(last["exit"], 0);
    assert_eq!(
        last["errors"],
        json!([
            "ERROR: 1 resources still in use at exit.",
            "Resource still in use: res://m.mp3 (AudioStreamMP3)",
            "Leaked instance: AudioStreamPlaybackMP3:-92"
        ])
    );
}

#[cfg(unix)]
#[test]
fn a_command_that_fails_quietly_keeps_its_last_line_as_its_error() {
    let unit = unit_with(
        AutonomyLevel::Autonomous,
        &[(
            "bad",
            &["sh", "-c", "echo 'no such file' >&2; exit 3"],
            "check",
        )],
    );
    press(&unit, "bad");
    let last = last_run(&unit, "bad");
    assert_eq!(last["status"], "failed");
    assert_eq!(last["exit"], 3);
    assert_eq!(last["errors"], json!(["no such file"]));
}

/// A unit with `command/<id>` declaring `fields` beyond its argv.
fn declaring(id: &str, fields: Value) -> Unit {
    let unit = unit_with(AutonomyLevel::Autonomous, &[]);
    let mut all =
        json!({"title": id, "argv": ["sh", "-c", "echo main; exit 0"], "category": "check"});
    for (name, value) in fields.as_object().unwrap() {
        all[name] = value.clone();
    }
    let create = Mutation::CreateItem {
        kind: polywright_core::kind::COMMAND.to_owned(),
        id: Some(id.to_owned()),
        fields: all.as_object().cloned().unwrap(),
    };
    let origin = Origin::System;
    unit.service
        .model()
        .apply(Envelope::new(create, Actor::User, origin))
        .unwrap();
    unit
}

#[cfg(unix)]
#[test]
fn what_a_command_declares_before_it_runs_first_in_the_same_press() {
    let unit = declaring(
        "play",
        json!({"before": [["sh", "-c", "echo imported"], ["sh", "-c", "echo built"]]}),
    );
    press(&unit, "play");
    let run = ended_run(&unit);
    assert_eq!(run["status"], "succeeded");
    assert_eq!(run["stdout"], "imported\nbuilt\nmain\n");
    state_told(&unit, "play", "done");
}

/// Every state of `command/<id>` told to the checks panel until one says
/// its run ended.
fn told_until_ended(unit: &Unit, id: &str) -> Vec<panel_spec::Action> {
    let key = panel_spec::ActionKey::command(&format!("command/{id}"));
    let mut told = Vec::new();
    wait_until("the run to end", &mut || {
        for event in unit.link.drain() {
            if let Event::Panel(PanelEvent::Actions { panel, actions }) = event
                && panel == "checks"
            {
                told.extend(actions.into_iter().filter(|action| action.key == key));
            }
        }
        told.last()
            .is_some_and(|action: &panel_spec::Action| !action.state.is_live())
    });
    told
}

#[cfg(unix)]
#[test]
fn a_run_going_tells_its_step_and_what_it_printed_and_its_record_ends_the_same() {
    // The command goes on until the test, having seen both its lines on
    // the card, says so (a bound of its own, so a failing run ends).
    let command = "echo game; echo oops >&2; n=0; \
                   while [ ! -e go ] && [ $n -lt 400 ]; do sleep 0.05; n=$((n+1)); done";
    let unit = declaring(
        "play",
        json!({
            "before": [["sh", "-c", "echo configured"], ["sh", "-c", "echo built >&2"]],
            "argv": ["sh", "-c", command]
        }),
    );
    press(&unit, "play");
    let key = panel_spec::ActionKey::command("command/play");
    let mut told: Vec<panel_spec::Action> = Vec::new();
    wait_until("both its lines shown going", &mut || {
        for event in unit.link.drain() {
            if let Event::Panel(PanelEvent::Actions { panel, actions }) = event
                && panel == "checks"
            {
                told.extend(actions.into_iter().filter(|action| action.key == key));
            }
        }
        told.iter().any(|action| {
            action.state == ActionState::Running
                && action.output.contains("game")
                && action.output.contains("oops")
        })
    });
    std::fs::write(unit.service.panels.runs.root.join("go"), "").unwrap();
    told.extend(told_until_ended(&unit, "play"));
    let running: Vec<&panel_spec::Action> = told
        .iter()
        .filter(|action| action.state == ActionState::Running)
        .collect();
    // The last step it was told on is the command, the third.
    let step = running.iter().rev().find_map(|action| action.step.clone());
    assert_eq!(
        step.map(|step| step.words()),
        Some(format!("Step 3 of 3: sh -c {command}"))
    );
    let shown = running
        .iter()
        .rev()
        .map(|action| action.output.clone())
        .find(|output| !output.is_empty())
        .unwrap_or_default();
    // Once it ended, its card's record holds the text it showed going.
    let last = last_run(&unit, "play");
    assert_eq!(last["log"], shown, "{told:?}");
    // The steps print in turn; two lines on two pipes of one process may
    // arrive either way round.
    assert!(
        [
            "configured\nbuilt\ngame\noops",
            "configured\nbuilt\noops\ngame"
        ]
        .contains(&shown.as_str()),
        "{shown}"
    );
    let ended = told.last().unwrap();
    assert!(ended.output.is_empty() && ended.step.is_none(), "{ended:?}");
}

#[cfg(unix)]
#[test]
fn a_step_before_that_fails_stops_the_run_and_says_which() {
    let unit = declaring(
        "play",
        json!({"before": [["sh", "-c", "exit 4"], ["sh", "-c", "echo never"]]}),
    );
    press(&unit, "play");
    let run = ended_run(&unit);
    assert_eq!(run["status"], "failed");
    assert_eq!(run["exit"], 4);
    assert_eq!(run["stdout"], "");
    let last = last_run(&unit, "play");
    assert_eq!(
        last["errors"],
        json!(["error: `sh -c exit 4`, run before the command, failed"])
    );
}

#[cfg(unix)]
#[test]
fn a_step_before_that_cant_start_ends_the_run_saying_why() {
    let unit = declaring("play", json!({"before": [["./missing.sh"]]}));
    press(&unit, "play");
    let run = ended_run(&unit);
    assert_eq!(run["status"], "failed");
    let errors = last_run(&unit, "play")["errors"].clone();
    assert!(
        errors[0]
            .as_str()
            .is_some_and(|line| line.contains("missing.sh")),
        "{errors}"
    );
}

#[cfg(unix)]
#[test]
fn a_later_step_that_cant_start_ends_the_run_saying_why() {
    let unit = declaring(
        "play",
        json!({"before": [["sh", "-c", "echo first"], ["./missing.sh"]]}),
    );
    press(&unit, "play");
    let run = ended_run(&unit);
    assert_eq!(run["status"], "failed");
    assert_eq!(run["stdout"], "first\n");
    let errors = last_run(&unit, "play")["errors"].clone();
    assert!(
        errors[0]
            .as_str()
            .is_some_and(|line| line.starts_with("error: ") && line.contains("missing.sh")),
        "{errors}"
    );
}

#[cfg(unix)]
#[test]
fn output_a_command_declares_a_failure_fails_it_whatever_its_exit_code() {
    let unit = declaring(
        "play",
        json!({"argv": ["sh", "-c", "echo 'No loader found for res://a.png'"],
               "fails_on": ["No loader found"]}),
    );
    press(&unit, "play");
    let failed = state_told(&unit, "play", "failed");
    assert_eq!(
        failed.state,
        ActionState::Failed {
            reason: "Failed: 1 error line".to_owned()
        }
    );
    let last = last_run(&unit, "play");
    assert_eq!(
        (last["status"].clone(), last["exit"].clone()),
        (json!("failed"), json!(0))
    );
}

#[test]
fn errors_said_on_a_clean_exit_fail_the_run() {
    let ok = Exit {
        code: Some(0),
        success: true,
        cancelled: false,
        timed_out: false,
        duration_ms: 1,
    };
    let errors = ["ERROR: a".to_owned(), "ERROR: b".to_owned()];
    assert_eq!(judged(&ok, &errors), RunStatus::Failed);
    assert_eq!(judged(&ok, &[]), RunStatus::Succeeded);
    assert_eq!(
        ended_state(&ok, "", &errors),
        ActionState::Failed {
            reason: "Failed: 2 error lines".to_owned()
        }
    );
}
