//! Asking the user when it matters: the Project Agent asks about an unclear
//! request before it dispatches anything, and a specialist's own question
//! reaches the user, waits for them however long it takes, and carries
//! their answer back.

use polywright_backend::fake::{FakeBackendCall, FakeTaskScript};
use polywright_backend::tools::{ASK_USER, CHECK_ENVIRONMENT, DISPATCH_SPECIALIST, LIST_DIR};
use polywright_backend::{Interaction, InteractionAnswer, InteractionKind, TaskEvent};
use polywright_core::conversation::{Answer, MessageContent};
use polywright_core::decision::{DecisionCategory, Door};
use polywright_core::settings::UserSettings;
use polywright_core::setup::BackendStatus;
use polywright_core::store::StateStore;
use polywright_core::{Command, Event, TaskAnswer, TaskId, TaskStatus};
use polywright_testkit::wait_until;
use serde_json::json;

use super::designer::with_designer;
use super::support::*;
use crate::panels::PANEL_DESIGNER;

/// The Project Agent's question about deploying from a panel: a one-way
/// door, so it is asked whatever the user's autonomy.
fn deploy_question() -> serde_json::Value {
    json!({
        "question": "Which AWS account should the panel deploy to, and may its button deploy \
                     on its own?",
        "options": [
            {"label": "Show status only", "description": "The panel shows deploys; nothing runs from it."},
            {"label": "Deploy to staging", "description": "Its button deploys to the staging account."}
        ],
        "door": "one_way",
        "category": "external",
        "impact": "high"
    })
}

#[test]
fn an_unclear_panel_request_gets_a_question_before_any_dispatch() {
    let designer = json!({
        "specialist": PANEL_DESIGNER,
        "title": "Deploys on the releases panel",
        "task": "Have the releases panel show the staging deploys; the user chose status \
                 only, so it runs nothing.",
    });
    let rig = super::designer::with_panel;
    let rig = rig(
        with_designer(Rig::new(vec![
            // Information first: the user's setup and the panels there are.
            calls(vec![
                call("env", CHECK_ENVIRONMENT, json!({})),
                call("panels", LIST_DIR, json!({"path": "."})),
            ]),
            calls(vec![call("ask", ASK_USER, deploy_question())]),
            calls(vec![call("go", DISPATCH_SPECIALIST, designer)]),
            reply("Started the deploy panel."),
        ])),
        "releases",
        "Releases",
    )
    // Even a user who lets agents decide everything is asked a one-way door.
    .settings(UserSettings {
        autonomy: polywright_core::decision::AutonomyLevel::Autonomous,
        run_without_asking: true,
        ..UserSettings::default()
    });
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "make the releases panel deploy to AWS");
    let question = h.question();
    assert_eq!(question.door, Door::OneWay);
    assert_eq!(question.category, DecisionCategory::External);
    assert_eq!(question.options.len(), 2);
    assert_eq!(question.recommended, None, "nothing points to either");
    // Its turn read the setup and the panels before asking.
    let first = h.requests(2);
    assert!(!result_of(&first[1], "env").1, "the environment was read");
    assert!(!result_of(&first[1], "panels").1, "the project was read");
    // Nothing is dispatched while the question is open, however long.
    h.turn_finished();
    h.sync();
    assert!(h.rig.backend.started().is_empty());
    assert_eq!(h.rig.reasoner.request_count(), 2);

    h.send(Command::AnswerQuestion {
        conversation: conversation.clone(),
        question: question.id,
        answer: Answer::Option(0),
    });
    let task = h.task_started();
    let request = &h.rig.backend.wait_started(1)[0];
    assert_eq!(request.task, task);
    assert_eq!(request.specialist, PANEL_DESIGNER);
    assert!(request.instructions.contains("status only"));
    // The answer reached the Project Agent before it dispatched.
    let asked = h.requests(3);
    let (answer, is_error) = result_of(&asked[2], "ask");
    assert!(!is_error);
    assert!(answer.contains("Show status only"), "{answer}");
    h.message("the reply", &|c| {
        *c == MessageContent::Text {
            text: "Started the deploy panel.".to_string(),
        }
    });
    h.stop();
}

