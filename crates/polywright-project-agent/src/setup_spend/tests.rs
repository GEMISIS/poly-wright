use polywright_backend::TaskEvent;
use polywright_core::conversation::CreatorMode;
use polywright_core::creation::{GAP_PANELS_TASK, SetupSpend, StepSpend};
use polywright_core::store::StateStore;
use polywright_core::task::{TaskDisposition, TaskResult};
use polywright_core::worker::CreationProgress;
use polywright_core::{Command, ConversationId};

use super::*;
use crate::tests::resume::{agent, record, resumable, task};
use crate::tests::support::Rig;

fn caller(call: &str, after: After) -> Caller {
    Caller {
        conversation: ConversationId("c".to_string()),
        call: call.to_string(),
        after,
    }
}

/// `task`, ended as `status`, having cost `micros`, its files not landed.
fn ended(id: &str, status: TaskStatus, micros: Option<u64>) -> TaskRecord {
    let mut task = task(id, "coder", status, Some("run"));
    task.result = Some(TaskResult {
        cost_micros: micros,
        ..TaskResult::default()
    });
    task
}

/// `task`, succeeded having cost `micros`, its files in the project.
fn landed(id: &str, micros: Option<u64>) -> TaskRecord {
    TaskRecord {
        disposition: TaskDisposition::Landed,
        ..ended(id, TaskStatus::Succeeded, micros)
    }
}

/// Each step's cost among `events`' last spend.
fn last_spend(events: &[Event]) -> SetupSpend {
    events
        .iter()
        .rev()
        .find_map(|event| match event {
            Event::SetupSpent(spend) => Some(spend.clone()),
            _ => None,
        })
        .expect("a spend")
}

fn live_view_news(events: &[Event]) -> Vec<CreationProgress> {
    events
        .iter()
        .filter_map(|event| match event {
            Event::CreationProgress(news) if news.step == CreationStep::LiveView => {
                Some(news.clone())
            }
            _ => None,
        })
        .collect()
}

#[test]
fn each_part_counts_toward_its_step() {
    let mut record = CreationRecord::default();
    for (part, step) in [
        (SCAFFOLD_TASK, CreationStep::Scaffold),
        (MODEL_TASK, CreationStep::DesignModel),
        (JOBS_TASK, CreationStep::Jobs),
        (PANELS_TASK, CreationStep::Panels),
        (LIVE_VIEW_TASK, CreationStep::LiveView),
    ] {
        assert_eq!(spend_step(part, &record), Some(step), "{part}");
    }
    // A limit scout, or a refresh of the jobs, is not setting up's.
    assert_eq!(spend_step("limit:veo", &record), None);
    assert_eq!(spend_step(GAP_PANELS_TASK, &record), None);
    // The panel designer sent back by the gap review counts toward it.
    record.gap_rounds = 1;
    assert_eq!(
        spend_step(PANELS_TASK, &record),
        Some(CreationStep::GapReview)
    );
}

#[test]
fn once_set_up_only_an_agent_tried_again_and_the_live_view_still_count() {
    let mut record = CreationRecord::default();
    let agent: polywright_backend::tools::ProposedAgent = serde_json::from_value(
        serde_json::json!({"id": "composer", "name": "Composer", "purpose": "p", "why": "w"}),
    )
    .unwrap();
    let starting = caller("p", After::Starting(Box::new(agent)));
    let live = caller(crate::live_view::LIVE_VIEW_CALL, After::Report);
    assert_eq!(
        counted(Some(&starting), None, &record),
        Some(CreationStep::Agents)
    );
    assert_eq!(
        counted(None, Some(PANELS_TASK), &record),
        Some(CreationStep::Panels)
    );
    assert_eq!(counted(None, None, &record), None, "no part");
    record.finished = true;
    assert_eq!(
        counted(Some(&starting), None, &record),
        Some(CreationStep::Agents)
    );
    assert_eq!(
        counted(Some(&live), Some(LIVE_VIEW_TASK), &record),
        Some(CreationStep::LiveView)
    );
    assert_eq!(
        counted(None, Some(PANELS_TASK), &record),
        None,
        "a panel asked for later"
    );
}

