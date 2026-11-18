//! Tasks across a restart: picked up again when the project opens, and left
//! to the backend when PolyWright closes.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::Ordering;

use polywright_backend::fake::FakeBackendCall;
use polywright_backend::{Interaction, InteractionAnswer, InteractionKind, TaskEvent};
use polywright_core::clock::Timestamp;
use polywright_core::conversation::{ConversationKind, MessageContent, Role};
use polywright_core::landing::Lander;
use polywright_core::store::{StateStore, TranscriptRecord};
use polywright_core::task::{TaskDisposition, TaskRecord, TaskResult, TaskStatus};
use polywright_core::worker::NoticeLevel;
use polywright_core::{
    ActivityId, ActivityOutcome, Command, ConversationId, Event, TaskAnswer, TaskId,
};
use polywright_testkit::wait_until;

use super::support::*;
use crate::conversation::new_message;
use crate::tasks::{LiveTask, ORPHANED};

fn record(
    id: &str,
    status: TaskStatus,
    run_id: Option<&str>,
    conversation: Option<&ConversationId>,
) -> TaskRecord {
    TaskRecord {
        id: TaskId(id.to_string()),
        conversation: conversation.cloned(),
        specialist: "coder".to_string(),
        title: format!("Task {id}"),
        instructions: "Do it".to_string(),
        constraints: Vec::new(),
        workdir: PathBuf::from(format!("/work/{id}")),
        branch: None,
        base: None,
        created_at: Timestamp::now(),
        status,
        run_id: run_id.map(str::to_string),
        result: None,
        disposition: TaskDisposition::Pending,
        sub_agents: 0,
        auto_approved: Vec::new(),
        landing: None,
        resolves: None,
        ambiguous: false,
        runs_as: None,
        inputs: Default::default(),
        refused: Default::default(),
        never_launched: false,
    }
}

fn running() -> TaskStatus {
    TaskStatus::Running { stage: None }
}

fn id(name: &str) -> TaskId {
    TaskId(name.to_string())
}

/// A rig whose store holds `records`, and a saved conversation `conv_main`.
fn rig(records: &[TaskRecord]) -> (Rig, ConversationId) {
    let rig = Rig::new(Vec::new());
    let main = ConversationId("conv_main".to_string());
    for saved in [
        TranscriptRecord::opened(ConversationKind::ProjectAgent),
        TranscriptRecord::Message {
            message: new_message(
                Role::User,
                MessageContent::Text {
                    text: "Make it blue".to_string(),
                },
            ),
        },
    ] {
        rig.store.inner.append_transcript(&main, &saved).unwrap();
    }
    for task in records {
        rig.store.inner.save_task(task).unwrap();
        rig.lander.open(&task.id).unwrap();
    }
    (rig, main)
}

fn updated(h: &mut Harness, what: &str, want: &dyn Fn(&TaskRecord) -> bool) -> TaskRecord {
    match h.next(what, &|e| matches!(e, Event::TaskUpdated(r) if want(r))) {
        Event::TaskUpdated(record) => *record,
        other => unreachable!("{other:?}"),
    }
}

fn activity(h: &mut Harness, label: &str) -> ActivityId {
    match h.next(
        "the task's activity",
        &|e| matches!(e, Event::ActivityStarted { label: shown, .. } if shown == label),
    ) {
        Event::ActivityStarted { id, .. } => id,
        other => unreachable!("{other:?}"),
    }
}

/// Open the conversation: the tasks left running are picked up first, so
/// task `a`'s activity starts before the conversation opens. Returns both.
/// What picking them up leads to comes from their watchers, which may get
/// there before the conversation opens: the next event waited for is
/// looked for from task `a`'s activity on, not from the conversation's.
fn open(h: &mut Harness) -> (ActivityId, ConversationId) {
    h.send(Command::OpenConversation);
    let a = activity(h, "coder: Task a");
    match h.peek("the conversation", &|e| {
        matches!(e, Event::ConversationOpened { .. })
    }) {
        Event::ConversationOpened { conversation, .. } => (a, conversation),
        other => unreachable!("{other:?}"),
    }
}

