//! A specialist's tool approvals: answered with the scope the user chose,
//! and, while the user lets agents run commands without asking, allowed
//! without showing them. Only tool approvals: a specialist's questions and
//! the Project Agent's own one-way doors still go to the user.

use polywright_backend::fake::{FakeBackendCall, FakeTaskScript};
use polywright_backend::tools::{ASK_USER, DISPATCH_SPECIALIST};
use polywright_backend::{Interaction, InteractionAnswer, InteractionKind, TaskEvent};
use polywright_core::decision::AutonomyLevel;
use polywright_core::settings::UserSettings;
use polywright_core::setup::BackendStatus;
use polywright_core::{Command, Event, Subject, TaskAnswer, TaskId, TaskStatus, ToolCall};
use polywright_testkit::wait_until;

use super::support::*;

fn accepted() -> FakeTaskScript {
    FakeTaskScript::Events(vec![TaskEvent::Accepted {
        task: TaskId("ignored".to_string()),
        run_id: "run-1".to_string(),
    }])
}

/// A service whose Project Agent dispatches the coder, with the user's
/// `run_without_asking`; and the coder's task.
fn coding(run_without_asking: bool) -> (Harness, TaskId) {
    coding_with(UserSettings {
        run_without_asking,
        ..UserSettings::default()
    })
}

/// [`coding`], under these settings.
fn coding_with(settings: UserSettings) -> (Harness, TaskId) {
    let rig = Rig::with(
        vec![
            calls(vec![call(
                "work",
                DISPATCH_SPECIALIST,
                dispatch_args("coder"),
            )]),
            reply("Done."),
        ],
        vec![accepted()],
        BackendStatus::Ready {
            version: "lev 1.0".to_string(),
        },
    )
    .settings(settings);
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Make the accent nicer");
    let task = h.task_started();
    h.rig.backend.wait_started(1);
    (h, task)
}

/// A tool approval `id` for `tool`, offering every scope.
fn approval(id: &str, tool: Option<&str>) -> Interaction {
    Interaction {
        id: id.to_string(),
        kind: InteractionKind::ToolApproval,
        prompt: "Allow tool call?".to_string(),
        options: Vec::new(),
        tool: tool.map(str::to_string),
        call: None,
        answer_options: scopes(),
    }
}

/// A question `id` the specialist asks.
fn question(id: &str) -> Interaction {
    Interaction {
        id: id.to_string(),
        kind: InteractionKind::Choice,
        prompt: "Which file?".to_string(),
        options: vec!["a.js".to_string(), "b.js".to_string()],
        tool: None,
        answer_options: Vec::new(),
        call: None,
    }
}

fn ask(h: &Harness, task: &TaskId, interaction: Interaction) {
    h.rig.backend.emit(
        task,
        TaskEvent::NeedsInput {
            task: task.clone(),
            interaction,
        },
    );
}

fn answered(task: &TaskId, interaction: &str, answer: InteractionAnswer) -> FakeBackendCall {
    FakeBackendCall::Answer {
        task: task.clone(),
        interaction: interaction.to_string(),
        answer,
    }
}

fn option(id: &str) -> InteractionAnswer {
    InteractionAnswer::Option {
        id: id.to_string(),
        feedback: None,
    }
}

/// Wait until the backend has had `call`.
fn reaches(h: &Harness, call: &FakeBackendCall) {
    let backend = h.rig.backend.clone();
    wait_until("the answer to reach the backend", &mut || {
        backend.calls().contains(call)
    });
}

/// How many answers the backend had for `interaction`.
fn answers_to(h: &Harness, interaction: &str) -> usize {
    h.rig
        .backend
        .calls()
        .iter()
        .filter(|call| {
            matches!(call, FakeBackendCall::Answer { interaction: id, .. } if id == interaction)
        })
        .count()
}

fn shown(h: &mut Harness, interaction: &str) -> usize {
    h.count(&|e| matches!(e, Event::TaskNeedsInput { interaction: id, .. } if id == interaction))
}

