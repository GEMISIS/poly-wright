//! Where each of PolyWright's own calls is counted: its conversation, its
//! task, setting up; that the ledger is never lost or written over; and
//! that it is saved and told in order, holding no lock while it does.

use std::sync::{Arc, OnceLock, Weak};

use polywright_backend::tools::PROPOSE_PROJECT;
use polywright_backend::{ReasonerError, StopReason, TurnFailure};
use polywright_core::MARKER_DIR;
use polywright_core::conversation::{CreatorMode, MessageContent};
use polywright_core::creation::{CreationRecord, CreationStep};
use polywright_core::store::StateStore;
use polywright_core::task::{TaskResult, TaskStatus};
use polywright_core::{Command, Event};
use polywright_testkit::wait_until;

use super::*;
use crate::ledger::UNREADABLE;
use crate::tests::creator::{accept_proposal, creator_rig, proposal, start_creator};
use crate::tests::resume::{interview, task};
use crate::tests::support::{
    Gate, Harness, Rig, Step, billed, call, calls, one_call, outcome, reply,
};

/// The ledger's file in the project at `rig`.
fn file(rig: &Rig) -> std::path::PathBuf {
    rig.project.root.join(MARKER_DIR).join(CALLS_FILE)
}

/// What the ledger's file in `rig`'s project holds; empty when there is
/// none.
fn kept(rig: &Rig) -> CallLedger {
    std::fs::read(file(rig)).map_or(CallLedger::default(), |bytes| {
        serde_json::from_slice(&bytes).unwrap()
    })
}

