//! Telling a running task something, end to end: the Project Agent's
//! message_task (delivered, refused by the task's step, or too late), the
//! user's "Tell this task…", and what task_status says of a running task.

use polywright_backend::fake::FakeBackendCall;
use polywright_backend::tools::{MESSAGE_TASK, TASK_STATUS};
use polywright_backend::{BackendError, TaskEvent};
use polywright_core::clock::Timestamp;
use polywright_core::store::StateStore;
use polywright_core::task::{TaskDisposition, TaskRecord, TaskStatus};
use polywright_core::{Command, Event, MessageDelivery, Subject, TaskId};
use polywright_testkit::wait_until;
use serde_json::json;

use super::support::*;
use super::task_tools::{ask, card, finish, running};

fn told(task: &TaskId, text: &str, delivery: MessageDelivery) -> Event {
    Event::TaskMessaged {
        task: task.clone(),
        text: text.to_string(),
        delivery,
    }
}

fn tell(id: &str, task: &TaskId, message: &str) -> polywright_backend::TurnItem {
    call(
        id,
        MESSAGE_TASK,
        json!({"task": task.0, "message": message}),
    )
}

#[test]
fn message_task_delivers_or_says_why_it_could_not() {
    let (mut h, task) = running(Rig::new(Vec::new()));
    h.rig
        .backend
        .inner
        .on_send_message(Ok(MessageDelivery::Delivered))
        .on_send_message(Ok(MessageDelivery::NotTaking))
        .on_send_message(Err(BackendError::Transport("reset".to_string())));
    let got = ask(&mut h, vec![tell("t1", &task, "use port 3000 instead")]);
    assert_eq!(
        got[0],
        (
            format!(
                "Told “Make it blue” [{}]. Its agents read the message on their next turn, and \
                 the task goes on with the change.",
                task.0
            ),
            false
        )
    );
    assert!(h.rig.backend.calls().contains(&FakeBackendCall::Message {
        task: task.clone(),
        text: "use port 3000 instead".to_string(),
        attachments: Vec::new(),
    }));
    h.until("the delivery and the task's activity", &|seen| {
        seen.contains(&told(&task, "use port 3000 instead", MessageDelivery::Delivered))
            && seen.iter().any(|e| {
                matches!(e, Event::ActivityUpdated { detail, .. } if detail == "Told: use port 3000 instead")
            })
    });

    // Its step does not take messages: said, and shown, but not told.
    let got = ask(&mut h, vec![tell("t2", &task, "and dark mode")]);
    assert!(got[0].1);
    assert!(
        got[0].0.starts_with("“Make it blue” [task_")
            && got[0].0.contains("is on a step that doesn't take messages"),
        "{}",
        got[0].0
    );
    h.until("the refusal shown on the task", &|seen| {
        seen.contains(&told(&task, "and dark mode", MessageDelivery::NotTaking))
    });

    // The backend cannot be reached.
    let got = ask(&mut h, vec![tell("t3", &task, "hello")]);
    assert_eq!(
        got[0],
        (
            "Could not send the message to “Make it blue”: could not reach the backend: reset"
                .to_string(),
            true
        )
    );

    // Too late: it has finished.
    finish(&h, &task, TaskStatus::Succeeded, "Blue.");
    card(&mut h, &task);
    let got = ask(
        &mut h,
        vec![
            tell("t4", &task, "one more thing"),
            tell("t5", &TaskId("task_gone".to_string()), "hi"),
        ],
    );
    assert!(got[0].1);
    assert!(
        got[0].0.ends_with(
            "has already finished, so it wasn't told. Use follow_up_task to build on what it did."
        ),
        "{}",
        got[0].0
    );
    assert!(
        got[1].0.starts_with("There is no task [task_gone]."),
        "{}",
        got[1].0
    );
    h.until("the late message shown on the task", &|seen| {
        seen.contains(&told(&task, "one more thing", MessageDelivery::Finished))
    });
    let sent = h
        .rig
        .backend
        .calls()
        .iter()
        .filter(|call| matches!(call, FakeBackendCall::Message { .. }))
        .count();
    assert_eq!(sent, 3, "a finished task is not messaged");
    h.stop();
}