#[test]
fn tasks_left_running_are_followed_again_when_the_project_opens() {
    let main = ConversationId("conv_main".to_string());
    let (rig, _) = rig(&[
        record("a", running(), Some("run-1"), Some(&main)),
        record("b", TaskStatus::Queued, None, None),
        record("c", TaskStatus::Succeeded, Some("run-0"), Some(&main)),
    ]);
    let mut h = rig.start();
    let (a, conversation) = open(&mut h);
    assert_eq!(conversation, main);
    let backend = h.rig.backend.clone();
    wait_until("the run to be followed", &mut || {
        backend.followed() == vec![(id("a"), "run-1".to_string())]
    });

    // The one that never got a run fails, and keeps its workspace for
    // "Land anyway".
    let orphan = updated(&mut h, "the orphan to fail", &|r| {
        r.id == id("b")
            && r.status
                == TaskStatus::Failed {
                    message: ORPHANED.to_string(),
                }
    });
    assert_eq!(orphan.disposition, TaskDisposition::Pending);
    // PolyWright closed before Leviath confirmed a run: one may be
    // spending, so its cost is unknown, never nothing.
    assert!(!orphan.never_launched);
    assert!(orphan.run_spend().unpriced);
    assert!(h.rig.lander.find(&id("b")).is_some());
    assert!(h.rig.vcs.calls().is_empty());

    // The followed one's events are handled as for a new task.
    h.rig.backend.emit(
        &id("a"),
        TaskEvent::Status {
            task: id("a"),
            status: TaskStatus::Running {
                stage: Some("test".to_string()),
            },
        },
    );
    h.next("the stage", &|e| {
        matches!(e, Event::ActivityDoing { id, doing, .. }
            if *id == a && doing.stage.as_deref() == Some("test"))
    });
    h.rig.backend.emit(
        &id("a"),
        TaskEvent::NeedsInput {
            task: id("a"),
            interaction: Interaction {
                id: "i1".to_string(),
                kind: InteractionKind::Confirm,
                prompt: "Keep going?".to_string(),
                options: Vec::new(),
                tool: None,
                answer_options: Vec::new(),
                call: None,
            },
        },
    );
    h.next(
        "the request",
        &|e| matches!(e, Event::TaskNeedsInput { prompt, .. } if prompt == "Keep going?\nApprove answers \"yes\""),
    );
    h.send(Command::AnswerTask {
        task: id("a"),
        interaction: "i1".to_string(),
        answer: TaskAnswer::Allow { note: None },
    });
    updated(&mut h, "the task running again", &|r| {
        r.id == id("a") && r.status == running()
    });
    assert!(h.rig.backend.calls().contains(&FakeBackendCall::Answer {
        task: id("a"),
        interaction: "i1".to_string(),
        answer: InteractionAnswer::Approve,
    }));
    h.rig.backend.emit(
        &id("a"),
        TaskEvent::Finished {
            task: id("a"),
            status: TaskStatus::Succeeded,
            result: Some(TaskResult {
                summary: "Blue.".to_string(),
                ..TaskResult::default()
            }),
        },
    );
    let finished = updated(&mut h, "the finished task", &|r| {
        r.id == id("a") && r.status == TaskStatus::Succeeded
    });
    assert_eq!(finished.result.unwrap().changed_files, default_changes());
    h.message("the result in its conversation", &|c| {
        matches!(c, MessageContent::TaskFinished { task, summary, .. } if *task == id("a") && summary == "Blue.")
    });
    h.next("its activity's end", &|e| {
        *e == Event::ActivityFinished {
            id: a,
            outcome: ActivityOutcome::Succeeded,
        }
    });
    // Nothing waited for it in the conversation, so no turn runs.
    h.sync();
    assert_eq!(h.rig.reasoner.request_count(), 0);
    // Picked up once only.
    h.send(Command::LoadTasks);
    h.next("the tasks", &|e| matches!(e, Event::Tasks(_)));
    assert_eq!(h.rig.backend.followed().len(), 1);
    h.stop();
}