/// Write `text` as the ledger's file in `rig`'s project.
fn keep(rig: &Rig, text: &str) {
    let path = file(rig);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

/// What a conversation's calls cost, the next time after the last wait the
/// UI is told so with `ready` holding of it.
fn told(h: &mut Harness, ready: &dyn Fn(&CallSpend) -> bool) -> CallSpend {
    match h.next(
        "the calls' cost",
        &|e| matches!(e, Event::CallSpent { spent, .. } if ready(spent)),
    ) {
        Event::CallSpent { spent, .. } => spent,
        other => unreachable!("{other:?}"),
    }
}

/// The last whole ledger among `events`.
fn last_ledger(events: &[Event]) -> Option<CallLedger> {
    events.iter().rev().find_map(|event| match event {
        Event::CallsSpent(ledger) => Some(ledger.clone()),
        _ => None,
    })
}

/// The last setup spend among `events`.
fn last_setup(events: &[Event]) -> Option<polywright_core::creation::SetupSpend> {
    events.iter().rev().find_map(|event| match event {
        Event::SetupSpent(spend) => Some(spend.clone()),
        _ => None,
    })
}

/// `calls` calls that cost `micros`, some unpriced when `unknown`.
fn spent(micros: u64, calls: u64, unknown: bool) -> CallSpend {
    CallSpend {
        priced_micros: micros,
        unpriced: unknown,
        calls,
    }
}

/// The interview's line on the ledger.
fn in_interview() -> CallFor {
    CallFor::Conversation(interview())
}

#[test]
fn every_turn_that_reached_a_provider_is_counted_on_its_conversation_and_kept() {
    let failed = TurnFailure {
        error: ReasonerError::Transport("dropped".to_string()),
        usage: one_call(Some(300)),
    };
    let stopped = Step {
        gate: Gate::Open,
        events: Vec::new(),
        outcome: outcome(Vec::new(), StopReason::Cancelled),
    };
    let mut h = Rig::new(vec![
        billed(reply("Hi"), one_call(Some(1_200))),
        // Failed after its request reached the provider: counted.
        Step {
            gate: Gate::Open,
            events: Vec::new(),
            outcome: Err(failed),
        },
        // Stopped mid-stream, nothing priced: counted, its cost unknown.
        billed(stopped, one_call(None)),
        // Never sent: no call.
        reply("Free"),
    ])
    .start();
    let id = h.open();
    // Opening says what the project's own calls cost so far: nothing.
    h.next(
        "the whole ledger",
        &|e| matches!(e, Event::CallsSpent(ledger) if *ledger == CallLedger::default()),
    );
    h.say(&id, "Hello");
    assert_eq!(told(&mut h, &|s| s.calls == 1), spent(1_200, 1, false));
    h.say(&id, "Once more");
    assert_eq!(told(&mut h, &|s| s.calls == 2), spent(1_500, 2, false));
    h.say(&id, "And again");
    assert_eq!(told(&mut h, &|s| s.calls == 3), spent(1_500, 3, true));
    h.say(&id, "Last");
    h.message(
        "the reply that cost nothing",
        &|content| matches!(content, MessageContent::Text { text } if text == "Free"),
    );
    h.sync();
    assert_eq!(
        h.count(&|e| matches!(e, Event::CallSpent { .. })),
        3,
        "a turn that sent nothing is no call"
    );
    let rig = h.stop();
    assert_eq!(kept(&rig).conversation(&id), spent(1_500, 3, true));
}

#[test]
fn a_reopened_project_reads_its_ledger_back() {
    let rig = Rig::new(Vec::new());
    let mut earlier = CallLedger::default();
    earlier.add(&in_interview(), spent(500, 1, false));
    keep(&rig, &serde_json::to_string(&earlier).unwrap());
    let unit = rig.unit();
    unit.service.say_ledger();
    assert_eq!(last_ledger(&unit.events()), Some(earlier.clone()));
    assert_eq!(unit.service.calls_of(&in_interview()).priced_micros, 500);
}

#[test]
fn a_missing_ledger_is_empty_and_an_unreadable_one_is_set_aside_never_written_over() {
    let unit = Rig::new(Vec::new()).unit();
    unit.service.say_ledger();
    let empty = last_ledger(&unit.events()).unwrap();
    assert_eq!(empty, CallLedger::default());
    assert!(!empty.lost, "no file is no spend");
    // A file that can't be read is kept aside, and the ledger knows what
    // it held is unknown, so every total says "at least".
    let rig = Rig::new(Vec::new());
    keep(&rig, "{ not a ledger");
    let unit = rig.unit();
    let aside = file(&unit.rig).with_extension(format!("json.{UNREADABLE}"));
    assert_eq!(std::fs::read_to_string(&aside).unwrap(), "{ not a ledger");
    assert!(kept(&unit.rig).lost, "kept for the next reopen");
    unit.service.turn_spent(&interview(), &one_call(Some(7)));
    let total = kept(&unit.rig).total();
    assert_eq!((total.priced_micros, total.unpriced), (7, true));
    assert_eq!(unit.service.calls_of(&in_interview()).priced_micros, 7);
}

#[test]
fn a_project_without_state_keeps_its_ledger_in_memory_until_it_has_some() {
    let unit = Rig::new(Vec::new()).without_state().unit();
    unit.service.turn_spent(&interview(), &one_call(Some(9)));
    assert_eq!(unit.service.calls_of(&in_interview()).priced_micros, 9);
    unit.service.save_ledger();
    assert!(!file(&unit.rig).exists(), "nothing written before state");
}

#[test]
fn calls_ending_together_all_count_and_the_last_save_holds_them_all() {
    let unit = Rig::new(Vec::new()).unit();
    let service = &unit.service;
    std::thread::scope(|scope| {
        for _ in 0..8 {
            scope.spawn(|| {
                for _ in 0..5 {
                    service.turn_spent(&interview(), &one_call(Some(10)));
                }
            });
        }
    });
    assert_eq!(service.calls_of(&in_interview()), spent(400, 40, false));
    assert_eq!(kept(&unit.rig).of(&in_interview()), spent(400, 40, false));
    // The UI is told each line in order: every figure, each once, rising.
    let told: Vec<u64> = unit
        .events()
        .iter()
        .filter_map(|e| match e {
            Event::CallSpent { spent, .. } => Some(spent.calls),
            _ => None,
        })
        .collect();
    assert_eq!(told, (1..=40).collect::<Vec<u64>>());
}

#[test]
fn an_observer_that_reads_the_ledger_from_inside_an_event_does_not_deadlock() {
    // The window is woken inside each event sent, on the sending thread:
    // this one reads the ledger as it is.
    let rig = Rig::new(Vec::new());
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();
    let service: Arc<OnceLock<Weak<Service>>> = Arc::default();
    let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
    let (observer, saw) = (Arc::clone(&service), Arc::clone(&seen));
    let wake = Arc::new(move || {
        if let Some(service) = observer.get().and_then(Weak::upgrade) {
            let now = service.calls_of(&in_interview()).calls;
            saw.lock().unwrap().push(now);
        }
    });
    let (_link, endpoint) = polywright_core::channel(wake);
    let (_commands, events) = endpoint.split();
    let running = Service::new(rig.parts(), runtime.handle().clone(), events);
    service.set(Arc::downgrade(&running)).unwrap();
    running.turn_spent(&interview(), &one_call(Some(10)));
    running.say_ledger();
    assert_eq!(*seen.lock().unwrap(), [1, 1]);
}

#[test]
fn a_bug_in_an_observer_does_not_stop_the_ledger_being_told() {
    let rig = Rig::new(Vec::new());
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();
    let woken = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let count = Arc::clone(&woken);
    let wake = Arc::new(move || {
        // The first wake is a bug.
        let first = count.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0;
        assert!(!first, "a bug in an observer");
    });
    let (link, endpoint) = polywright_core::channel(wake);
    let (_commands, events) = endpoint.split();
    let running = Service::new(rig.parts(), runtime.handle().clone(), events);
    let unwound = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        running.turn_spent(&interview(), &one_call(Some(10)));
    }));
    assert!(unwound.is_err());
    // The next call drains, its news and the one the bug cut short.
    running.turn_spent(&interview(), &one_call(Some(10)));
    let told: Vec<u64> = link
        .drain()
        .iter()
        .filter_map(|e| match e {
            Event::CallSpent { spent, .. } => Some(spent.calls),
            _ => None,
        })
        .collect();
    assert_eq!(told, [1, 2]);
    assert_eq!(kept(&rig).of(&in_interview()).calls, 2);
}