#[test]
fn the_live_view_s_step_says_how_its_coder_ended() {
    let done = landed("v", Some(1));
    assert_eq!(live_view_state(&done), (StepState::Done, None));
    // Succeeded is not done while its files are not in the project: not
    // landed, or held for the conflict resolver.
    let failed = StepState::Failed(LIVE_VIEW_FAILED.to_string());
    let held = ended("v", TaskStatus::Succeeded, Some(1));
    let (state, why) = live_view_state(&held);
    assert_eq!(state, failed);
    assert_eq!(why.as_deref(), Some(crate::land::COULD_NOT_LAND));
    let settling = TaskRecord {
        disposition: TaskDisposition::Resolving,
        ..held
    };
    let (state, why) = live_view_state(&settling);
    assert_eq!(state, failed);
    assert!(why.unwrap().contains("being settled"));
    let failed = ended(
        "v",
        TaskStatus::Failed {
            message: "no compiler".to_string(),
        },
        None,
    );
    let (state, detail) = live_view_state(&failed);
    assert_eq!(state, StepState::Failed(LIVE_VIEW_FAILED.to_string()));
    assert!(detail.is_some_and(|detail| !detail.is_empty()));
}

#[test]
fn a_setup_task_s_cost_is_taken_once_when_it_ends() {
    let unit = Rig::new(Vec::new()).unit();
    let id = TaskId("v".to_string());
    // Nothing is recorded: nothing is said.
    unit.service.say_spent();
    unit.service.record_task(None, "coder", &id);
    assert!(unit.events().is_empty());
    unit.service.begin_record(CreationRecord::default());
    // A task that plays no part in setting up costs it nothing.
    unit.service.record_task(None, "coder", &id);
    unit.service
        .setup_task_spent(&ended("v", TaskStatus::Succeeded, Some(9)));
    assert!(unit.events().is_empty());
    let live = caller(crate::live_view::LIVE_VIEW_CALL, After::Report);
    unit.service.record_task(Some(&live), "coder", &id);
    let events = unit.events();
    let spend = last_spend(&events);
    assert!(spend.running(), "the coder runs");
    assert_eq!(
        unit.service
            .with_record(|record| record.task(LIVE_VIEW_TASK).cloned()),
        Some(Some(id.clone()))
    );
    let coder = landed("v", Some(4_900_000));
    unit.service.setup_task_spent(&coder);
    let events = unit.events();
    let news = live_view_news(&events);
    assert_eq!(news.last().map(|news| &news.state), Some(&StepState::Done));
    let spend = last_spend(&events);
    assert_eq!(
        spend.step(CreationStep::LiveView),
        Some(&StepSpend {
            step: CreationStep::LiveView,
            micros: 4_900_000,
            unknown: false,
            running: false,
            tasks: vec![id.clone()],
        })
    );
    // Its end is taken once, and neither it nor a task that plays no part
    // writes the record again (a save that fails would say so).
    unit.rig.store.fail.set("save_creation");
    unit.service.setup_task_spent(&coder);
    unit.service.setup_task_spent(&landed("other", Some(1)));
    assert!(unit.events().is_empty());
}

#[test]
fn a_scaffolder_s_cost_ends_no_live_view() {
    let unit = Rig::new(Vec::new()).unit();
    unit.service.begin_record(CreationRecord::default());
    let id = TaskId("s".to_string());
    let scaffold = caller("p", After::Scaffold("Todo".to_string()));
    unit.service.record_task(Some(&scaffold), "scaffolder", &id);
    let failed = TaskStatus::Failed {
        message: "x".to_string(),
    };
    unit.service.setup_task_spent(&ended("s", failed, None));
    let events = unit.events();
    assert!(live_view_news(&events).is_empty());
    let spend = last_spend(&events);
    assert!(spend.unknown(), "it ended with no cost said");
    assert_eq!(spend.step(CreationStep::Scaffold).unwrap().micros, 0);
}

