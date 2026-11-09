//! Built-in agents as installed Leviath blueprints: installed when missing,
//! asked about before anything is replaced, and started by name when the
//! run's graph is exactly the blueprint's.

use polywright_backend::fake::{FakeBackendCall, FakeTaskScript};
use polywright_backend::tools::DISPATCH_SPECIALIST;
use polywright_backend::{BackendError, BlueprintRef, ShippedBlueprint, TaskRequest, VERSION};
use polywright_core::blueprints::{
    self, AgentBlueprint, BlueprintState, InstalledAgent, KeptAgent, StageSummary,
};
use polywright_core::settings::{SettingsStore, UserSettings};
use polywright_core::setup::BackendStatus;
use polywright_core::store::StateStore;
use polywright_core::task::TaskRecord;
use polywright_core::{Command, Event, Subject, TaskAnswer, TaskId, TaskStatus};
use serde_json::json;

use super::support::*;
use crate::agent_blueprints::settings::NO_BLUEPRINTS;
use crate::agent_blueprints::why;

const CODER: &str = "polywright-coder";

fn ready() -> BackendStatus {
    BackendStatus::Ready {
        version: "lev 1.0".to_string(),
    }
}

/// A rig whose Project Agent dispatches the coder `times` times, on a
/// backend that keeps blueprints.
fn dispatching(times: usize, scripts: Vec<FakeTaskScript>) -> Rig {
    let mut steps = Vec::new();
    for turn in 0..times {
        let id = format!("d{turn}");
        steps.push(calls(vec![call(
            &id,
            DISPATCH_SPECIALIST,
            dispatch_args("coder"),
        )]));
        steps.push(reply("Started it."));
    }
    let rig = Rig::with(steps, scripts, ready());
    rig.backend.inner.keep_blueprints();
    rig
}

/// The coder as this build ships it, from `rig`'s catalog.
fn shipped(rig: &Rig) -> ShippedBlueprint {
    rig.catalog
        .shipped("coder", VERSION)
        .expect("the coder ships")
}

/// Settings recording that PolyWright installed `manifest` as the coder.
fn recorded(manifest: &str, stages: Vec<StageSummary>) -> UserSettings {
    let mut settings = UserSettings::default();
    settings.installed_agents.insert(
        CODER.to_string(),
        InstalledAgent {
            digest: blueprints::digest(manifest),
            version: "0.0.1".to_string(),
            stages,
        },
    );
    settings
}

/// Dispatch once, and return the harness and the task.
fn started(rig: Rig) -> (Harness, TaskId) {
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Do it");
    let task = h.task_started();
    (h, task)
}

/// The task's question about the coder's installed copy, once asked: its
/// prompt and the answers it offers.
fn asked(h: &mut Harness, task: &TaskId) -> (String, Vec<String>) {
    let task = task.clone();
    let event = h.next("the question about the installed agent", &|e| {
        matches!(e, Event::TaskNeedsInput { task: t, interaction, .. }
            if *t == task && blueprints::is_question(interaction))
    });
    match event {
        Event::TaskNeedsInput {
            interaction,
            prompt,
            options,
            ..
        } => {
            assert_eq!(interaction, blueprints::question_id(CODER));
            (prompt, options.into_iter().map(|o| o.label).collect())
        }
        other => unreachable!("{other:?}"),
    }
}

fn answer(h: &Harness, task: &TaskId, answer: TaskAnswer) {
    h.send(Command::AnswerTask {
        task: task.clone(),
        interaction: blueprints::question_id(CODER),
        answer,
    });
}

/// The saved record of `task`, once `ready` holds for it.
fn record_when(h: &mut Harness, task: &TaskId, ready: &dyn Fn(&TaskRecord) -> bool) -> TaskRecord {
    let task = task.clone();
    h.until("the task's record", &|seen| {
        seen.iter()
            .any(|e| matches!(e, Event::TaskUpdated(r) if r.id == task && ready(r)))
    });
    let tasks = h.rig.store.inner.load_tasks().unwrap();
    tasks.into_iter().find(|r| r.id == task).expect("saved")
}