#[test]
fn the_task_list_picks_them_up_too() {
    let (rig, _) = rig(&[record("a", running(), Some("run-1"), None)]);
    let mut h = rig.start();
    h.send(Command::LoadTasks);
    h.next("the tasks", &|e| matches!(e, Event::Tasks(_)));
    let backend = h.rig.backend.clone();
    wait_until("the run to be followed", &mut || {
        backend.followed().len() == 1
    });
    h.send(Command::OpenConversation);
    h.next("the conversation", &|e| {
        matches!(e, Event::ConversationOpened { .. })
    });
    h.sync();
    assert_eq!(h.rig.backend.followed().len(), 1);
    h.stop();
}

/// Wait until Leviath could not be reached to follow task `a`, as activity
/// `activity`, and return the warning.
fn not_reached(h: &mut Harness, activity: ActivityId) -> String {
    h.next("its activity's end", &|e| {
        *e == Event::ActivityFinished {
            id: activity,
            outcome: ActivityOutcome::Failed {
                message: "Could not reconnect to Leviath: the backend is unavailable: lev is not \
                          running"
                    .to_string(),
            },
        }
    });
    match h.next("the warning", &|e| matches!(e, Event::Notice { .. })) {
        Event::Notice {
            level: NoticeLevel::Warning,
            text,
        } => text,
        other => unreachable!("{other:?}"),
    }
}

#[test]
fn a_run_leviath_cannot_be_reached_for_is_left_as_it_is_and_tried_again() {
    let elsewhere = ConversationId("conv_elsewhere".to_string());
    let left = record("a", running(), Some("run-1"), Some(&elsewhere));
    let (rig, main) = rig(std::slice::from_ref(&left));
    rig.backend.fail.set("follow");
    let mut h = rig.start();
    let (a, conversation) = open(&mut h);
    assert_eq!(conversation, main);
    assert_eq!(
        not_reached(&mut h, a),
        "Could not reconnect to Leviath to follow task \"Task a\"; it will be followed when \
         Leviath is reachable."
    );
    // Its record is left as it is: the run goes on in Leviath.
    h.sync();
    assert_eq!(h.count(&|e| matches!(e, Event::TaskUpdated(_))), 0);
    assert_eq!(h.rig.store.inner.load_tasks().unwrap(), vec![left.clone()]);

    // LoadTasks tries again; Leviath is still out of reach.
    h.send(Command::LoadTasks);
    let again = activity(&mut h, "coder: Task a");
    not_reached(&mut h, again);
    // LoadSetup tries again, and now it is reached.
    h.rig.backend.fail.clear("follow");
    h.send(Command::LoadSetup);
    let third = activity(&mut h, "coder: Task a");
    let backend = h.rig.backend.clone();
    wait_until("the third follow", &mut || backend.followed().len() == 3);
    h.rig.backend.emit(
        &id("a"),
        TaskEvent::Finished {
            task: id("a"),
            status: TaskStatus::Succeeded,
            result: None,
        },
    );
    updated(&mut h, "the finished task", &|r| {
        r.status == TaskStatus::Succeeded
    });
    h.next("its activity's end", &|e| {
        *e == Event::ActivityFinished {
            id: third,
            outcome: ActivityOutcome::Succeeded,
        }
    });
    // Its conversation is not open, so the result is only in its record.
    assert_eq!(h.count(&|e| matches!(e, Event::MessageAdded { .. })), 0);
    assert_eq!(h.rig.store.transcript(&elsewhere), Vec::new());
    // Nothing is left to try again.
    h.send(Command::LoadSetup);
    h.sync();
    assert_eq!(h.rig.backend.followed().len(), 3);
    h.stop();
}

#[test]
fn a_task_already_followed_is_not_picked_up_again() {
    let unit = Rig::new(Vec::new()).unit();
    let live = record("a", running(), Some("run-1"), None);
    unit.rig.store.inner.save_task(&live).unwrap();
    unit.service.state().tasks.insert(
        id("a"),
        LiveTask {
            record: live,
            activity: ActivityId(7),
            caller: None,
            scout: None,
            filing: false,
            interactions: BTreeMap::new(),
            stopping: false,
            doing: Default::default(),
            accepts: None,
            blueprint: None,
            waiting: None,
            resolving: false,
            confirmed: Vec::new(),
            asked: false,
            retry: crate::retired::Retry::Never,
        },
    );
    unit.service.resume_tasks();
    assert_eq!(unit.events(), Vec::new());
    assert!(unit.rig.backend.followed().is_empty());
}

