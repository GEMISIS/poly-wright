//! Built-in agents as installed Leviath blueprints: installed when missing,
//! asked about before anything is replaced (once for every task of the
//! agent), and started by name when the run's graph is exactly the
//! blueprint's.

use polywright_backend::fake::{FakeBackendCall, FakeTaskScript};
use polywright_backend::tools::DISPATCH_SPECIALIST;
use polywright_backend::{BackendError, BlueprintRef, ShippedBlueprint, VERSION};
use polywright_core::blueprints::{self, InstalledAgent, KeptAgent, StageSummary};
use polywright_core::settings::{SettingsStore, UserSettings};
use polywright_core::setup::BackendStatus;
use polywright_core::store::StateStore;
use polywright_core::task::TaskRecord;
use polywright_core::{Command, Event, Subject, TaskAnswer, TaskId, TaskStatus};

use super::support::*;
use crate::agent_blueprints::why;

pub(crate) const CODER: &str = "polywright-coder";
pub(crate) const INVESTIGATOR: &str = "polywright-investigator";

pub(crate) fn ready() -> BackendStatus {
    BackendStatus::Ready {
        version: "lev 1.0".to_string(),
    }
}

/// A rig on a backend that keeps blueprints, whose Project Agent dispatches
/// each of `specialists` in one turn, then once more each turn after for
/// every further list in `more`.
pub(crate) fn dispatching_each(lists: &[&[&str]], scripts: Vec<FakeTaskScript>) -> Rig {
    let mut steps = Vec::new();
    for (turn, specialists) in lists.iter().enumerate() {
        let calls_made = specialists
            .iter()
            .enumerate()
            .map(|(n, specialist)| {
                let id = format!("d{turn}-{n}");
                call(&id, DISPATCH_SPECIALIST, dispatch_args(specialist))
            })
            .collect();
        steps.push(calls(calls_made));
        steps.push(reply("Started it."));
    }
    let rig = Rig::with(steps, scripts, ready());
    rig.backend.inner.keep_blueprints();
    rig
}

/// A rig dispatching the coder once.
pub(crate) fn dispatching(scripts: Vec<FakeTaskScript>) -> Rig {
    dispatching_each(&[&["coder"]], scripts)
}

/// The built-in `id` as this build ships it, from `rig`'s catalog.
pub(crate) fn shipped(rig: &Rig, id: &str) -> ShippedBlueprint {
    rig.catalog.shipped(id, VERSION).expect("it ships")
}

/// `settings` recording that PolyWright installed `manifest` as `name`,
/// whose graph was `graph`.
pub(crate) fn recorded(
    mut settings: UserSettings,
    name: &str,
    manifest: &str,
    graph: &str,
    stages: Vec<StageSummary>,
) -> UserSettings {
    settings.installed_agents.insert(
        name.to_string(),
        InstalledAgent {
            digest: blueprints::digest(manifest),
            graph: graph.to_string(),
            version: "0.0.1".to_string(),
            stages,
        },
    );
    settings
}

/// The coder installed from "old manifest" by an earlier PolyWright whose
/// graph was another: an outdated copy.
fn outdated_coder(rig: Rig) -> (Rig, String) {
    let old = rig.backend.inner.seed_blueprint(CODER, "old manifest");
    let settings = recorded(
        UserSettings::default(),
        CODER,
        "old manifest",
        "old",
        Vec::new(),
    );
    (rig.settings(settings), old.digest)
}

/// Dispatch, and return the harness and the tasks once all started.
pub(crate) fn started_all(rig: Rig, count: usize) -> (Harness, Vec<TaskId>) {
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Do it");
    let tasks = (0..count).map(|_| h.task_started()).collect();
    (h, tasks)
}

/// Dispatch once, and return the harness and the task.
pub(crate) fn started(rig: Rig) -> (Harness, TaskId) {
    let (h, mut tasks) = started_all(rig, 1);
    (h, tasks.remove(0))
}

/// The next question about the blueprint `name`, on whichever task asks
/// it: the task, its prompt and the answers it offers.
pub(crate) fn question_about(h: &mut Harness, name: &str) -> (TaskId, String, Vec<String>) {
    let id = blueprints::question_id(name);
    let event = h.next(
        "the question about the installed agent",
        &|e| matches!(e, Event::TaskNeedsInput { interaction, .. } if *interaction == id),
    );
    match event {
        Event::TaskNeedsInput {
            task,
            prompt,
            options,
            ..
        } => (task, prompt, options.into_iter().map(|o| o.label).collect()),
        other => unreachable!("{other:?}"),
    }
}