fn blueprint_writes(h: &Harness) -> Vec<FakeBackendCall> {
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

fn settings(h: &Harness) -> UserSettings {
    h.rig.settings.inner.load().unwrap()
}

fn by_name(digest: &str) -> Option<BlueprintRef> {
    Some(BlueprintRef {
        name: CODER.to_string(),
        digest: digest.to_string(),
    })
}

#[test]
fn a_missing_built_in_is_installed_and_started_by_name() {
    let rig = dispatching(1, Vec::new());
    let shipped = shipped(&rig);
    let (mut h, task) = started(rig);
    let request = h.rig.backend.started_task(&task);
    assert_eq!(request.blueprint, by_name(&shipped.digest));
    // The graph it runs is still on the request, for its inputs.
    assert_eq!(request.graph, shipped.graph);
    assert_eq!(
        blueprint_writes(&h),
        [FakeBackendCall::InstallBlueprint {
            name: CODER.to_string(),
            manifest: shipped.manifest.clone(),
        }]
    );
    let kept = &settings(&h).installed_agents[CODER];
    assert_eq!(kept.digest, shipped.digest);
    assert_eq!(kept.version, VERSION);
    let record = record_when(&mut h, &task, &|r| r.runs_as.is_some());
    assert_eq!(
        record.runs_as,
        Some(blueprints::by_name_words(CODER, &shipped.digest))
    );
    assert_eq!(
        h.count(&|e| matches!(e, Event::TaskNeedsInput { .. })),
        0,
        "installing replaces nothing, so nothing is asked"
    );
    h.stop();
}

#[test]
fn a_current_built_in_runs_as_installed_and_is_recorded_once() {
    let rig = dispatching(1, Vec::new());
    let shipped = shipped(&rig);
    rig.backend.inner.seed_blueprint(CODER, &shipped.manifest);
    // Installed by an earlier PolyWright whose record was lost.
    let (h, task) = started(rig);
    let request = h.rig.backend.started_task(&task);
    assert_eq!(request.blueprint, by_name(&shipped.digest));
    assert!(blueprint_writes(&h).is_empty());
    assert_eq!(settings(&h).installed_agents[CODER].digest, shipped.digest);
    h.stop();
}

#[test]
fn an_outdated_built_in_is_updated_once_the_user_says_so() {
    let rig = dispatching(1, Vec::new());
    let shipped = shipped(&rig);
    let old = rig.backend.inner.seed_blueprint(CODER, "old manifest");
    let stages = vec![StageSummary {
        name: "coder".to_string(),
        models: vec!["older-model".to_string()],
        effort: None,
        prompts: String::new(),
    }];
    let rig = rig.settings(recorded("old manifest", stages));
    let (mut h, task) = started(rig);
    let (prompt, options) = asked(&mut h, &task);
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
    answer(
        &h,
        &task,
        TaskAnswer::Choose {
            option: "Update".to_string(),
        },
    );
    let request = h.rig.backend.started_task(&task);
    assert_eq!(request.blueprint, by_name(&shipped.digest));
    assert_eq!(
        blueprint_writes(&h),
        [FakeBackendCall::UpdateBlueprint {
            name: CODER.to_string(),
            digest: old.digest,
            manifest: shipped.manifest.clone(),
        }]
    );
    assert_eq!(settings(&h).installed_agents[CODER].digest, shipped.digest);
    h.stop();
}

#[test]
fn a_kept_copy_runs_and_is_not_asked_about_again() {
    let rig = dispatching(2, Vec::new());
    let shipped = shipped(&rig);
    let old = rig.backend.inner.seed_blueprint(CODER, "old manifest");
    let rig = rig.settings(recorded("old manifest", shipped.stages.clone()));
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Do it");
    let task = h.task_started();
    let (prompt, _) = asked(&mut h, &task);
    assert!(
        prompt.contains("No stage’s models, effort or prompts changed."),
        "{prompt}"
    );
    // In the terminal: `/approve keep`.
    answer(
        &h,
        &task,
        TaskAnswer::Allow {
            note: Some("keep".to_string()),
        },
    );
    let request = h.rig.backend.started_task(&task);
    assert_eq!(request.blueprint, by_name(&old.digest));
    assert_eq!(
        settings(&h).kept_agents[CODER],
        KeptAgent {
            installed: old.digest.clone(),
            shipped: shipped.digest.clone(),
        }
    );
    h.until("the first turn to finish", &|seen| {
        seen.iter().any(|e| matches!(e, Event::TurnFinished { .. }))
    });
    h.say(&conversation, "Again");
    let again = h.task_started();
    let request = h.rig.backend.started_task(&again);
    assert_eq!(request.blueprint, by_name(&old.digest));
    assert_eq!(
        h.count(&|e| matches!(e, Event::TaskNeedsInput { .. })),
        1,
        "asked once"
    );
    assert!(blueprint_writes(&h).is_empty());
    h.stop();
}

#[test]
fn tasks_of_one_agent_started_together_ask_about_it_once() {
    let both = calls(vec![
        call("d0", DISPATCH_SPECIALIST, dispatch_args("coder")),
        call("d1", DISPATCH_SPECIALIST, dispatch_args("coder")),
    ]);
    let rig = Rig::with(vec![both, reply("Started both.")], Vec::new(), ready());
    rig.backend.inner.keep_blueprints();
    let shipped = shipped(&rig);
    rig.backend.inner.seed_blueprint(CODER, "old manifest");
    let rig = rig.settings(recorded("old manifest", Vec::new()));
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Do both");
    let event = h.next("the question", &|e| {
        matches!(e, Event::TaskNeedsInput { interaction, .. } if blueprints::is_question(interaction))
    });
    let Event::TaskNeedsInput { task, .. } = event else {
        unreachable!("{event:?}")
    };
    answer(&h, &task, TaskAnswer::Allow { note: None });
    let started = h.rig.backend.wait_started(2);
    for request in &started {
        assert_eq!(request.blueprint, by_name(&shipped.digest));
    }
    assert_eq!(
        h.count(&|e| matches!(e, Event::TaskNeedsInput { .. })),
        1,
        "the second found it up to date"
    );
    assert_eq!(blueprint_writes(&h).len(), 1);
    h.stop();
}

#[test]
fn a_copy_changed_outside_polywright_is_never_replaced_when_the_task_is_denied() {
    let rig = dispatching(1, Vec::new());
    rig.backend.inner.seed_blueprint(CODER, "edited in Leviath");
    let rig = rig.settings(recorded("what PolyWright installed", Vec::new()));
    let (mut h, task) = started(rig);
    let (prompt, options) = asked(&mut h, &task);
    assert!(
        prompt.starts_with("The coder agent in Leviath was changed outside PolyWright."),
        "{prompt}"
    );
    assert!(!prompt.contains("Version"), "{prompt}");
    assert_eq!(options, ["Replace", "Keep mine"]);
    answer(&h, &task, TaskAnswer::Deny { note: None });
    let ended = record_when(&mut h, &task, &|r| r.status.is_terminal());
    assert_eq!(ended.status, TaskStatus::Cancelled);
    let said = h.next(
        "the cancellation's notice",
        &|e| matches!(e, Event::Notice { text, .. } if text.contains("didn't start")),
    );
    assert!(
        format!("{said:?}").contains("coder agent in Leviath"),
        "{said:?}"
    );
    assert!(h.rig.backend.started().is_empty());
    assert!(blueprint_writes(&h).is_empty());
    h.stop();
}

#[test]
fn a_foreign_copy_is_replaced_at_the_revision_seen() {
    let rig = dispatching(1, Vec::new());
    let shipped = shipped(&rig);
    let theirs = rig.backend.inner.seed_blueprint(CODER, "someone else's");
    let (mut h, task) = started(rig);
    let (prompt, _) = asked(&mut h, &task);
    assert!(prompt.contains("changed outside PolyWright"), "{prompt}");
    answer(&h, &task, TaskAnswer::option(blueprints::REPLACE_ID));
    let request = h.rig.backend.started_task(&task);
    assert_eq!(request.blueprint, by_name(&shipped.digest));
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
fn stopping_a_task_that_waits_on_the_question_cancels_it() {
    let rig = dispatching(1, Vec::new());
    rig.backend.inner.seed_blueprint(CODER, "someone else's");
    let (mut h, task) = started(rig);
    asked(&mut h, &task);
    h.send(Command::StopTask(task.clone()));
    let ended = record_when(&mut h, &task, &|r| r.status.is_terminal());
    assert_eq!(ended.status, TaskStatus::Cancelled);
    assert!(h.rig.backend.started().is_empty());
    assert!(
        !h.rig
            .backend
            .calls()
            .contains(&FakeBackendCall::Cancel(task.clone())),
        "nothing ran to cancel"
    );
    // The question is gone with it.
    answer(&h, &task, TaskAnswer::Allow { note: None });
    let refused = h.refused(&Subject::Task(task));
    assert_eq!(refused, crate::tasks::NOT_RUNNING);
    h.stop();
}

#[test]
fn an_answer_the_question_does_not_offer_is_refused_and_it_waits_on() {
    let rig = dispatching(1, Vec::new());
    let shipped = shipped(&rig);
    rig.backend.inner.seed_blueprint(CODER, "someone else's");
    let (mut h, task) = started(rig);
    asked(&mut h, &task);
    answer(
        &h,
        &task,
        TaskAnswer::Choose {
            option: "Something else".to_string(),
        },
    );
    let refused = h.refused(&Subject::Task(task.clone()));
    assert!(
        refused.contains("isn’t one this question offers"),
        "{refused}"
    );
    answer(
        &h,
        &task,
        TaskAnswer::Choose {
            option: "Keep mine".to_string(),
        },
    );
    let request = h.rig.backend.started_task(&task);
    assert_ne!(request.blueprint, by_name(&shipped.digest));
    assert!(request.blueprint.is_some());
    h.stop();
}

#[test]
fn closing_while_the_question_waits_leaves_the_task_unstarted() {
    let rig = dispatching(1, Vec::new());
    rig.backend.inner.seed_blueprint(CODER, "someone else's");
    let (mut h, task) = started(rig);
    asked(&mut h, &task);
    let rig = h.stop();
    assert!(rig.backend.started().is_empty());
    let saved = rig.store.inner.load_tasks().unwrap();
    let record = saved.into_iter().find(|r| r.id == task).expect("saved");
    assert!(!record.status.is_terminal(), "{:?}", record.status);
}

/// A rig whose coder names a model with its provider, which every dispatch
/// rewrites to its bare name: the run's graph is never the blueprint's.
fn adjusted(rig: Rig) -> Rig {
    let mut rig = rig;
    let coder = rig
        .catalog
        .specialists
        .iter_mut()
        .find(|s| s.id == "coder")
        .expect("a coder");
    coder.graph = json!({"stages": [
        {"name": "work", "model": {"models": [{"provider": "openai", "model": "gpt-5"}]}},
    ]});
    rig
}

#[test]
fn a_run_whose_graph_was_adjusted_goes_inline_without_asking() {
    // Missing: installed all the same, for the runs that can use it.
    let rig = adjusted(dispatching(1, Vec::new()));
    let (mut h, task) = started(rig);
    let request = h.rig.backend.started_task(&task);
    assert_eq!(request.blueprint, None);
    assert_eq!(blueprint_writes(&h).len(), 1);
    let record = record_when(&mut h, &task, &|r| r.runs_as.is_some());
    assert_eq!(record.runs_as, Some(blueprints::inline_words(why::NAMES)));
    h.stop();
    // Outdated: no question, since the run would not use it.
    let rig = adjusted(dispatching(1, Vec::new()));
    rig.backend.inner.seed_blueprint(CODER, "old manifest");
    let rig = rig.settings(recorded("old manifest", Vec::new()));
    let (mut h, task) = started(rig);
    let request = h.rig.backend.started_task(&task);
    assert_eq!(request.blueprint, None);
    assert!(blueprint_writes(&h).is_empty());
    assert_eq!(h.count(&|e| matches!(e, Event::TaskNeedsInput { .. })), 0);
    h.stop();
    // Current: runs inline too.
    let rig = adjusted(dispatching(1, Vec::new()));
    let shipped = shipped(&rig);
    rig.backend.inner.seed_blueprint(CODER, &shipped.manifest);
    let (mut h, task) = started(rig);
    let record = record_when(&mut h, &task, &|r| r.runs_as.is_some());
    assert_eq!(record.runs_as, Some(blueprints::inline_words(why::NAMES)));
    h.stop();
}

#[test]
fn nothing_about_blueprints_ever_fails_a_task() {
    let unavailable = || BackendError::Unavailable("Leviath is busy".to_string());
    // Leviath's blueprints can't be read.
    let rig = dispatching(1, Vec::new());
    rig.backend.inner.on_blueprints(Err(unavailable()));
    let (mut h, task) = started(rig);
    assert_eq!(h.rig.backend.started_task(&task).blueprint, None);
    let record = record_when(&mut h, &task, &|r| r.runs_as.is_some());
    assert_eq!(record.runs_as, Some(blueprints::inline_words(why::UNREAD)));
    let notice = h.notice();
    assert!(
        notice.contains("couldn't read the agents installed"),
        "{notice}"
    );
    h.stop();
    // Installing is refused.
    let rig = dispatching(1, Vec::new());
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
    let rig = dispatching(1, Vec::new());
    rig.backend.inner.seed_blueprint(CODER, "someone else's");
    rig.backend.inner.on_update_blueprint(Err(unavailable()));
    let (mut h, task) = started(rig);
    asked(&mut h, &task);
    answer(&h, &task, TaskAnswer::Allow { note: None });
    assert_eq!(h.rig.backend.started_task(&task).blueprint, None);
    let record = record_when(&mut h, &task, &|r| r.runs_as.is_some());
    assert_eq!(
        record.runs_as,
        Some(blueprints::inline_words(why::NOT_UPDATED))
    );
    h.stop();
}

#[test]
fn a_start_by_name_leviath_refuses_is_sent_inline() {
    let refused = BackendError::Rejected("source.blueprint.digest: no such revision".into());
    let rig = dispatching(1, vec![FakeTaskScript::Refuse(refused)]);
    let (mut h, task) = started(rig);
    let starts = h.rig.backend.wait_started(2);
    assert!(starts[0].blueprint.is_some());
    assert_eq!(starts[1].blueprint, None);
    let record = record_when(&mut h, &task, &|r| {
        r.runs_as == Some(blueprints::inline_words(why::REFUSED))
    });
    assert!(!record.status.is_terminal());
    h.stop();
}

#[test]
fn an_inline_start_that_fails_still_fails_its_task() {
    // Refused inline, and refused again inline after a refusal by name.
    let refused = || BackendError::Rejected("bad graph".into());
    let rig = adjusted(dispatching(1, vec![FakeTaskScript::Refuse(refused())]));
    let (mut h, task) = started(rig);
    let ended = record_when(&mut h, &task, &|r| r.status.is_terminal());
    assert!(
        matches!(ended.status, TaskStatus::Failed { .. }),
        "{ended:?}"
    );
    h.stop();
    let scripts = vec![
        FakeTaskScript::Refuse(refused()),
        FakeTaskScript::Refuse(refused()),
    ];
    let (mut h, task) = started(dispatching(1, scripts));
    let ended = record_when(&mut h, &task, &|r| r.status.is_terminal());
    assert!(
        matches!(ended.status, TaskStatus::Failed { .. }),
        "{ended:?}"
    );
    assert_eq!(h.rig.backend.started().len(), 2);
    h.stop();
    // A start by name that fails for any other reason fails the task, as
    // an inline start would: it is not tried again inline.
    let down = BackendError::Unavailable("the daemon stopped".into());
    let (mut h, task) = started(dispatching(1, vec![FakeTaskScript::Refuse(down)]));
    let ended = record_when(&mut h, &task, &|r| r.status.is_terminal());
    assert!(
        matches!(ended.status, TaskStatus::Failed { .. }),
        "{ended:?}"
    );
    assert_eq!(h.rig.backend.started().len(), 1);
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
    let request: TaskRequest = h.rig.backend.started_task(&task);
    assert_eq!(request.blueprint, None);
    h.sync();
    assert!(
        !h.rig.backend.calls().contains(&FakeBackendCall::Blueprints),
        "no blueprint is read"
    );
    let saved = h.rig.store.inner.load_tasks().unwrap();
    assert_eq!(saved[0].runs_as, None);
    h.stop();
}

/// The rows of the next settings answer.
fn listed(h: &mut Harness) -> Result<Vec<AgentBlueprint>, String> {
    match h.next("the agents in Leviath", &|e| {
        matches!(e, Event::AgentBlueprints(_))
    }) {
        Event::AgentBlueprints(rows) => rows,
        other => unreachable!("{other:?}"),
    }
}

#[test]
fn settings_list_each_built_in_where_it_stands() {
    let rig = Rig::new(Vec::new());
    rig.backend.inner.keep_blueprints();
    let shipped = shipped(&rig);
    let old = rig.backend.inner.seed_blueprint(CODER, "old manifest");
    rig.backend
        .inner
        .seed_blueprint("polywright-investigator", "edited");
    let mut settings = recorded("old manifest", Vec::new());
    settings.installed_agents.insert(
        "polywright-investigator".to_string(),
        InstalledAgent {
            digest: "what PolyWright installed".to_string(),
            version: "0.0.1".to_string(),
            stages: Vec::new(),
        },
    );
    settings.kept_agents.insert(
        "polywright-investigator".to_string(),
        KeptAgent {
            installed: blueprints::digest("edited"),
            shipped: rig
                .catalog
                .shipped("investigator", VERSION)
                .expect("ships")
                .digest,
        },
    );
    let rig = rig.settings(settings);
    let mut h = rig.start();
    h.send(Command::CheckAgentBlueprints);
    let rows = listed(&mut h).expect("rows");
    assert_eq!(rows.len(), h.rig.catalog.built_ins().len());
    let coder = rows.iter().find(|row| row.name == CODER).expect("coder");
    assert_eq!(coder.state, BlueprintState::Outdated);
    assert_eq!(coder.installed_digest.as_deref(), Some(old.digest.as_str()));
    assert!(!coder.kept);
    assert!(
        coder.changes[0].starts_with("Version "),
        "{:?}",
        coder.changes
    );
    let investigator = rows
        .iter()
        .find(|row| row.name == "polywright-investigator")
        .expect("investigator");
    assert_eq!(investigator.state, BlueprintState::Modified);
    assert!(investigator.kept);
    assert!(investigator.changes.is_empty());
    let scout = rows
        .iter()
        .find(|row| row.name == "polywright-provider-scout")
        .expect("scout");
    assert_eq!(scout.state, BlueprintState::Missing);
    assert_eq!(scout.installed_digest, None);
    // Reading changed nothing.
    assert!(blueprint_writes(&h).is_empty());
    // Install the missing one, and update the outdated one at the revision
    // seen.
    h.send(Command::InstallAgentBlueprint {
        name: "polywright-provider-scout".to_string(),
        installed: None,
    });
    let after = listed(&mut h).expect("rows");
    let scout = after
        .iter()
        .find(|row| row.name == "polywright-provider-scout")
        .expect("scout");
    assert_eq!(scout.state, BlueprintState::Current);
    h.send(Command::InstallAgentBlueprint {
        name: CODER.to_string(),
        installed: Some(old.digest.clone()),
    });
    let after = listed(&mut h).expect("rows");
    let coder = after.iter().find(|row| row.name == CODER).expect("coder");
    assert_eq!(coder.state, BlueprintState::Current);
    assert_eq!(
        coder.installed_digest.as_deref(),
        Some(shipped.digest.as_str())
    );
    h.stop();
}

#[test]
fn settings_never_replace_a_copy_changed_since_it_was_seen() {
    let rig = Rig::new(Vec::new());
    rig.backend.inner.keep_blueprints();
    rig.backend.inner.seed_blueprint(CODER, "edited again");
    let mut h = rig.start();
    h.send(Command::InstallAgentBlueprint {
        name: CODER.to_string(),
        installed: Some(blueprints::digest("edited")),
    });
    let notice = h.notice();
    assert!(notice.contains("changed since you last looked"), "{notice}");
    assert!(listed(&mut h).is_ok());
    h.send(Command::InstallAgentBlueprint {
        name: "polywright-nobody".to_string(),
        installed: None,
    });
    let notice = h.notice();
    assert!(
        notice.contains("no agent installed as polywright-nobody"),
        "{notice}"
    );
    assert!(listed(&mut h).is_ok());
    // An install Leviath refuses is said, and the rows show where it stands.
    h.rig
        .backend
        .inner
        .on_install_blueprint(Err(BackendError::Rejected("refused".into())));
    h.send(Command::InstallAgentBlueprint {
        name: "polywright-investigator".to_string(),
        installed: None,
    });
    let notice = h.notice();
    assert!(
        notice.contains("couldn't install the investigator"),
        "{notice}"
    );
    assert!(listed(&mut h).is_ok());
    assert!(blueprint_writes(&h).len() == 1);
    // Leviath can't be read.
    let down = || BackendError::Unavailable("down".into());
    h.rig.backend.inner.on_blueprints(Err(down()));
    h.send(Command::InstallAgentBlueprint {
        name: CODER.to_string(),
        installed: None,
    });
    let notice = h.notice();
    assert!(notice.contains("left the coder agent as it is"), "{notice}");
    let rows = listed(&mut h);
    assert!(
        rows.as_ref()
            .is_err_and(|why| why.contains("couldn't read")),
        "{rows:?}"
    );
    h.stop();
}

#[test]
fn a_task_runner_that_keeps_no_blueprints_lists_none() {
    let mut h = Rig::new(Vec::new()).start();
    h.send(Command::CheckAgentBlueprints);
    assert_eq!(listed(&mut h), Err(NO_BLUEPRINTS.to_string()));
    h.stop();
}
