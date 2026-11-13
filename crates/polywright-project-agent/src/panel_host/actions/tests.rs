//! The buttons' states: runs and agent calls, kept, rebuilt after a
//! restart, told to their panel once per change, and stopped by key.

use panel_spec::ActionTarget;
use polywright_core::store::StateStore;
use polywright_core::task::TaskStatus;
use polywright_core::worker::{Event, PanelEvent};

use super::*;
use polywright_testkit::wait_until;

use crate::panel_host::tests::wait_for;
use crate::tests::records::task;
use crate::tests::support::{Rig, Unit};

fn frog() -> ActionKey {
    ActionKey::agent("artist", vec!["sprite/frog".into()], Some("sheet".into()))
}

fn call(n: usize, state: ActionState, since_ms: u64) -> Call {
    Call {
        task: format!("task_{n}"),
        panel: "sprites".to_owned(),
        key: frog(),
        title: "artist on sprite/frog".to_owned(),
        state,
        since_ms,
    }
}

/// The actions told to `panel` next.
fn told(unit: &Unit, panel: &'static str) -> Vec<Action> {
    wait_for(unit, "the buttons' states", |event| match event {
        Event::Panel(PanelEvent::Actions { panel: to, actions }) if to == panel => {
            Some(actions.clone())
        }
        _ => None,
    })
}

#[test]
fn tasks_leave_their_buttons_in_the_state_they_are_in() {
    assert!(now_ms() > 0);
    let running = TaskStatus::Running { stage: None };
    for status in [TaskStatus::Queued, TaskStatus::Starting, running] {
        assert_eq!(task_state(&status), ActionState::Running);
    }
    let attention = TaskStatus::NeedsAttention {
        reason: "an approval".into(),
    };
    assert_eq!(task_state(&attention), ActionState::Waiting);
    assert_eq!(task_state(&TaskStatus::Succeeded), ActionState::Done);
    let failed = TaskStatus::Failed {
        message: "no model".into(),
    };
    assert_eq!(
        task_state(&failed),
        ActionState::Failed {
            reason: "no model".into()
        }
    );
    assert_eq!(task_state(&TaskStatus::Cancelled), ActionState::Stopped);
}

#[test]
fn a_panel_hears_its_runs_and_calls_live_or_ended_lately() {
    let root = tempfile::tempdir().unwrap();
    let actions = Actions::new(root.path());
    assert!(format!("{actions:?}").contains("panel-calls.json"));
    assert_eq!(actions.read(), Vec::new(), "no file");
    std::fs::create_dir_all(root.path().join(MARKER_DIR).join("local")).unwrap();
    std::fs::write(&actions.file, "not json").unwrap();
    assert_eq!(actions.read(), Vec::new(), "a broken file is none");
    actions.set_run(
        "sprites",
        "command/tests",
        3,
        "Tests",
        ActionState::Running,
        "",
    );
    actions.set_run(
        "other",
        "command/tests",
        4,
        "Tests",
        ActionState::Running,
        "",
    );
    assert_eq!(actions.run_of("sprites", "command/tests"), Some(3));
    assert_eq!(actions.run_of("sprites", "command/none"), None);
    let now = now_ms();
    *lock(&actions.calls) = Some(vec![
        call(1, ActionState::Done, now - 2 * RECENT_MS),
        call(2, ActionState::Running, now - 2 * RECENT_MS),
    ]);
    assert_eq!(
        actions.task_of("sprites", &frog()),
        Some(TaskId("task_2".into()))
    );
    let of = actions.of("sprites", now);
    assert_eq!(of.len(), 2, "{of:?}");
    assert_eq!(
        of[0].key.target,
        ActionTarget::Command("command/tests".into())
    );
    assert_eq!(of[1].state, ActionState::Running, "live however old");
    // The newest call of a key that ended long ago is not told.
    lock(&actions.calls).as_mut().unwrap()[1].state = ActionState::Done;
    assert_eq!(actions.of("sprites", now).len(), 1);
    assert_eq!(actions.task_of("sprites", &frog()), None, "not live");
    actions.set_run(
        "sprites",
        "command/tests",
        3,
        "Tests",
        ActionState::Done,
        "",
    );
    assert_eq!(actions.run_of("sprites", "command/tests"), None, "ended");
    // Task news changes only the call it is about, once.
    let mut record = task(
        2,
        TaskStatus::Failed {
            message: "x".into(),
        },
        &[],
    );
    assert_eq!(actions.task_changed(&record), Some("sprites".to_owned()));
    assert_eq!(actions.task_changed(&record), None, "unchanged");
    record.id = TaskId("task_9".into());
    assert_eq!(actions.task_changed(&record), None, "not a button's");
    assert_eq!(
        actions.of("sprites", now_ms())[1].state,
        ActionState::Failed { reason: "x".into() }
    );
}