/// A record of a project set up while its live view's coder, `v`, ran.
fn set_up_with_live_view() -> CreationRecord {
    let mut record = record(
        CreatorMode::NewProject,
        &[
            (CreationStep::SaveConfig, StepState::Done),
            (CreationStep::Scaffold, StepState::Done),
            (CreationStep::LiveView, StepState::Running),
        ],
    );
    record.agent = Some(agent());
    record.finished = true;
    let coder = TaskId("v".to_string());
    record
        .tasks
        .insert(LIVE_VIEW_TASK.to_string(), coder.clone());
    record.task_started(&coder, CreationStep::LiveView);
    record.task_started(&TaskId("s".to_string()), CreationStep::Scaffold);
    let scaffold = Spend {
        priced_micros: 1_410_000,
        unpriced: false,
        read: true,
    };
    record.task_ended(&TaskId("s".to_string()), &scaffold, Default::default());
    record
}

#[test]
fn a_set_up_project_whose_live_view_coder_runs_comes_back_with_it_and_its_cost() {
    let record = set_up_with_live_view();
    let running = task(
        "v",
        "coder",
        TaskStatus::Running { stage: None },
        Some("run-v"),
    );
    let mut h = resumable(&record, &[running], Vec::new()).start();
    h.send(Command::OpenConversation);
    let (steps, finished, spend) = match h.next("the resumed setup", &|e| {
        matches!(e, Event::CreationResumed { .. })
    }) {
        Event::CreationResumed {
            steps,
            finished,
            spend,
            ..
        } => (steps, finished, spend),
        other => unreachable!("{other:?}"),
    };
    assert!(finished, "it was set up without waiting for the coder");
    assert!(
        steps
            .iter()
            .any(|news| news.step == CreationStep::LiveView && news.state == StepState::Running)
    );
    assert_eq!(spend.total(), 1_410_000);
    assert!(spend.running());
    // The coder ends: its step is done, and the total takes its cost in.
    let coder = TaskId("v".to_string());
    h.rig.backend.emit(
        &coder,
        TaskEvent::Finished {
            task: coder.clone(),
            status: TaskStatus::Succeeded,
            result: Some(TaskResult {
                cost_micros: Some(4_900_000),
                ..TaskResult::default()
            }),
        },
    );
    let spent = match h.next("the coder's cost", &|e| matches!(e, Event::SetupSpent(_))) {
        Event::SetupSpent(spend) => spend,
        other => unreachable!("{other:?}"),
    };
    assert_eq!(spent.total(), 6_310_000);
    assert!(!spent.running());
    let saved = h.rig.store.inner.load_creation().unwrap().unwrap();
    assert!(saved.settled(CreationStep::LiveView));
    assert!(!saved.live_view_open());
    h.stop();
}

#[test]
fn the_setup_conversation_s_turns_come_back_in_its_cost() {
    let mut record = set_up_with_live_view();
    record.turns = polywright_core::spend::CallSpend {
        priced_micros: 500_000,
        calls: 2,
        unpriced: true,
    };
    let running = task(
        "v",
        "coder",
        TaskStatus::Running { stage: None },
        Some("run-v"),
    );
    let mut h = resumable(&record, &[running], Vec::new()).start();
    h.send(Command::OpenConversation);
    let spend = match h.next("the resumed setup", &|e| {
        matches!(e, Event::CreationResumed { .. })
    }) {
        Event::CreationResumed { spend, .. } => spend,
        other => unreachable!("{other:?}"),
    };
    assert_eq!(spend.turns.calls, 2);
    assert_eq!(spend.total(), 1_910_000);
    assert!(spend.unknown(), "a turn nothing priced makes it a floor");
    h.stop();
}