#[test]
fn a_long_command_reaches_the_user_whole() {
    let (mut h, task) = coding(false);
    let command = (0..30)
        .map(|n| format!("echo step-{n:02} && sleep 1; true | cat"))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(command.chars().count() > 1000);
    let mut long = approval("i1", Some("shell: echo step-00 && sleep 1; true | cat ..."));
    long.call = Some(ToolCall {
        name: "shell".to_string(),
        arguments: command.clone(),
    });
    ask(&h, &task, long);
    let needs = h.next("the request", &|e| {
        matches!(e, Event::TaskNeedsInput { .. })
    });
    let Event::TaskNeedsInput { call, prompt, .. } = needs else {
        unreachable!()
    };
    let call = call.expect("the whole call");
    assert_eq!(
        (call.name.as_str(), call.arguments.as_str()),
        ("shell", command.as_str())
    );
    // The prompt keeps the summary; the dialog's reading takes the whole.
    assert!(prompt.contains("shell: echo step-00"), "{prompt}");
}

#[test]
fn each_scope_reaches_the_backend_by_its_word_with_the_options_shown() {
    let (mut h, task) = coding(false);
    ask(&h, &task, approval("i1", Some("shell: npm test")));
    let needs = h.next("the request", &|e| {
        matches!(e, Event::TaskNeedsInput { .. })
    });
    let Event::TaskNeedsInput { options, .. } = needs else {
        unreachable!()
    };
    assert_eq!(options, scopes());
    h.send(Command::AnswerTask {
        task: task.clone(),
        interaction: "i1".to_string(),
        answer: TaskAnswer::option("allow-stage"),
    });
    reaches(&h, &answered(&task, "i1", option("allow-stage")));
    h.next(
        "the running task",
        &|e| matches!(e, Event::TaskUpdated(r) if r.status == TaskStatus::Running { stage: None }),
    );

    // An answer the request does not offer is refused, and it still waits.
    let mut once_only = approval("i2", Some("shell: npm i"));
    once_only.answer_options.truncate(1);
    ask(&h, &task, once_only);
    h.next(
        "the second request",
        &|e| matches!(e, Event::TaskNeedsInput { interaction, .. } if interaction == "i2"),
    );
    h.send(Command::AnswerTask {
        task: task.clone(),
        interaction: "i2".to_string(),
        answer: TaskAnswer::option("allow-run"),
    });
    assert!(
        h.refused(&Subject::Task(task.clone()))
            .contains("“allow-run”")
    );
    assert_eq!(answers_to(&h, "i2"), 0);

    // A refusal with a note goes as deny-feedback; the backend fails to
    // take it, and the request waits for another answer.
    ask(&h, &task, approval("i3", Some("shell: rm -rf build")));
    h.next(
        "the third request",
        &|e| matches!(e, Event::TaskNeedsInput { interaction, .. } if interaction == "i3"),
    );
    h.rig.backend.fail.set("answer");
    let deny = TaskAnswer::Deny {
        note: Some("keep the build".to_string()),
    };
    h.send(Command::AnswerTask {
        task: task.clone(),
        interaction: "i3".to_string(),
        answer: deny.clone(),
    });
    assert!(
        h.refused(&Subject::Task(task.clone()))
            .starts_with("Could not pass your answer")
    );
    h.rig.backend.fail.clear("answer");
    h.send(Command::AnswerTask {
        task: task.clone(),
        interaction: "i3".to_string(),
        answer: deny,
    });
    let feedback = InteractionAnswer::Option {
        id: "deny-feedback".to_string(),
        feedback: Some("keep the build".to_string()),
    };
    reaches(&h, &answered(&task, "i3", feedback));
    h.stop();
}