/// The `nth` question (from 1) about the blueprint `name` since the
/// harness started, on whichever task asked it.
pub(crate) fn nth_question(
    h: &mut Harness,
    name: &str,
    nth: usize,
) -> (TaskId, String, Vec<String>) {
    let id = blueprints::question_id(name);
    let asked =
        |e: &Event| matches!(e, Event::TaskNeedsInput { interaction, .. } if *interaction == id);
    h.until("the question about the installed agent", &|seen| {
        seen.iter().filter(|e| asked(e)).count() >= nth
    });
    let seen = h.all();
    match seen.into_iter().filter(|e| asked(e)).nth(nth - 1) {
        Some(Event::TaskNeedsInput {
            task,
            prompt,
            options,
            ..
        }) => (task, prompt, options.into_iter().map(|o| o.label).collect()),
        other => unreachable!("{other:?}"),
    }
}

/// The next question about the coder.
fn asked(h: &mut Harness) -> (TaskId, String, Vec<String>) {
    question_about(h, CODER)
}

pub(crate) fn answer(h: &Harness, task: &TaskId, name: &str, answer: TaskAnswer) {
    h.send(Command::AnswerTask {
        task: task.clone(),
        interaction: blueprints::question_id(name),
        answer,
    });
}

/// The saved record of `task`, once `ready` holds for it.
pub(crate) fn record_when(
    h: &mut Harness,
    task: &TaskId,
    ready: &dyn Fn(&TaskRecord) -> bool,
) -> TaskRecord {
    let task = task.clone();
    h.until("the task's record", &|seen| {
        seen.iter()
            .any(|e| matches!(e, Event::TaskUpdated(r) if r.id == task && ready(r)))
    });
    let tasks = h.rig.store.inner.load_tasks().unwrap();
    tasks.into_iter().find(|r| r.id == task).expect("saved")
}

pub(crate) fn blueprint_writes(h: &Harness) -> Vec<FakeBackendCall> {
    h.rig
        .backend
        .calls()
        .into_iter()
        .filter(|call| {
            matches!(
                call,
                FakeBackendCall::InstallBlueprint { .. } | FakeBackendCall::UpdateBlueprint { .. }
            )
        })
        .collect()
}

/// The saved record of `task`, once it says it waits behind the open
/// question about the coder.
fn waiting_behind(h: &mut Harness, task: &TaskId) -> TaskRecord {
    record_when(h, task, &|r| {
        r.status
            == TaskStatus::NeedsAttention {
                reason: blueprints::waiting_words("coder"),
            }
    })
}

fn reads(h: &Harness) -> usize {
    let calls = h.rig.backend.calls().into_iter();
    calls
        .filter(|call| matches!(call, FakeBackendCall::Blueprints(_)))
        .count()
}

pub(crate) fn settings(h: &Harness) -> UserSettings {
    h.rig.settings.inner.load().unwrap()
}

pub(crate) fn by_name(name: &str, digest: &str) -> Option<BlueprintRef> {
    Some(BlueprintRef {
        name: name.to_string(),
        digest: digest.to_string(),
    })
}

fn notice_with(h: &mut Harness, words: &str) -> String {
    let event = h.next(
        words,
        &|e| matches!(e, Event::Notice { text, .. } if text.contains(words)),
    );
    format!("{event:?}")
}

fn questions(h: &mut Harness) -> usize {
    h.count(&|e| matches!(e, Event::TaskNeedsInput { .. }))
}

#[test]
fn a_missing_built_in_is_installed_and_started_by_name() {
    let rig = dispatching(Vec::new());
    let shipped = shipped(&rig, "coder");
    let (mut h, task) = started(rig);
    let request = h.rig.backend.started_task(&task);
    assert_eq!(request.blueprint, by_name(CODER, &shipped.digest));
    // The graph it runs is still on the request, for its inputs.
    assert_eq!(request.graph, shipped.graph);
    assert_eq!(
        blueprint_writes(&h),
        [FakeBackendCall::InstallBlueprint {
            name: CODER.to_string(),
            manifest: shipped.manifest.clone(),
        }]
    );
    // Only its own blueprint is looked up.
    assert!(
        h.rig
            .backend
            .calls()
            .contains(&FakeBackendCall::Blueprints(vec![CODER.to_string()]))
    );
    let kept = &settings(&h).installed_agents[CODER];
    assert_eq!(kept.digest, shipped.digest);
    assert_eq!(kept.graph, shipped.graph_digest);
    assert_eq!(kept.version, VERSION);
    let record = record_when(&mut h, &task, &|r| r.runs_as.is_some());
    assert_eq!(
        record.runs_as,
        Some(blueprints::by_name_words(CODER, &shipped.digest))
    );
    assert_eq!(questions(&mut h), 0, "installing replaces nothing");
    h.stop();
}

#[test]
fn a_current_built_in_runs_as_installed_and_is_recorded_once() {
    let rig = dispatching(Vec::new());
    let shipped = shipped(&rig, "coder");
    rig.backend.inner.seed_blueprint(CODER, &shipped.manifest);
    // Installed by an earlier PolyWright whose record was lost.
    let (h, task) = started(rig);
    let request = h.rig.backend.started_task(&task);
    assert_eq!(request.blueprint, by_name(CODER, &shipped.digest));
    assert!(blueprint_writes(&h).is_empty());
    assert_eq!(settings(&h).installed_agents[CODER].digest, shipped.digest);
    h.stop();
}