#[test]
fn a_live_view_coder_that_ended_while_away_is_settled_and_not_resumed() {
    let record = set_up_with_live_view();
    let failed = TaskStatus::Failed {
        message: "no compiler".to_string(),
    };
    let coder = ended("v", failed, Some(2_000_000));
    let mut h = resumable(&record, &[coder], Vec::new()).start();
    h.send(Command::OpenConversation);
    h.next("the conversation", &|e| {
        matches!(e, Event::ConversationOpened { .. })
    });
    h.sync();
    assert_eq!(h.count(&|e| matches!(e, Event::CreationResumed { .. })), 0);
    let saved = h.rig.store.inner.load_creation().unwrap().unwrap();
    assert_eq!(
        saved.step(CreationStep::LiveView).map(|news| &news.state),
        Some(&StepState::Failed(LIVE_VIEW_FAILED.to_string()))
    );
    assert_eq!(saved.spend().total(), 3_410_000);
    h.stop();
}

#[test]
fn a_record_whose_tasks_all_ended_is_not_swept_again() {
    let unit = Rig::new(Vec::new()).unit();
    let mut record = CreationRecord::default();
    assert!(!unit.service.spent_while_away(&mut record));
    // Still running in the store: nothing to take.
    record.task_started(&TaskId("j".to_string()), CreationStep::Jobs);
    let running = task(
        "j",
        "job_deriver",
        TaskStatus::Running { stage: None },
        None,
    );
    unit.rig.store.inner.save_task(&running).unwrap();
    assert!(!unit.service.spent_while_away(&mut record));
    let done = ended("j", TaskStatus::Succeeded, Some(5));
    unit.rig.store.inner.save_task(&done).unwrap();
    // A task the store no longer has is ended once, its cost unknown, so
    // no later reopen walks the tasks for it.
    record.task_started(&TaskId("gone".to_string()), CreationStep::Panels);
    assert!(unit.service.spent_while_away(&mut record));
    assert_eq!(record.spend().total(), 5);
    assert!(record.spend().unknown());
    assert!(!record.spend().running());
    assert!(!unit.service.spent_while_away(&mut record), "nothing open");
    assert!(record.step(CreationStep::LiveView).is_none());
    // A store that can't be read settles nothing.
    record.task_started(&TaskId("later".to_string()), CreationStep::Panels);
    unit.rig.store.fail.set("load_tasks");
    assert!(!unit.service.spent_while_away(&mut record));
    assert!(record.spend().running());
}

#[test]
fn a_live_view_whose_coder_is_lost_fails_so_the_project_opens() {
    // Running with no coder recorded, and with one the store no longer
    // has: either way its step fails on reopen, and the set-up project is
    // not held on its card for good.
    let unrecorded = CreationRecord {
        tasks: Default::default(),
        spent: Default::default(),
        ..set_up_with_live_view()
    };
    for record in [unrecorded, set_up_with_live_view()] {
        let mut h = resumable(&record, &[], Vec::new()).start();
        h.send(Command::OpenConversation);
        h.next("the conversation", &|e| {
            matches!(e, Event::ConversationOpened { .. })
        });
        h.sync();
        assert_eq!(h.count(&|e| matches!(e, Event::CreationResumed { .. })), 0);
        let saved = h.rig.store.inner.load_creation().unwrap().unwrap();
        assert_eq!(
            saved.step(CreationStep::LiveView).map(|news| &news.state),
            Some(&StepState::Failed(LIVE_VIEW_LOST.to_string()))
        );
        assert!(!saved.live_view_open());
        h.stop();
    }
}

#[test]
fn a_live_view_whose_coder_cannot_be_read_fails_rather_than_runs_for_good() {
    // Nothing follows a coder whose task records can't be read (the
    // pick-up reads the same store), so its step would read running for
    // the whole session: on the card, and as setting up in hand in
    // `polywright chat`.
    let unit = Rig::new(Vec::new()).unit();
    let mut record = set_up_with_live_view();
    unit.rig.store.fail.set("load_tasks");
    assert!(unit.service.spent_while_away(&mut record));
    assert_eq!(
        record.step(CreationStep::LiveView).map(|news| &news.state),
        Some(&StepState::Failed(LIVE_VIEW_UNREAD.to_string()))
    );
    assert!(!record.live_view_open());
    // What its run cost is still open: a later reopen that can read the
    // store takes it, and the coder's end, if it still runs, says how it
    // ended.
    assert!(record.spend().running());
}