/// A task record that is not running in this session.
fn unfollowed() -> TaskRecord {
    TaskRecord {
        id: TaskId("task_far".to_string()),
        conversation: None,
        specialist: "coder".to_string(),
        title: "Far away".to_string(),
        instructions: String::new(),
        constraints: Vec::new(),
        workdir: "/work/far".into(),
        branch: None,
        base: None,
        created_at: Timestamp::now(),
        status: TaskStatus::Running { stage: None },
        run_id: Some("run-far".to_string()),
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

#[test]
fn a_task_this_session_does_not_follow_cannot_be_told() {
    let (mut h, _task) = running(Rig::new(Vec::new()));
    h.rig.store.inner.save_task(&unfollowed()).unwrap();
    let far = TaskId("task_far".to_string());
    let got = ask(&mut h, vec![tell("t1", &far, "hello")]);
    assert_eq!(
        got[0],
        (
            "PolyWright isn't following “Far away” [task_far] right now, so a message can't \
             reach it."
                .to_string(),
            true
        )
    );
    h.rig.store.fail.set("load_tasks");
    let got = ask(&mut h, vec![tell("t2", &far, "hello")]);
    assert!(
        got[0].0.starts_with("Could not read the task records: "),
        "{}",
        got[0].0
    );
    h.stop();
}

#[test]
fn the_user_s_tell_this_task_reaches_its_run_or_is_refused() {
    let (mut h, task) = running(Rig::new(Vec::new()));
    h.send(Command::MessageTask {
        task: task.clone(),
        text: "use port 3000 instead".to_string(),
    });
    h.next("the delivery", &|e| {
        *e == told(&task, "use port 3000 instead", MessageDelivery::Delivered)
    });
    h.rig
        .backend
        .inner
        .on_send_message(Err(BackendError::Transport("reset".to_string())));
    h.send(Command::MessageTask {
        task: task.clone(),
        text: "hello".to_string(),
    });
    assert_eq!(
        h.refused(&Subject::Task(task.clone())),
        "Could not send the message to “Make it blue”: could not reach the backend: reset"
    );
    // Once it has finished, the user hears it was too late.
    finish(&h, &task, TaskStatus::Succeeded, "Blue.");
    card(&mut h, &task);
    h.send(Command::MessageTask {
        task: task.clone(),
        text: "late".to_string(),
    });
    h.next("the late message", &|e| {
        *e == told(&task, "late", MessageDelivery::Finished)
    });
    h.stop();
}

#[test]
fn task_status_says_whether_a_running_task_takes_messages_and_what_it_wrote() {
    let (mut h, task) = running(Rig::new(Vec::new()));
    let takes = |accepts| {
        h.rig.backend.emit(
            &task,
            TaskEvent::Messages {
                task: task.clone(),
                accepts,
            },
        );
    };
    takes(Some(false));
    h.next("the task closed to messages", &|e| {
        *e == Event::TaskTakesMessages {
            task: task.clone(),
            accepts: Some(false),
        }
    });
    h.rig
        .backend
        .inner
        .on_progress(Ok(
            "  Wrote preview.html\nChecking it renders \n".to_string()
        ))
        .on_progress(Err(BackendError::Transport("reset".to_string())));
    let got = ask(
        &mut h,
        vec![call("s1", TASK_STATUS, json!({"task": task.0}))],
    );
    assert!(
        got[0].0.ends_with(
            "It was asked: Change the accent colour to blue\nThe step it is on doesn't take \
             messages.\nLately it wrote:\nWrote preview.html\nChecking it renders"
        ),
        "{}",
        got[0].0
    );
    let takes = |accepts| {
        h.rig.backend.emit(
            &task,
            TaskEvent::Messages {
                task: task.clone(),
                accepts,
            },
        );
    };
    takes(Some(true));
    h.next("the task open to messages", &|e| {
        *e == Event::TaskTakesMessages {
            task: task.clone(),
            accepts: Some(true),
        }
    });
    // What it wrote cannot be read: the rest still is.
    let got = ask(
        &mut h,
        vec![call("s2", TASK_STATUS, json!({"task": task.0}))],
    );
    assert!(
        got[0]
            .0
            .ends_with("\nIt takes messages now: message_task reaches it."),
        "{}",
        got[0].0
    );
    let backend = h.rig.backend.clone();
    wait_until("both reads", &mut || {
        backend
            .calls()
            .iter()
            .filter(|call| **call == FakeBackendCall::Progress(task.clone()))
            .count()
            == 2
    });
    h.stop();
}

#[test]
fn a_task_that_ended_meanwhile_is_still_said_to_take_messages_or_not() {
    let unit = Rig::new(Vec::new()).unit();
    let gone = TaskId("task_gone".to_string());
    unit.service.takes_messages(&gone, Some(true));
    assert_eq!(
        unit.events(),
        vec![Event::TaskTakesMessages {
            task: gone,
            accepts: Some(true),
        }]
    );
}