#[test]
fn a_new_version_of_the_same_graph_never_asks_and_never_replaces() {
    // Installed by another PolyWright build, of this very graph: a release
    // and a development build take no turns replacing each other's copy.
    let rig = dispatching_each(&[&["coder"], &["coder"]], Vec::new());
    let shipped = shipped(&rig, "coder");
    let theirs = rig
        .backend
        .inner
        .seed_blueprint(CODER, "the 0.0.1 manifest");
    let settings_then = recorded(
        UserSettings::default(),
        CODER,
        "the 0.0.1 manifest",
        &shipped.graph_digest,
        Vec::new(),
    );
    let rig = rig.settings(settings_then.clone());
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Do it");
    let first = h.task_started();
    h.say(&conversation, "Again");
    let again = h.task_started();
    for task in [first, again] {
        let request = h.rig.backend.started_task(&task);
        assert_eq!(request.blueprint, by_name(CODER, &theirs.digest));
    }
    assert_eq!(questions(&mut h), 0);
    assert!(blueprint_writes(&h).is_empty());
    assert_eq!(settings(&h), settings_then, "nothing recorded either");
    h.stop();
}

#[test]
fn an_outdated_built_in_is_updated_once_the_user_says_so() {
    let rig = dispatching(Vec::new());
    let shipped = shipped(&rig, "coder");
    let old = rig.backend.inner.seed_blueprint(CODER, "old manifest");
    let stages = vec![StageSummary {
        name: "coder".to_string(),
        models: vec!["older-model".to_string()],
        effort: None,
        prompts: String::new(),
    }];
    let rig = rig.settings(recorded(
        UserSettings::default(),
        CODER,
        "old manifest",
        "old",
        stages,
    ));
    let (mut h, task) = started(rig);
    let (asker, prompt, options) = asked(&mut h);
    assert_eq!(asker, task);
    assert!(
        prompt.starts_with("PolyWright has a newer version of the coder agent."),
        "{prompt}"
    );
    assert!(
        prompt.contains(&format!("Version 0.0.1 → {VERSION}.")),
        "{prompt}"
    );
    assert!(prompt.contains("Stage removed: coder."), "{prompt}");
    assert!(prompt.contains("Approve chooses \"Update\""), "{prompt}");
    assert_eq!(options, ["Update", "Keep the installed one"]);
    let waiting = record_when(&mut h, &task, &|r| {
        matches!(r.status, TaskStatus::NeedsAttention { .. })
    });
    assert!(waiting.run_id.is_none());
    assert!(
        h.rig.backend.started().is_empty(),
        "it waits for the answer"
    );
    // Answered as soon as it is seen: the question is there to answer.
    answer(
        &h,
        &task,
        CODER,
        TaskAnswer::Choose {
            option: "Update".to_string(),
        },
    );
    let request = h.rig.backend.started_task(&task);
    assert_eq!(request.blueprint, by_name(CODER, &shipped.digest));
    assert_eq!(
        blueprint_writes(&h),
        [FakeBackendCall::UpdateBlueprint {
            name: CODER.to_string(),
            digest: old.digest,
            manifest: shipped.manifest.clone(),
        }]
    );
    let now = &settings(&h).installed_agents[CODER];
    assert_eq!(now.digest, shipped.digest);
    assert_eq!(now.graph, shipped.graph_digest);
    h.sync();
    assert_eq!(h.count(&|e| matches!(e, Event::Refused { .. })), 0);
    h.stop();
}

#[test]
fn a_kept_copy_runs_and_is_not_asked_about_again() {
    let rig = dispatching_each(&[&["coder"], &["coder"]], Vec::new());
    let shipped = shipped(&rig, "coder");
    let (rig, old) = outdated_coder(rig);
    let rig = rig.settings(recorded(
        UserSettings::default(),
        CODER,
        "old manifest",
        "old",
        shipped.stages.clone(),
    ));
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Do it");
    let task = h.task_started();
    let (_, prompt, _) = asked(&mut h);
    assert!(
        prompt.contains("No stage’s models, effort or prompts changed."),
        "{prompt}"
    );
    // In the terminal: `/approve keep`.
    answer(
        &h,
        &task,
        CODER,
        TaskAnswer::Allow {
            note: Some("keep".to_string()),
        },
    );
    let request = h.rig.backend.started_task(&task);
    assert_eq!(request.blueprint, by_name(CODER, &old));
    assert_eq!(
        settings(&h).kept_agents[CODER],
        KeptAgent {
            installed: old.clone(),
            shipped: shipped.graph_digest.clone(),
        }
    );
    h.until("the first turn to finish", &|seen| {
        seen.iter().any(|e| matches!(e, Event::TurnFinished { .. }))
    });
    h.say(&conversation, "Again");
    let again = h.task_started();
    let request = h.rig.backend.started_task(&again);
    assert_eq!(request.blueprint, by_name(CODER, &old));
    assert_eq!(questions(&mut h), 1, "asked once");
    assert!(blueprint_writes(&h).is_empty());
    h.stop();
}