#[test]
fn a_live_view_coder_still_running_is_left_to_its_end() {
    let unit = Rig::new(Vec::new()).unit();
    let mut record = set_up_with_live_view();
    record.task_ended(
        &TaskId("v".to_string()),
        &Spend::default(),
        Default::default(),
    );
    let running = task("v", "coder", TaskStatus::Running { stage: None }, None);
    unit.rig.store.inner.save_task(&running).unwrap();
    assert!(!unit.service.spent_while_away(&mut record));
    assert!(record.live_view_open());
}

#[test]
fn a_sweep_that_cannot_be_saved_says_so() {
    let coder = landed("v", Some(1));
    let rig = resumable(&set_up_with_live_view(), &[coder], Vec::new());
    rig.store.fail.set("save_creation");
    let unit = rig.unit();
    assert!(unit.service.resume_creation().is_none());
    let events = unit.events();
    assert!(
        events.iter().any(|e| matches!(e, Event::Notice { text, .. }
            if text.starts_with("Could not save to .polywright/: "))),
        "{events:?}"
    );
}

/// An agent creator the backend refused at spawn, as the live run of
/// 2026-11-11 kept each of six: failed, a result with no cost, no run.
fn refused(id: &str) -> TaskRecord {
    let failed = TaskStatus::Failed {
        message: "the backend refused the request".to_string(),
    };
    let mut task = task(id, "agent_creator", failed, None);
    task.result = Some(TaskResult::default());
    task.never_launched = true;
    task
}

#[test]
fn a_setup_whose_agent_creators_were_refused_says_its_total_exactly() {
    // The live run of 2026-11-11: every call made was priced, and the six
    // refused agent creators still turned the total into "at least".
    let unit = Rig::new(Vec::new()).unit();
    let mut record = CreationRecord::default();
    record.task_started(&TaskId("a".to_string()), CreationStep::Agents);
    record.task_started(&TaskId("m".to_string()), CreationStep::DesignModel);
    unit.service.begin_record(record);
    unit.service.setup_task_spent(&refused("a"));
    unit.service
        .setup_task_spent(&ended("m", TaskStatus::Succeeded, Some(970_000)));
    let spend = last_spend(&unit.events());
    assert_eq!((spend.total(), spend.unknown()), (970_000, false));
    assert_eq!(spend.said(true).as_deref(), Some("Setup: $0.97"));
    // A run launched that said nothing of its cost still makes it a floor,
    // and so does a call made and not priced.
    let mut launched = CreationRecord::default();
    launched.task_started(&TaskId("a".to_string()), CreationStep::Agents);
    launched.task_started(&TaskId("s".to_string()), CreationStep::Scaffold);
    let unit = Rig::new(Vec::new()).unit();
    unit.service.begin_record(launched);
    unit.service.setup_task_spent(&refused("a"));
    let spend = last_spend(&unit.events());
    assert_eq!((spend.total(), spend.unknown()), (0, false));
    let mut said_nothing = ended("s", TaskStatus::Succeeded, None);
    said_nothing.result.as_mut().unwrap().priced_micros = 400;
    unit.service.setup_task_spent(&said_nothing);
    let spend = last_spend(&unit.events());
    assert_eq!((spend.total(), spend.unknown()), (400, true));
    // A start whose answer was lost has no run id either, and may have a
    // run spending: unknown.
    let mut unsure = CreationRecord::default();
    unsure.task_started(&TaskId("a".to_string()), CreationStep::Agents);
    let unit = Rig::new(Vec::new()).unit();
    unit.service.begin_record(unsure);
    let mut lost = refused("a");
    lost.never_launched = false;
    unit.service.setup_task_spent(&lost);
    assert!(last_spend(&unit.events()).unknown());
}