#[test]
fn tool_approvals_are_allowed_quietly_while_the_user_lets_agents_run_without_asking() {
    let (mut h, task) = coding(true);
    // Waiting on the user, as Leviath reports it, then the request.
    h.rig.backend.emit(
        &task,
        TaskEvent::Status {
            task: task.clone(),
            status: TaskStatus::NeedsAttention {
                reason: "Waiting for approval to run a tool".to_string(),
            },
        },
    );
    ask(&h, &task, approval("i1", Some("shell: npm test")));
    reaches(&h, &answered(&task, "i1", option("allow-run")));
    let updated = h.next(
        "the record of the allowed call",
        &|e| matches!(e, Event::TaskUpdated(r) if !r.auto_approved.is_empty()),
    );
    let Event::TaskUpdated(record) = updated else {
        unreachable!()
    };
    assert_eq!(record.auto_approved, ["shell: npm test"]);
    assert_eq!(record.status, TaskStatus::Running { stage: None });
    h.next("the activity", &|e| {
        matches!(e, Event::ActivityUpdated { detail, .. }
            if detail == "Allowed without asking: shell: npm test")
    });

    // One without a tool line, from a backend that lists no answers, is
    // allowed once, and named by its prompt; the task keeps its stage.
    let mut bare = approval("i2", None);
    bare.answer_options.clear();
    ask(&h, &task, bare);
    reaches(&h, &answered(&task, "i2", InteractionAnswer::Approve));
    h.next(
        "the second record",
        &|e| matches!(e, Event::TaskUpdated(r) if r.auto_approved.len() == 2),
    );

    // A question is still the user's.
    ask(&h, &task, question("q1"));
    h.next(
        "the question",
        &|e| matches!(e, Event::TaskNeedsInput { interaction, .. } if interaction == "q1"),
    );

    // An answer the backend does not take: the user is asked after all.
    h.rig.backend.fail.set("answer");
    ask(&h, &task, approval("i3", Some("shell: npm i")));
    h.next(
        "the request, shown after all",
        &|e| matches!(e, Event::TaskNeedsInput { interaction, .. } if interaction == "i3"),
    );
    h.rig.backend.fail.clear("answer");

    // Turned off, approvals are shown again.
    h.send(Command::SetRunWithoutAsking(false));
    assert!(!h.setup().run_without_asking);
    ask(&h, &task, approval("i4", Some("shell: npm run build")));
    h.next(
        "the fourth request",
        &|e| matches!(e, Event::TaskNeedsInput { interaction, .. } if interaction == "i4"),
    );
    for allowed in ["i1", "i2"] {
        assert_eq!(shown(&mut h, allowed), 0, "{allowed} was never shown");
    }
    assert_eq!(answers_to(&h, "q1"), 0);
    assert_eq!(answers_to(&h, "i4"), 0);
    h.stop();
}

#[test]
fn allowing_everything_answers_the_approvals_running_tasks_wait_on_once() {
    let (mut h, task) = coding(false);
    ask(&h, &task, approval("i1", Some("shell: npm test")));
    ask(&h, &task, question("q1"));
    ask(&h, &task, approval("i2", Some("shell: npm run lint")));
    h.until("the three requests", &|seen| {
        seen.iter()
            .filter(|e| matches!(e, Event::TaskNeedsInput { .. }))
            .count()
            == 3
    });
    // What the dialog sends: this request for the rest of the task, then
    // the setting.
    h.send(Command::AnswerTask {
        task: task.clone(),
        interaction: "i1".to_string(),
        answer: TaskAnswer::option("allow-run"),
    });
    h.send(Command::SetRunWithoutAsking(true));
    assert!(h.setup().run_without_asking);
    reaches(&h, &answered(&task, "i1", option("allow-run")));
    reaches(&h, &answered(&task, "i2", option("allow-run")));
    // Among every event so far: the record can come before the setup report
    // read above, which moves `next` past it.
    h.until("the record of the allowed call", &|seen| {
        seen.iter().any(
            |e| matches!(e, Event::TaskUpdated(r) if r.auto_approved == ["shell: npm run lint"]),
        )
    });
    h.sync();
    assert_eq!(answers_to(&h, "i1"), 1, "answered once");
    assert_eq!(answers_to(&h, "q1"), 0, "a question is still the user's");
    h.stop();
}