#[test]
fn a_task_s_calls_land_on_the_ledger_and_never_write_its_record() {
    let unit = Rig::new(Vec::new()).unit();
    // A task that ended: its record, as its end wrote it, stays as it is.
    let mut ended = task("t", "panel_designer", TaskStatus::Succeeded, None);
    ended.result = Some(TaskResult {
        cost_micros: Some(3_000_000),
        ..TaskResult::default()
    });
    unit.rig.store.inner.save_task(&ended).unwrap();
    unit.service
        .task_call_spent(&ended.id, &one_call(Some(20_000)));
    unit.service.task_call_spent(&ended.id, &one_call(None));
    assert_eq!(unit.rig.store.inner.load_tasks().unwrap(), [ended.clone()]);
    let looks = CallFor::Task(ended.id.clone());
    assert_eq!(unit.service.calls_of(&looks), spent(20_000, 2, true));
    let (run, calls) = unit.service.task_costs(&ended);
    let cost = run.and(calls.spend());
    assert_eq!((cost.priced_micros, cost.unpriced), (3_020_000, true));
    // A task PolyWright doesn't know still counts, under its id.
    let gone = TaskId("gone".to_string());
    unit.service.task_call_spent(&gone, &one_call(Some(5)));
    assert_eq!(unit.service.calls_of(&CallFor::Task(gone)).priced_micros, 5);
    // No call reached a provider: nothing is told or kept.
    unit.events();
    unit.service.task_call_spent(&ended.id, &Usage::default());
    assert!(unit.events().is_empty());
    assert_eq!(kept(&unit.rig).tasks_total(), spent(20_005, 3, true));
}

/// A setup task `s`, its run launched, ended with `result`.
fn scaffolder(result: Option<TaskResult>) -> polywright_core::task::TaskRecord {
    let mut ended = task("s", "scaffolder", TaskStatus::Succeeded, Some("run-s"));
    ended.result = result;
    ended
}

/// A unit setting up a project whose scaffold task `s` runs.
fn setting_up() -> (crate::tests::support::Unit, TaskId) {
    let unit = Rig::new(Vec::new()).unit();
    let mut record = CreationRecord::started(CreatorMode::NewProject, "Todo", &interview(), "p");
    let scaffold = TaskId("s".to_string());
    record.task_started(&scaffold, CreationStep::Scaffold);
    unit.service.begin_record(record);
    (unit, scaffold)
}

#[test]
fn the_setup_conversation_s_calls_count_toward_setting_up() {
    let unit = Rig::new(Vec::new()).unit();
    // Nothing recorded: a turn reaches the ledger only.
    unit.service.turn_spent(&interview(), &one_call(Some(1)));
    assert_eq!(last_setup(&unit.events()), None);
    let (unit, _) = setting_up();
    unit.service.turn_spent(&interview(), &one_call(Some(100)));
    let spend = last_setup(&unit.events()).unwrap();
    assert_eq!(spend.turns, spent(100, 1, false));
    // Another conversation's turn is not setting up's.
    let other = ConversationId("conv_other".to_string());
    unit.service.turn_spent(&other, &one_call(Some(9)));
    assert_eq!(last_setup(&unit.events()), None);
    let saved = unit.rig.store.inner.load_creation().unwrap().unwrap();
    let held = unit.service.with_record(|record| record.turns).unwrap();
    assert_eq!(saved.turns, held);
}