/// A service whose Project Agent dispatches the coder, which is accepted;
/// the user lets agents run commands without asking.
fn coding() -> (Harness, TaskId) {
    let rig = Rig::with(
        vec![
            calls(vec![call(
                "work",
                DISPATCH_SPECIALIST,
                dispatch_args("coder"),
            )]),
            reply("Started."),
        ],
        vec![FakeTaskScript::Events(vec![TaskEvent::Accepted {
            task: TaskId("ignored".to_string()),
            run_id: "run-1".to_string(),
        }])],
        BackendStatus::Ready {
            version: "lev 1.0".to_string(),
        },
    )
    .settings(UserSettings {
        run_without_asking: true,
        ..UserSettings::default()
    });
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Store the todos");
    let task = h.task_started();
    h.rig.backend.wait_started(1);
    (h, task)
}

/// The coder's question: which database, a one-way door.
fn database() -> Interaction {
    Interaction {
        id: "q-db".to_string(),
        kind: InteractionKind::Choice,
        prompt: "Which database should the todos live in?".to_string(),
        options: vec![
            "SQLite, in a file beside the app".to_string(),
            "Postgres, as a service".to_string(),
        ],
        tool: None,
        answer_options: Vec::new(),
        call: None,
    }
}

/// The next time the task needs the user.
fn needs_you(h: &mut Harness) -> (String, String, Door) {
    match h.next("the question", &|e| {
        matches!(e, Event::TaskNeedsInput { .. })
    }) {
        Event::TaskNeedsInput {
            interaction,
            prompt,
            door,
            ..
        } => (interaction, prompt, door),
        other => unreachable!("{other:?}"),
    }
}

/// How many answers the backend had.
fn answers(h: &Harness) -> usize {
    h.rig
        .backend
        .calls()
        .iter()
        .filter(|call| matches!(call, FakeBackendCall::Answer { .. }))
        .count()
}

#[test]
fn a_specialist_s_choice_reaches_the_user_and_their_answer_reaches_it() {
    let (mut h, task) = coding();
    h.rig.backend.emit(
        &task,
        TaskEvent::NeedsInput {
            task: task.clone(),
            interaction: database(),
        },
    );
    let (interaction, prompt, door) = needs_you(&mut h);
    assert_eq!(interaction, "q-db");
    assert_eq!(door, Door::OneWay);
    // Every option is on the question, one per line.
    assert!(
        prompt.starts_with(
            "Which database should the todos live in?\nOptions:\n- SQLite, in a file beside the \
             app\n- Postgres, as a service\n"
        ),
        "{prompt}"
    );
    // The card says the task needs the user; nothing answers for them, even
    // though they let agents run commands without asking.
    h.sync();
    let record = h.rig.store.inner.load_tasks().unwrap();
    assert!(
        matches!(&record[0].status, TaskStatus::NeedsAttention { reason } if reason.starts_with("Which database")),
        "{:?}",
        record[0].status
    );
    assert_eq!(answers(&h), 0);

    // They choose the second option, and the specialist gets exactly that.
    h.send(Command::AnswerTask {
        task: task.clone(),
        interaction: interaction.clone(),
        answer: TaskAnswer::Choose {
            option: "Postgres, as a service".to_string(),
        },
    });
    let backend = h.rig.backend.clone();
    let delivered = FakeBackendCall::Answer {
        task: task.clone(),
        interaction,
        answer: InteractionAnswer::Choice("Postgres, as a service".to_string()),
    };
    wait_until("the answer to reach the specialist", &mut || {
        backend.calls().contains(&delivered)
    });
    h.stop();
}

#[test]
fn a_question_nobody_answers_waits_and_the_task_can_still_be_stopped() {
    let (mut h, task) = coding();
    let words = Interaction {
        id: "q-name".to_string(),
        kind: InteractionKind::FreeText,
        prompt: "What should the app be called?".to_string(),
        options: Vec::new(),
        tool: None,
        answer_options: Vec::new(),
        call: None,
    };
    h.rig.backend.emit(
        &task,
        TaskEvent::NeedsInput {
            task: task.clone(),
            interaction: words,
        },
    );
    needs_you(&mut h);
    // However long it waits, nothing answers it and the task stays put.
    for _ in 0..3 {
        h.sync();
    }
    assert_eq!(answers(&h), 0);
    let record = h.rig.store.inner.load_tasks().unwrap();
    assert!(matches!(
        record[0].status,
        TaskStatus::NeedsAttention { .. }
    ));
    // Stop still reaches the run.
    h.send(Command::StopTask(task.clone()));
    let backend = h.rig.backend.clone();
    let cancelled = FakeBackendCall::Cancel(task.clone());
    wait_until("the stop to reach the backend", &mut || {
        backend.calls().contains(&cancelled)
    });
    assert_eq!(answers(&h), 0);
    h.stop();
}