#[test]
fn tasks_of_one_agent_started_together_take_one_answer() {
    let rig = dispatching_each(&[&["coder", "coder", "coder"]], Vec::new());
    let shipped = shipped(&rig, "coder");
    let (rig, _) = outdated_coder(rig);
    let (mut h, tasks) = started_all(rig, 3);
    let (asker, _, _) = nth_question(&mut h, CODER, 1);
    // The others say why they wait, and hold no question of their own.
    for task in tasks.iter().filter(|task| **task != asker) {
        let waiting = waiting_behind(&mut h, task);
        assert!(waiting.run_id.is_none());
    }
    answer(&h, &asker, CODER, TaskAnswer::Allow { note: None });
    let started = h.rig.backend.wait_started(3);
    for request in &started {
        assert_eq!(request.blueprint, by_name(CODER, &shipped.digest));
    }
    assert_eq!(questions(&mut h), 1);
    assert_eq!(blueprint_writes(&h).len(), 1);
    h.stop();
}

#[test]
fn denying_the_question_hands_it_to_the_next_task_of_the_agent() {
    let rig = dispatching_each(&[&["coder", "coder"]], Vec::new());
    let shipped = shipped(&rig, "coder");
    let (rig, _) = outdated_coder(rig);
    let (mut h, tasks) = started_all(rig, 2);
    let (first, prompt, _) = nth_question(&mut h, CODER, 1);
    // The other waits behind the question before the first is denied. A
    // deny that got in first ended the session with nobody behind it, and
    // the other then read the agent and asked a question of its own with
    // the same prompt: the test passed without the hand-over (issue #248).
    let other = tasks.iter().find(|task| **task != first).unwrap().clone();
    waiting_behind(&mut h, &other);
    let read = reads(&h);
    answer(&h, &first, CODER, TaskAnswer::Deny { note: None });
    let ended = record_when(&mut h, &first, &|r| r.status.is_terminal());
    assert_eq!(ended.status, TaskStatus::Cancelled);
    notice_with(&mut h, "didn't start");
    let (second, again, _) = nth_question(&mut h, CODER, 2);
    assert_eq!(second, other);
    assert_eq!(again, prompt, "the same question");
    // Handed over, not asked afresh: a task that works the copy out again
    // reads the agent first, and its question would read the same.
    assert_eq!(reads(&h), read, "the open question was handed over");
    answer(
        &h,
        &second,
        CODER,
        TaskAnswer::option(blueprints::REPLACE_ID),
    );
    let request = h.rig.backend.started_task(&second);
    assert_eq!(request.blueprint, by_name(CODER, &shipped.digest));
    assert_eq!(h.rig.backend.started().len(), 1, "the denied one never ran");
    assert_eq!(blueprint_writes(&h).len(), 1);
    h.stop();
}

#[test]
fn stopping_a_task_queued_behind_the_question_ends_it_there() {
    let rig = dispatching_each(&[&["coder", "coder"]], Vec::new());
    let (rig, _) = outdated_coder(rig);
    let (mut h, tasks) = started_all(rig, 2);
    let (asker, _, _) = nth_question(&mut h, CODER, 1);
    let waiter = tasks.iter().find(|task| **task != asker).unwrap().clone();
    waiting_behind(&mut h, &waiter);
    h.send(Command::StopTask(waiter.clone()));
    let ended = record_when(&mut h, &waiter, &|r| r.status.is_terminal());
    assert_eq!(ended.status, TaskStatus::Cancelled);
    answer(&h, &asker, CODER, TaskAnswer::Allow { note: None });
    h.rig.backend.started_task(&asker);
    h.sync();
    assert_eq!(
        h.rig.backend.started().len(),
        1,
        "the stopped one never ran"
    );
    assert!(
        !h.rig
            .backend
            .calls()
            .contains(&FakeBackendCall::Cancel(waiter)),
        "nothing ran to cancel"
    );
    h.stop();
}

#[test]
fn stopping_the_asking_task_cancels_it_and_its_question() {
    let rig = dispatching(Vec::new());
    let (rig, _) = outdated_coder(rig);
    let (mut h, task) = started(rig);
    asked(&mut h);
    h.send(Command::StopTask(task.clone()));
    let ended = record_when(&mut h, &task, &|r| r.status.is_terminal());
    assert_eq!(ended.status, TaskStatus::Cancelled);
    assert!(h.rig.backend.started().is_empty());
    // The question is gone with it.
    answer(&h, &task, CODER, TaskAnswer::Allow { note: None });
    let refused = h.refused(&Subject::Task(task));
    assert_eq!(refused, crate::tasks::NOT_RUNNING);
    h.stop();
}