#[test]
fn closing_leaves_a_task_whose_backend_lets_go_as_it_is() {
    let unit = Rig::new(Vec::new()).unit();
    let elsewhere = ConversationId("conv_elsewhere".to_string());
    let live = record("a", running(), Some("run-1"), Some(&elsewhere));
    unit.rig.store.inner.save_task(&live).unwrap();
    unit.service.state().tasks.insert(
        id("a"),
        LiveTask {
            record: live.clone(),
            activity: ActivityId(7),
            caller: None,
            scout: None,
            filing: false,
            interactions: BTreeMap::new(),
            stopping: false,
            doing: Default::default(),
            accepts: None,
            blueprint: None,
            waiting: None,
            resolving: false,
            confirmed: Vec::new(),
            asked: false,
            retry: crate::retired::Retry::Never,
        },
    );
    // Its conversation is not open: nothing to say there.
    unit.service.close();
    assert!(unit.service.closing.load(Ordering::SeqCst));
    let (sender, events) = std::sync::mpsc::channel();
    drop(sender);
    unit.service.follow_events(&id("a"), &events);
    assert_eq!(unit.events(), Vec::new());
    assert_eq!(unit.rig.store.inner.load_tasks().unwrap(), vec![live]);
    assert!(unit.service.state().tasks.contains_key(&id("a")));
}

/// The failure Leviath gives a run whose every submission was refused as
/// not JSON.
const EVERY_REFUSED_AS_NOT_JSON: &str = "the run finished without the final output it requires; \
    stage 'summary' submitted 9 times, every submission was refused; last refusal: [error] the \
    final output is not valid json: expected value at line 1 column 1";

/// Open the project again and pick up task `a`, left running, then end it
/// as failed with [`EVERY_REFUSED_AS_NOT_JSON`]: what its record then
/// says, and the rig after closing.
fn ended_refused(rig: Rig) -> (String, Rig) {
    let before = rig.backend.followed().len();
    let mut h = rig.start();
    h.send(Command::LoadTasks);
    let backend = h.rig.backend.clone();
    wait_until("the run to be followed", &mut || {
        backend.followed().len() > before
    });
    h.rig.backend.emit(
        &id("a"),
        TaskEvent::Finished {
            task: id("a"),
            status: TaskStatus::Failed {
                message: EVERY_REFUSED_AS_NOT_JSON.to_string(),
            },
            result: None,
        },
    );
    let failed = updated(&mut h, "the failed task", &|r| r.status.is_terminal());
    let TaskStatus::Failed { message } = failed.status else {
        unreachable!("{:?}", failed.status)
    };
    (message, h.stop())
}

#[test]
fn refused_submissions_are_kept_across_a_restart_and_name_the_fix() {
    let mut left = record("a", running(), Some("run-1"), None);
    // What its output stage declares, kept when it was dispatched.
    left.refused.fields = ["files".to_string()].into();
    let (rig, _) = rig(&[left]);
    let h = rig.start();
    h.send(Command::LoadTasks);
    let backend = h.rig.backend.clone();
    wait_until("the run to be followed", &mut || {
        backend.followed().len() == 1
    });
    // Its refused calls sent the schema's fields as arguments: kept on its
    // record as they come.
    h.rig.backend.emit(
        &id("a"),
        TaskEvent::SubmissionRefused {
            task: id("a"),
            keys: vec!["content".to_string(), "files".to_string()],
        },
    );
    wait_until("the refusal to be kept", &mut || {
        let saved = h.rig.store.inner.load_tasks().unwrap();
        saved[0].refused.keys.contains("files")
    });
    // PolyWright closes with the run going on in Leviath, and opens again:
    // the failure still names the fix.
    let (said, rig) = ended_refused(h.stop());
    assert!(
        said.contains(crate::refusals::FIELDS_AS_ARGUMENTS),
        "{said}"
    );
    // A record from before refusals were kept says only Leviath's words.
    let old = record("a", running(), Some("run-1"), None);
    rig.store.inner.save_task(&old).unwrap();
    let (said, _) = ended_refused(rig);
    assert!(
        !said.contains(crate::refusals::FIELDS_AS_ARGUMENTS),
        "{said}"
    );
    assert!(said.contains("every submission was refused"), "{said}");
}