#[test]
fn the_project_agent_s_own_one_way_doors_are_never_allowed_without_asking() {
    let rig = Rig::new(vec![calls(vec![call(
        "q",
        ASK_USER,
        ask_args("Which accent colour?"),
    )])])
    .settings(UserSettings {
        run_without_asking: true,
        ..UserSettings::default()
    });
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Start a project");
    let asked = h.question();
    assert_eq!(asked.prompt, "Which accent colour?");
    h.turn_finished();
    // The question waits for the user: nothing answers it, and the Project
    // Agent's turn has ended without it.
    h.sync();
    assert_eq!(h.rig.reasoner.request_count(), 1);
    assert!(
        h.rig
            .backend
            .calls()
            .iter()
            .all(|call| !matches!(call, FakeBackendCall::Answer { .. }))
    );
    h.stop();
}

#[test]
fn autonomous_runs_commands_that_stay_in_the_workspace_and_asks_about_the_rest() {
    let autonomous = UserSettings {
        autonomy: AutonomyLevel::Autonomous,
        ..UserSettings::default()
    };
    let (mut h, task) = coding_with(autonomous);
    // A build in the workspace is allowed once, never for the rest of the
    // task, so the next command is read again.
    ask(
        &h,
        &task,
        approval("i1", Some("shell: cmake --build build")),
    );
    reaches(&h, &answered(&task, "i1", option("allow")));
    h.next(
        "the record of the allowed build",
        &|e| matches!(e, Event::TaskUpdated(r) if r.auto_approved == ["shell: cmake --build build"]),
    );
    // A backend that lists no answers takes a plain approval.
    let mut bare = approval("i2", Some("shell: ./export.sh"));
    bare.answer_options.clear();
    ask(&h, &task, bare);
    reaches(&h, &answered(&task, "i2", InteractionAnswer::Approve));
    // Doors that cannot be undone, and anything that is not the shell, ask.
    for (id, tool) in [
        ("i3", Some("shell: git push origin main")),
        ("i4", Some("shell: rm -rf /Users/me/Documents")),
        ("i5", Some("write_file: ../outside.txt")),
        ("i6", None),
    ] {
        ask(&h, &task, approval(id, tool));
        h.next(
            "the request, shown",
            &|e| matches!(e, Event::TaskNeedsInput { interaction, .. } if interaction == id),
        );
        assert_eq!(answers_to(&h, id), 0);
    }
    // The agent hears the rules.
    h.stop();
}

#[test]
fn balanced_still_asks_before_every_command() {
    // Guide me asks before a task even starts; the policy tests cover it.
    let (mut h, task) = coding_with(UserSettings {
        autonomy: AutonomyLevel::Balanced,
        ..UserSettings::default()
    });
    ask(&h, &task, approval("i1", Some("shell: npm test")));
    h.next(
        "the request, shown",
        &|e| matches!(e, Event::TaskNeedsInput { interaction, .. } if interaction == "i1"),
    );
    assert_eq!(answers_to(&h, "i1"), 0);
    h.stop();
}

fn settle(h: &Harness, task: &TaskId, interaction: &str) {
    h.rig.backend.emit(
        task,
        TaskEvent::InputSettled {
            task: task.clone(),
            interaction: interaction.to_string(),
        },
    );
}