#[test]
fn stopping_a_task_while_its_agent_is_read_ends_it_unstarted() {
    let rig = dispatching(Vec::new());
    rig.backend.fail.set("gate_blueprints");
    let (mut h, task) = started(rig);
    let backend = h.rig.backend.clone();
    polywright_testkit::wait_until("the agent to be read", &mut || {
        backend
            .calls()
            .iter()
            .any(|call| matches!(call, FakeBackendCall::Blueprints(_)))
    });
    h.send(Command::StopTask(task.clone()));
    h.sync();
    h.rig.backend.probes.add_permits(1);
    let ended = record_when(&mut h, &task, &|r| r.status.is_terminal());
    assert_eq!(ended.status, TaskStatus::Cancelled);
    assert!(h.rig.backend.started().is_empty());
    // Nothing was sent: it is known to have cost nothing.
    assert!(ended.never_launched);
    assert_eq!(ended.run_spend(), polywright_core::agents::Spend::default());
    assert!(blueprint_writes(&h).is_empty(), "nothing installed for it");
    h.stop();
}

#[test]
fn an_answer_the_question_does_not_offer_is_refused_and_asked_again() {
    let rig = dispatching(Vec::new());
    let shipped = shipped(&rig, "coder");
    rig.backend.inner.seed_blueprint(CODER, "someone else's");
    let (mut h, task) = started(rig);
    asked(&mut h);
    answer(
        &h,
        &task,
        CODER,
        TaskAnswer::Choose {
            option: "Something else".to_string(),
        },
    );
    let refused = h.refused(&Subject::Task(task.clone()));
    assert!(
        refused.contains("isn’t one this question offers"),
        "{refused}"
    );
    let (again, _, options) = asked(&mut h);
    assert_eq!(again, task);
    assert_eq!(options, ["Replace", "Keep mine"]);
    // `/approve kep`: words that name no answer never replace the copy.
    answer(
        &h,
        &task,
        CODER,
        TaskAnswer::Allow {
            note: Some("kep".to_string()),
        },
    );
    let refused = h.refused(&Subject::Task(task.clone()));
    assert!(
        refused.contains("Say /approve replace, /approve keep, or /deny to cancel."),
        "{refused}"
    );
    let (again, _, _) = asked(&mut h);
    assert_eq!(again, task);
    assert!(blueprint_writes(&h).is_empty());
    // A note that starts with an answer's word is that answer.
    answer(
        &h,
        &task,
        CODER,
        TaskAnswer::Allow {
            note: Some("replace, looks good".to_string()),
        },
    );
    let request = h.rig.backend.started_task(&task);
    assert_eq!(request.blueprint, by_name(CODER, &shipped.digest));
    h.until("the note on the task's activity", &|seen| {
        seen.iter().any(|e| {
            matches!(e, Event::ActivityUpdated { detail, .. } if detail == "You said: replace, looks good")
        })
    });
    h.stop();
}

#[test]
fn a_copy_changed_outside_polywright_is_never_replaced_when_the_task_is_denied() {
    let rig = dispatching(Vec::new());
    rig.backend.inner.seed_blueprint(CODER, "edited in Leviath");
    let settings_then = recorded(
        UserSettings::default(),
        CODER,
        "what PolyWright installed",
        "old",
        Vec::new(),
    );
    let (mut h, task) = started(rig.settings(settings_then));
    let (_, prompt, options) = asked(&mut h);
    assert!(
        prompt.starts_with("The coder agent in Leviath was changed outside PolyWright."),
        "{prompt}"
    );
    assert!(!prompt.contains("Version"), "{prompt}");
    assert_eq!(options, ["Replace", "Keep mine"]);
    answer(&h, &task, CODER, TaskAnswer::Deny { note: None });
    let ended = record_when(&mut h, &task, &|r| r.status.is_terminal());
    assert_eq!(ended.status, TaskStatus::Cancelled);
    let said = notice_with(&mut h, "didn't start");
    assert!(said.contains("coder agent in Leviath"), "{said}");
    assert!(h.rig.backend.started().is_empty());
    assert!(blueprint_writes(&h).is_empty());
    h.stop();
}

#[test]
fn a_foreign_copy_is_replaced_at_the_revision_seen() {
    let rig = dispatching(Vec::new());
    let shipped = shipped(&rig, "coder");
    let theirs = rig.backend.inner.seed_blueprint(CODER, "someone else's");
    let (mut h, task) = started(rig);
    let (_, prompt, _) = asked(&mut h);
    assert!(prompt.contains("changed outside PolyWright"), "{prompt}");
    answer(&h, &task, CODER, TaskAnswer::option(blueprints::REPLACE_ID));
    let request = h.rig.backend.started_task(&task);
    assert_eq!(request.blueprint, by_name(CODER, &shipped.digest));
    assert_eq!(
        blueprint_writes(&h),
        [FakeBackendCall::UpdateBlueprint {
            name: CODER.to_string(),
            digest: theirs.digest,
            manifest: shipped.manifest,
        }]
    );
    h.stop();
}