/// What `run` of `command/build` on the build panel stands at.
fn build_state(actions: &Actions) -> Option<Action> {
    let key = ActionKey::command("command/build");
    actions
        .of("build", now_ms())
        .into_iter()
        .find(|action| action.key == key)
}

#[test]
fn a_run_that_ended_or_an_older_run_never_takes_a_button_back() {
    let root = tempfile::tempdir().unwrap();
    let actions = Actions::new(root.path());
    let set = |run, state| actions.set_run("build", "command/build", run, "Build", state, "");
    let printed = |run, text: &str| {
        let heard = Heard::Output(text.to_owned());
        actions.set_live("build", "command/build", run, heard);
    };
    set(2, ActionState::Running);
    printed(2, "two");
    // An older run's late hand-over leaves the newer one's.
    printed(1, "one");
    assert_eq!(build_state(&actions).unwrap().output, "two");
    // Its end, then its start saying it runs: it stays ended.
    set(2, ActionState::Done);
    set(2, ActionState::Running);
    let now = build_state(&actions).unwrap();
    assert_eq!(now.state, ActionState::Done);
    assert!(now.output.is_empty(), "what it printed is its record's");
    // An older run's state changes nothing either; a newer run's does.
    set(1, ActionState::Stopped);
    assert_eq!(build_state(&actions).unwrap().state, ActionState::Done);
    set(3, ActionState::Waiting);
    set(3, ActionState::Running);
    printed(3, "three");
    assert_eq!(build_state(&actions).unwrap().output, "three");
}

#[test]
fn lists_built_on_two_threads_reach_the_panel_in_the_order_they_were_built() {
    // Build's hand-overs and Run's end on two threads: the panel's last
    // list is always the one that stands now.
    let unit = Rig::new(Vec::new()).unit();
    let service = Arc::clone(&unit.service);
    for round in 0..3u64 {
        service.run_changed(
            "build",
            "command/build",
            round + 1,
            "Build",
            ActionState::Running,
        );
        service.run_changed(
            "build",
            "command/run",
            round + 1,
            "Run",
            ActionState::Running,
        );
        unit.link.drain();
        // Build's hand-over builds its list (Run still running), and waits.
        *lock(&service.panels.actions.stall) = std::time::Duration::from_millis(300);
        let printing = {
            let service = Arc::clone(&service);
            std::thread::spawn(move || {
                let heard = Heard::Output(format!("line {round}"));
                service.run_heard("build", "command/build", round + 1, heard);
            })
        };
        wait_until("the list built", &mut || {
            lock(&service.panels.actions.stall).is_zero()
        });
        // Meanwhile Run ends on this thread.
        service.run_ended(
            "build",
            "command/run",
            round + 1,
            "Run",
            ActionState::Done,
            "",
        );
        printing.join().unwrap();
        let last = unit
            .link
            .drain()
            .into_iter()
            .filter_map(|event| match event {
                Event::Panel(PanelEvent::Actions { panel, actions }) if panel == "build" => {
                    Some(actions)
                }
                _ => None,
            })
            .last()
            .unwrap();
        assert_eq!(
            last,
            service.panels.actions.of("build", now_ms()),
            "round {round}"
        );
    }
}

#[test]
fn calls_are_kept_bounded_and_told_once_per_change() {
    let unit = Rig::new(Vec::new()).unit();
    let service = &unit.service;
    // The first time a panel is told, even of nothing.
    service.emit_actions("sprites");
    assert_eq!(told(&unit, "sprites"), Vec::new());
    service.emit_actions("sprites");
    for n in 0..MAX_CALLS + 2 {
        let key = ActionKey::agent("artist", vec![format!("sprite/s{n}")], None);
        service.call_started("sprites", key, &TaskId(format!("task_{n}")), "artist");
    }
    let kept = service.panels.actions.read();
    assert_eq!(kept.len(), MAX_CALLS);
    assert_eq!(kept[0].task, "task_2", "the oldest go");
    let actions = told(&unit, "sprites");
    assert_eq!(actions.len(), 1, "one change, one telling");
    unit.link.drain();
    service.emit_actions("sprites");
    assert!(
        !unit
            .link
            .drain()
            .iter()
            .any(|event| matches!(event, Event::Panel(PanelEvent::Actions { .. }))),
        "nothing new is not told again"
    );
}