#[test]
fn sub_agents_asking_at_once_are_shown_one_after_another_and_a_settled_one_goes() {
    let (mut h, task) = coding(false);
    // Two workers ask at once; the later shows.
    ask(&h, &task, approval("w1", Some("shell: command -v node")));
    ask(&h, &task, approval("w2", Some("shell: npm test")));
    h.next(
        "the second request",
        &|e| matches!(e, Event::TaskNeedsInput { interaction, .. } if interaction == "w2"),
    );
    // Answered here: the other is shown next.
    h.send(Command::AnswerTask {
        task: task.clone(),
        interaction: "w2".to_string(),
        answer: TaskAnswer::option("allow"),
    });
    reaches(&h, &answered(&task, "w2", option("allow")));
    h.next(
        "the first request, shown again",
        &|e| matches!(e, Event::TaskNeedsInput { interaction, .. } if interaction == "w1"),
    );
    // Its answer is already gone when Leviath says it settled: nothing more.
    settle(&h, &task, "w2");
    // Answered elsewhere: its prompt goes and the task runs again.
    settle(&h, &task, "w1");
    h.next(
        "the running task",
        &|e| matches!(e, Event::TaskUpdated(r) if r.status == TaskStatus::Running { stage: None }),
    );
    assert_eq!(answers_to(&h, "w1"), 0);
    // The backend saying the task runs leaves a waiting request shown;
    // settled, the task runs again.
    ask(&h, &task, approval("w3", Some("shell: npm i")));
    h.next(
        "the third request",
        &|e| matches!(e, Event::TaskNeedsInput { interaction, .. } if interaction == "w3"),
    );
    let write = || TaskStatus::Running {
        stage: Some("write".to_string()),
    };
    h.rig.backend.emit(
        &task,
        TaskEvent::Status {
            task: task.clone(),
            status: write(),
        },
    );
    h.next(
        "the task, still waiting",
        &|e| matches!(e, Event::TaskUpdated(r) if matches!(r.status, TaskStatus::NeedsAttention { .. })),
    );
    settle(&h, &task, "w3");
    h.next(
        "the task, running again",
        &|e| matches!(e, Event::TaskUpdated(r) if r.status == TaskStatus::Running { stage: None }),
    );
    h.stop();
}

#[test]
fn a_waiting_request_stays_shown_while_a_sibling_is_allowed_or_the_task_moves_on() {
    let (mut h, task) = coding_with(UserSettings {
        autonomy: AutonomyLevel::Autonomous,
        ..UserSettings::default()
    });
    // A asks a one-way action: shown.
    ask(&h, &task, approval("a", Some("shell: git push")));
    h.next(
        "the one-way request",
        &|e| matches!(e, Event::TaskNeedsInput { interaction, .. } if interaction == "a"),
    );
    // B, another worker's, stays in the workspace: allowed unasked. A
    // still waits, so the task still needs attention.
    ask(&h, &task, approval("b", Some("shell: npm test")));
    reaches(&h, &answered(&task, "b", option("allow")));
    let allowed = h.next(
        "the record of the allowed call",
        &|e| matches!(e, Event::TaskUpdated(r) if !r.auto_approved.is_empty()),
    );
    let Event::TaskUpdated(record) = allowed else {
        unreachable!()
    };
    assert!(
        matches!(&record.status, TaskStatus::NeedsAttention { reason } if reason.contains("git push")),
        "{:?}",
        record.status
    );
    // Nor does the backend saying it runs, or moving to another stage.
    h.rig.backend.emit(
        &task,
        TaskEvent::Status {
            task: task.clone(),
            status: TaskStatus::Running {
                stage: Some("write".to_string()),
            },
        },
    );
    let moved = h.next("the task's record", &|e| matches!(e, Event::TaskUpdated(_)));
    let Event::TaskUpdated(record) = moved else {
        unreachable!()
    };
    assert!(
        matches!(record.status, TaskStatus::NeedsAttention { .. }),
        "{:?}",
        record.status
    );
    // A is still answerable.
    h.send(Command::AnswerTask {
        task: task.clone(),
        interaction: "a".to_string(),
        answer: TaskAnswer::option("allow"),
    });
    reaches(&h, &answered(&task, "a", option("allow")));
    h.next(
        "the running task",
        &|e| matches!(e, Event::TaskUpdated(r) if r.status == TaskStatus::Running { stage: None }),
    );
    h.stop();
}

#[test]
fn a_read_past_the_workspace_is_a_one_way_door_and_says_so() {
    let (mut h, task) = coding(false);
    ask(&h, &task, approval("r", Some("read_file: /etc/passwd")));
    let shown = h.next(
        "the request",
        &|e| matches!(e, Event::TaskNeedsInput { interaction, .. } if interaction == "r"),
    );
    let Event::TaskNeedsInput { prompt, door, .. } = shown else {
        unreachable!()
    };
    assert_eq!(door, polywright_core::decision::Door::OneWay);
    assert!(prompt.contains(crate::policy::READS_OUTSIDE), "{prompt}");
    h.stop();
}