#[test]
fn one_answer_updates_every_outdated_agent() {
    let rig = dispatching_each(&[&["coder", "investigator"]], Vec::new());
    let coder = shipped(&rig, "coder");
    let investigator = shipped(&rig, "investigator");
    let (rig, old_coder) = outdated_coder(rig);
    let old_investigator = rig
        .backend
        .inner
        .seed_blueprint(INVESTIGATOR, "old investigator");
    let settings_then = recorded(
        settings_of(&rig),
        INVESTIGATOR,
        "old investigator",
        "old",
        Vec::new(),
    );
    let (mut h, tasks) = started_all(rig.settings(settings_then), 2);
    // Each agent asks once, on its own task.
    let (coder_task, _, options) = nth_question(&mut h, CODER, 1);
    assert_eq!(
        options,
        ["Update", "Update all 2 agents", "Keep the installed one"]
    );
    let (investigator_task, _, _) = nth_question(&mut h, INVESTIGATOR, 1);
    assert_ne!(coder_task, investigator_task);
    answer(
        &h,
        &coder_task,
        CODER,
        TaskAnswer::Choose {
            option: "Update all 2 agents".to_string(),
        },
    );
    let started = h.rig.backend.wait_started(2);
    let names: Vec<Option<BlueprintRef>> = tasks
        .iter()
        .map(|task| {
            let request = started.iter().find(|r| r.task == *task).unwrap();
            request.blueprint.clone()
        })
        .collect();
    assert!(names.contains(&by_name(CODER, &coder.digest)));
    assert!(names.contains(&by_name(INVESTIGATOR, &investigator.digest)));
    let writes = blueprint_writes(&h);
    assert_eq!(writes.len(), 2, "{writes:?}");
    assert!(writes.contains(&FakeBackendCall::UpdateBlueprint {
        name: INVESTIGATOR.to_string(),
        digest: old_investigator.digest,
        manifest: investigator.manifest,
    }));
    assert!(writes.contains(&FakeBackendCall::UpdateBlueprint {
        name: CODER.to_string(),
        digest: old_coder,
        manifest: coder.manifest,
    }));
    h.stop();
}

/// The settings `rig` starts with.
pub(crate) fn settings_of(rig: &Rig) -> UserSettings {
    rig.settings.inner.load().unwrap()
}

#[test]
fn closing_while_the_question_waits_leaves_the_task_unstarted() {
    let rig = dispatching(Vec::new());
    rig.backend.inner.seed_blueprint(CODER, "someone else's");
    let (mut h, task) = started(rig);
    asked(&mut h);
    let rig = h.stop();
    assert!(rig.backend.started().is_empty());
    let saved = rig.store.inner.load_tasks().unwrap();
    let record = saved.into_iter().find(|r| r.id == task).expect("saved");
    assert!(!record.status.is_terminal(), "{:?}", record.status);
}

/// A rig whose coder is also the model designer, so every dispatch of it
/// gets a context tools server bound to its task: its graph is never the
/// blueprint's.
pub(crate) fn adjusted(rig: Rig) -> Rig {
    let mut rig = rig;
    rig.catalog.model_designer.id = "coder".to_string();
    rig
}

#[test]
fn a_run_whose_graph_was_adjusted_goes_inline_without_asking() {
    // Missing: installed all the same, for the runs that can use it.
    let rig = adjusted(dispatching(Vec::new()));
    let (mut h, task) = started(rig);
    let request = h.rig.backend.started_task(&task);
    assert_eq!(request.blueprint, None);
    assert_eq!(blueprint_writes(&h).len(), 1);
    let record = record_when(&mut h, &task, &|r| r.runs_as.is_some());
    assert_eq!(record.runs_as, Some(blueprints::inline_words(why::DESK)));
    h.stop();
    // Installed by PolyWright, outdated: not even looked up, never asked.
    let rig = adjusted(dispatching(Vec::new()));
    let (rig, _) = outdated_coder(rig);
    let (mut h, task) = started(rig);
    let request = h.rig.backend.started_task(&task);
    assert_eq!(request.blueprint, None);
    assert_eq!(reads(&h), 0);
    assert!(blueprint_writes(&h).is_empty());
    assert_eq!(questions(&mut h), 0);
    let record = record_when(&mut h, &task, &|r| r.runs_as.is_some());
    assert_eq!(record.runs_as, Some(blueprints::inline_words(why::DESK)));
    h.stop();
    // Installed by someone else: looked up, never asked.
    let rig = adjusted(dispatching(Vec::new()));
    rig.backend.inner.seed_blueprint(CODER, "someone else's");
    let (mut h, task) = started(rig);
    assert_eq!(h.rig.backend.started_task(&task).blueprint, None);
    assert_eq!(questions(&mut h), 0);
    h.stop();
}