#[test]
fn a_late_look_adds_to_its_step_and_never_loses_the_run_s_cost() {
    let (unit, scaffold) = setting_up();
    // A look made while the task ran counts as its step's cost is taken.
    unit.service.task_call_spent(&scaffold, &one_call(None));
    assert_eq!(last_setup(&unit.events()), None, "the task still runs");
    let ended = scaffolder(Some(TaskResult {
        cost_micros: Some(3_000_000),
        ..TaskResult::default()
    }));
    unit.service.setup_task_spent(&ended);
    let spend = last_setup(&unit.events()).unwrap();
    let step = spend.step(CreationStep::Scaffold).unwrap();
    // An unpriced look never erases the run's known $3.00.
    assert_eq!((step.micros, step.unknown), (3_000_000, true));
    // A look that ended after its task did adds to the step. The task's
    // record was never saved where it could be read again: the run's cost
    // the step holds stays.
    assert!(unit.rig.store.inner.load_tasks().unwrap().is_empty());
    unit.service
        .task_call_spent(&scaffold, &one_call(Some(20_000)));
    let spend = last_setup(&unit.events()).unwrap();
    let step = spend.step(CreationStep::Scaffold).unwrap();
    assert_eq!((step.micros, step.unknown), (3_020_000, true));
    assert_eq!(spend.said(true).as_deref(), Some("Setup: at least $3.02"));
    // A saved task that is not setting up's leaves its sums alone.
    let other = task("o", "coder", TaskStatus::Succeeded, None);
    unit.rig.store.inner.save_task(&other).unwrap();
    unit.service.task_call_spent(&other.id, &one_call(Some(3)));
    assert_eq!(last_setup(&unit.events()), None);
}

#[test]
fn a_launched_run_with_no_cost_said_is_unknown_and_its_priced_look_a_floor() {
    let (unit, scaffold) = setting_up();
    unit.service
        .task_call_spent(&scaffold, &one_call(Some(20_000)));
    // Stopped or failed: its run was launched and said nothing of its cost.
    unit.service.setup_task_spent(&scaffolder(None));
    let spend = last_setup(&unit.events()).unwrap();
    let step = spend.step(CreationStep::Scaffold).unwrap();
    assert_eq!((step.micros, step.unknown), (20_000, true));
    assert_eq!(
        spend.said(true).as_deref(),
        Some("Setup: at least $0.02"),
        "never an exact $0.02"
    );
    // One that never launched a run cost nothing, and nothing unknown.
    let (unit, _) = setting_up();
    let mut never = scaffolder(None);
    never.run_id = None;
    unit.service.setup_task_spent(&never);
    let spend = last_setup(&unit.events()).unwrap();
    let step = spend.step(CreationStep::Scaffold).unwrap();
    assert_eq!((step.micros, step.unknown), (0, false));
}

#[test]
fn a_task_gone_while_away_is_ended_unknown_with_its_calls_kept() {
    let (unit, scaffold) = setting_up();
    unit.service
        .task_call_spent(&scaffold, &one_call(Some(20_000)));
    let mut record = unit.service.creation_record().unwrap();
    assert!(unit.service.spent_while_away(&mut record));
    let step = record.spend();
    let step = step.step(CreationStep::Scaffold).unwrap();
    assert_eq!((step.micros, step.unknown), (20_000, true));
}

#[test]
fn the_interview_s_calls_are_setting_up_s_once_the_proposal_is_accepted() {
    let mut h = creator_rig(vec![billed(
        calls(vec![call("p", PROPOSE_PROJECT, proposal())]),
        one_call(Some(2_000)),
    )])
    .start();
    let creator = start_creator(&mut h, CreatorMode::NewProject);
    h.say(&creator, "A todo app");
    accept_proposal(&mut h, &creator);
    let store = Arc::clone(&h.rig.store);
    wait_until("the record of setting up", &mut || {
        let record = store.inner.load_creation().ok().flatten();
        record.is_some_and(|record| record.turns.calls == 1)
    });
    let record = store.inner.load_creation().unwrap().unwrap();
    assert_eq!(record.turns, spent(2_000, 1, false));
    // Taken before the project had state, and kept once it did.
    let path = file(&h.rig);
    wait_until("the ledger to be kept", &mut || path.exists());
    h.send(Command::LoadWorkspace);
    let rig = h.stop();
    let interview = CallFor::Conversation(creator);
    assert_eq!(kept(&rig).of(&interview), spent(2_000, 1, false));
}