#[test]
fn a_restart_brings_back_each_call_as_its_task_now_stands() {
    let unit = Rig::new(Vec::new()).unit();
    let store = &unit.rig.store.inner;
    store
        .save_task(&task(1, TaskStatus::Succeeded, &[]))
        .unwrap();
    store
        .save_task(&task(2, TaskStatus::Running { stage: None }, &[]))
        .unwrap();
    let actions = &unit.service.panels.actions;
    let mut gone = call(3, ActionState::Running, 1);
    gone.key = ActionKey::agent("artist", vec!["sprite/beetle".into()], None);
    actions.write(&[
        call(1, ActionState::Running, 1),
        call(2, ActionState::Running, 1),
        gone,
        call(4, ActionState::Done, 1),
    ]);
    unit.service.load_calls();
    let read = actions.read();
    assert_eq!(read[0].state, ActionState::Done, "ended while closed");
    assert!(read[0].since_ms > 1, "told from now");
    assert_eq!(read[1].state, ActionState::Running);
    assert!(matches!(&read[2].state, ActionState::Failed { reason } if reason.contains("gone")));
    // The frog's newest call ended long ago, so only the beetle's shows.
    let told = told(&unit, "sprites");
    assert_eq!(told.len(), 1, "{told:?}");
    // Read once: a second load changes nothing.
    std::fs::remove_file(&actions.file).unwrap();
    unit.service.load_calls();
    assert_eq!(lock(&actions.calls).as_ref().unwrap().len(), 4);
    // Nothing changed: nothing is written.
    let quiet = Rig::new(Vec::new()).unit();
    quiet
        .service
        .panels
        .actions
        .write(&[call(4, ActionState::Done, 1)]);
    let before = std::fs::metadata(&quiet.service.panels.actions.file)
        .unwrap()
        .modified()
        .unwrap();
    quiet.service.load_calls();
    let after = std::fs::metadata(&quiet.service.panels.actions.file)
        .unwrap()
        .modified()
        .unwrap();
    assert_eq!(before, after);
}

#[test]
fn task_news_reaches_the_panel_of_the_call_it_is_about() {
    let unit = Rig::new(Vec::new()).unit();
    let service = &unit.service;
    // Before the host started, news has nowhere to go.
    *lock(&service.panels.actions.calls) = Some(vec![call(1, ActionState::Running, 1)]);
    let done = task(1, TaskStatus::Succeeded, &[]);
    service.actions_observe(&Event::TaskUpdated(Box::new(done.clone())));
    // Other news, and news of another task, is nothing to the buttons.
    service.actions_observe(&Event::Tasks(Vec::new()));
    service.actions_observe(&Event::TaskUpdated(Box::new(task(
        7,
        TaskStatus::Succeeded,
        &[],
    ))));
    service.start_panels();
    wait_until_loaded(&unit);
    *lock(&service.panels.actions.calls) = Some(vec![call(1, ActionState::Running, 1)]);
    service.emit(Event::TaskUpdated(Box::new(done)));
    let actions = told(&unit, "sprites");
    assert_eq!(actions[0].state, ActionState::Done);
    let kept = service.panels.actions.read();
    assert_eq!(kept[0].state, ActionState::Done, "kept on disk");
    service.stop_panels();
}

/// Wait until the host read its calls.
fn wait_until_loaded(unit: &Unit) {
    polywright_testkit::wait_until("the calls read", &mut || {
        lock(&unit.service.panels.actions.calls).is_some()
    });
}

#[test]
fn stop_stops_the_run_or_task_its_key_names() {
    let unit = Rig::new(Vec::new()).unit();
    let service = &unit.service;
    service.open_conversation();
    // Nothing going: nothing stops.
    service.stop_action("sprites", &ActionKey::command("command/tests"));
    service.stop_action("sprites", &frog());
    // A live call is stopped through its task.
    *lock(&service.panels.actions.calls) = Some(vec![call(1, ActionState::Running, 1)]);
    service.stop_action("sprites", &frog());
    wait_for(&unit, "the refusal", |event| match event {
        Event::Refused { .. } => Some(()),
        _ => None,
    });
}