#[test]
fn nothing_about_blueprints_fails_a_task_on_its_own() {
    let unavailable = || BackendError::Unavailable("Leviath is busy".to_string());
    // Leviath's blueprints can't be read.
    let rig = dispatching(Vec::new());
    rig.backend.inner.on_blueprints(Err(unavailable()));
    let (mut h, task) = started(rig);
    assert_eq!(h.rig.backend.started_task(&task).blueprint, None);
    let record = record_when(&mut h, &task, &|r| r.runs_as.is_some());
    assert_eq!(record.runs_as, Some(blueprints::inline_words(why::UNREAD)));
    notice_with(&mut h, "couldn't read the agents installed");
    h.stop();
    // Installing is refused.
    let rig = dispatching(Vec::new());
    rig.backend.inner.on_install_blueprint(Err(unavailable()));
    let (mut h, task) = started(rig);
    assert_eq!(h.rig.backend.started_task(&task).blueprint, None);
    let record = record_when(&mut h, &task, &|r| r.runs_as.is_some());
    assert_eq!(
        record.runs_as,
        Some(blueprints::inline_words(why::NOT_INSTALLED))
    );
    assert!(settings(&h).installed_agents.is_empty());
    h.stop();
    // Updating is refused.
    let rig = dispatching(Vec::new());
    rig.backend.inner.seed_blueprint(CODER, "someone else's");
    rig.backend.inner.on_update_blueprint(Err(unavailable()));
    let (mut h, task) = started(rig);
    asked(&mut h);
    answer(&h, &task, CODER, TaskAnswer::Allow { note: None });
    assert_eq!(h.rig.backend.started_task(&task).blueprint, None);
    let record = record_when(&mut h, &task, &|r| r.runs_as.is_some());
    assert_eq!(
        record.runs_as,
        Some(blueprints::inline_words(why::NOT_UPDATED))
    );
    h.stop();
}

#[test]
fn an_installed_copy_leviath_cannot_use_is_sent_inline_instead() {
    let unusable = BackendError::Blueprint("source.blueprint.digest: another revision".into());
    let rig = dispatching(vec![FakeTaskScript::Refuse(unusable)]);
    let (mut h, task) = started(rig);
    let starts = h.rig.backend.wait_started(2);
    assert!(starts[0].blueprint.is_some());
    assert_eq!(starts[1].blueprint, None);
    let record = record_when(&mut h, &task, &|r| {
        r.runs_as == Some(blueprints::inline_words(why::REFUSED))
    });
    assert!(!record.status.is_terminal());
    notice_with(&mut h, "sent this task's own copy instead");
    h.stop();
}

#[test]
fn any_other_refusal_of_a_start_by_name_fails_the_task_once() {
    for refused in [
        BackendError::Rejected("inputs.extra: no such input".into()),
        BackendError::Unavailable("the daemon stopped".into()),
    ] {
        let words = refused.to_string();
        let (mut h, task) = started(dispatching(vec![FakeTaskScript::Refuse(refused)]));
        let ended = record_when(&mut h, &task, &|r| r.status.is_terminal());
        assert_eq!(ended.status, TaskStatus::Failed { message: words });
        assert_eq!(h.rig.backend.started().len(), 1, "not sent again inline");
        let said = h.count(
            &|e| matches!(e, Event::Notice { text, .. } if text.contains("own copy instead")),
        );
        assert_eq!(said, 0);
        h.stop();
    }
    // Refused inline, after a copy Leviath could not use: it fails then.
    let scripts = vec![
        FakeTaskScript::Refuse(BackendError::Blueprint("gone".into())),
        FakeTaskScript::Refuse(BackendError::Rejected("bad graph".into())),
    ];
    let (mut h, task) = started(dispatching(scripts));
    let ended = record_when(&mut h, &task, &|r| r.status.is_terminal());
    assert!(
        matches!(ended.status, TaskStatus::Failed { .. }),
        "{ended:?}"
    );
    assert_eq!(h.rig.backend.started().len(), 2);
    h.stop();
    // A backend that keeps no blueprints is never asked about one.
    let rig = Rig::with(
        vec![
            calls(vec![call("d", DISPATCH_SPECIALIST, dispatch_args("coder"))]),
            reply("Started it."),
        ],
        Vec::new(),
        ready(),
    );
    let (mut h, task) = started(rig);
    assert_eq!(h.rig.backend.started_task(&task).blueprint, None);
    h.sync();
    assert_eq!(reads(&h), 0, "no blueprint is read");
    let saved = h.rig.store.inner.load_tasks().unwrap();
    assert_eq!(saved[0].runs_as, None);
    h.stop();
}

#[test]
fn every_built_in_already_names_its_models_bare() {
    // So naming them bare at dispatch never sends a built-in inline.
    let catalog = polywright_agents::catalog();
    for definition in catalog.built_ins() {
        let mut graph = definition.graph.clone();
        let renamed = crate::bare_names::bare_models(&mut graph);
        assert!(renamed.is_empty(), "{}: {renamed:?}", definition.id);
        assert_eq!(graph, definition.graph, "{}", definition.id);
    }
}

/// Wait until the backend was asked `count` times what is installed.
fn read_times(h: &Harness, count: usize) {
    let backend = h.rig.backend.clone();
    polywright_testkit::wait_until("the agent to be read", &mut || {
        let calls = backend.calls().into_iter();
        calls
            .filter(|call| matches!(call, FakeBackendCall::Blueprints(_)))
            .count()
            >= count
    });
}

#[test]
fn a_task_behind_one_stopped_mid_read_works_its_agent_out_itself() {
    let rig = dispatching_each(&[&["coder", "coder"]], Vec::new());
    let shipped = shipped(&rig, "coder");
    rig.backend.fail.set("gate_blueprints");
    let (mut h, tasks) = started_all(rig, 2);
    read_times(&h, 1);
    // The second to read waits behind the first, which is reading. Each
    // task's watcher is its own job, so either may read first: the one
    // waiting is the one whose record says so.
    let waits = |e: &Event| match e {
        Event::TaskUpdated(r)
            if tasks.contains(&r.id) && matches!(r.status, TaskStatus::NeedsAttention { .. }) =>
        {
            Some(r.id.clone())
        }
        _ => None,
    };
    h.until("one to wait behind the other", &|seen| {
        seen.iter().any(|e| waits(e).is_some())
    });
    let waiting = h.all().iter().find_map(waits).expect("seen");
    let reader = tasks.iter().find(|task| **task != waiting).unwrap().clone();
    h.send(Command::StopTask(reader.clone()));
    h.sync();
    h.rig.backend.probes.add_permits(2);
    let ended = record_when(&mut h, &reader, &|r| r.status.is_terminal());
    assert_eq!(ended.status, TaskStatus::Cancelled);
    let request = h.rig.backend.started_task(&waiting);
    assert_eq!(request.blueprint, by_name(CODER, &shipped.digest));
    assert_eq!(h.rig.backend.started().len(), 1);
    assert_eq!(blueprint_writes(&h).len(), 1);
    h.stop();
}

#[test]
fn a_task_stopped_while_its_agent_installs_ends_unstarted() {
    let rig = dispatching(Vec::new());
    rig.backend.fail.set("gate_install");
    let (mut h, task) = started(rig);
    let backend = h.rig.backend.clone();
    polywright_testkit::wait_until("the install", &mut || {
        let calls = backend.calls().into_iter();
        calls
            .filter(|call| matches!(call, FakeBackendCall::InstallBlueprint { .. }))
            .count()
            > 0
    });
    h.send(Command::StopTask(task.clone()));
    h.sync();
    h.rig.backend.probes.add_permits(1);
    let ended = record_when(&mut h, &task, &|r| r.status.is_terminal());
    assert_eq!(ended.status, TaskStatus::Cancelled);
    assert!(h.rig.backend.started().is_empty());
    // Installed all the same, for the runs to come.
    assert!(settings(&h).installed_agents.contains_key(CODER));
    h.stop();
}

#[test]
fn a_task_stopped_before_its_question_is_shown_never_asks() {
    let rig = dispatching(Vec::new());
    let (rig, _) = outdated_coder(rig);
    rig.backend.fail.set("gate_blueprints");
    // Its own copy is read; the other agents' copies, for updating them
    // all, wait.
    rig.backend.probes.add_permits(1);
    let (mut h, task) = started(rig);
    read_times(&h, 2);
    h.send(Command::StopTask(task.clone()));
    h.sync();
    h.rig.backend.probes.add_permits(1);
    let ended = record_when(&mut h, &task, &|r| r.status.is_terminal());
    assert_eq!(ended.status, TaskStatus::Cancelled);
    assert_eq!(questions(&mut h), 0);
    assert!(h.rig.backend.started().is_empty());
    h.stop();
}

#[test]
fn other_agents_that_cannot_be_read_are_left_out_of_updating_them_all() {
    let rig = dispatching(Vec::new());
    let (rig, old) = outdated_coder(rig);
    let installed = polywright_backend::InstalledBlueprint {
        name: CODER.to_string(),
        digest: old,
        version: String::new(),
    };
    rig.backend.inner.on_blueprints(Ok(vec![installed]));
    rig.backend
        .inner
        .on_blueprints(Err(BackendError::Unavailable("busy".into())));
    let (mut h, _) = started(rig);
    let (_, _, options) = asked(&mut h);
    assert_eq!(options, ["Update", "Keep the installed one"]);
    h.stop();
}
