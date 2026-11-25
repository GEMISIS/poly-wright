use polywright_core::conversation::{Answer, ConversationKind, CreatorMode, MessageContent, Role};
use polywright_core::decision::{DecidedBy, DecisionCategory, DecisionStatus, Door, Impact};
use polywright_core::setup::BackendStatus;
use polywright_core::task::AnswerChoice;
use polywright_core::task::{COVERS_ONLY, ONLY_ONCE, TaskResult};
use polywright_core::{ActivityId, DecisionId, ToolCall, TurnId};

use super::super::input::{Input, Scope};
use super::settle::{NO_FINISHED_TASK, NO_LANDED_TASK};
use super::*;
use crate::fakes::{bare_report, message, question_with, ready_report, record, text};

fn conversation() -> ConversationId {
    ConversationId("conv_1".to_string())
}

fn turn() -> TurnId {
    TurnId("turn_1".to_string())
}

fn opened(messages: Vec<Message>, creator: bool) -> Event {
    Event::ConversationOpened {
        conversation: conversation(),
        messages,
        kind: if creator {
            ConversationKind::Creator(CreatorMode::NewProject)
        } else {
            ConversationKind::ProjectAgent
        },
    }
}

fn added(message: Message) -> Event {
    Event::MessageAdded {
        conversation: conversation(),
        message,
    }
}

fn delta(text: &str) -> Event {
    Event::ReplyDelta {
        conversation: conversation(),
        turn: turn(),
        text: text.to_string(),
    }
}

fn started() -> Event {
    Event::TurnStarted {
        conversation: conversation(),
        turn: turn(),
    }
}

fn finished() -> Event {
    Event::TurnFinished {
        conversation: conversation(),
        turn: turn(),
    }
}

fn asked(question: &Question) -> Event {
    added(message(
        Role::Agent,
        MessageContent::Question(question.clone()),
    ))
}

/// A state with an open, empty conversation.
fn open() -> ChatState {
    let mut state = ChatState::default();
    state.apply(opened(Vec::new(), false));
    state
}

/// Apply every event and return everything printed.
fn feed(state: &mut ChatState, events: Vec<Event>) -> String {
    events.into_iter().map(|event| state.apply(event)).collect()
}

fn needs_input(task: &str) -> Event {
    Event::TaskNeedsInput {
        task: TaskId(task.to_string()),
        interaction: "int_1".to_string(),
        prompt: "run `npm install`?".to_string(),
        door: Door::OneWay,
        options: Vec::new(),
        call: None,
    }
}

fn running(id: &str) -> TaskRecord {
    record(
        id,
        TaskStatus::Running {
            stage: Some("implement".to_string()),
        },
        TaskDisposition::Pending,
    )
}

/// The request a plan sends. This file is not measured, so the panic arm
/// costs nothing.
fn sent(plan: Plan) -> Request {
    match plan {
        Plan::Send(request) => request,
        other => panic!("expected a request, got {other:?}"),
    }
}

#[test]
fn the_setup_prints_when_asked_for_or_changed() {
    let mut state = ChatState::default();
    state.expect(Wait::Reply(Reply::Setup));
    assert!(!state.done());
    let first = state.apply(Event::Setup(ready_report()));
    assert!(
        first.starts_with("Setup:\n  Models:   connected"),
        "{first}"
    );
    assert!(!first.contains("/keep"), "{first}");
    assert!(state.done());

    // The same report again, unasked: nothing new to say.
    assert_eq!(state.apply(Event::Setup(ready_report())), "");
    // A changed one is shown, with the consent hint.
    let changed = state.apply(Event::Setup(bare_report()));
    assert!(changed.ends_with(KEEP_HINT), "{changed}");
}

#[test]
fn opening_shows_the_history_and_who_is_talking() {
    let mut state = ChatState::default();
    state.expect(Wait::Reply(Reply::Conversation));
    let question = question_with(&[("localStorage", ""), ("A file", "")], true, Door::TwoWay);
    let history = vec![
        text(Role::User, "add due dates"),
        text(Role::Agent, "Sure."),
        message(Role::Agent, MessageContent::Question(question.clone())),
        message(
            Role::User,
            MessageContent::Answer {
                question: question.id.clone(),
                answer: Answer::Option(0),
            },
        ),
        message(
            Role::System,
            MessageContent::TaskFinished {
                task: TaskId("task_abc123".to_string()),
                status: TaskStatus::Succeeded,
                summary: "Added due dates.".to_string(),
                details: None,
            },
        ),
    ];
    let shown = state.apply(opened(history, false));
    assert_eq!(
        shown,
        format!(
            "Conversation with the Project Agent\nyou: add due dates\nagent: Sure.\n{}you \
             answered: localStorage\ntask #abc123 finished, succeeded: Added due dates.\n{READY}",
            render::question(&question)
        )
    );
    assert_eq!(state.conversation, Some(conversation()));
    assert!(!state.creator);
    assert!(
        state.done(),
        "history waits for nothing, and its question was answered"
    );
}

#[test]
fn a_long_history_shows_only_its_end_and_keeps_open_questions() {
    let mut state = ChatState::default();
    let question = question_with(&[], true, Door::TwoWay);
    let mut history = vec![message(Role::Agent, MessageContent::Question(question))];
    for n in 0..HISTORY_SHOWN {
        history.push(text(Role::Agent, &format!("line {n}")));
    }
    let shown = state.apply(opened(history, true));
    assert!(
        shown.starts_with(
            "The Project Creator's interview\n  (1 earlier messages not shown)\nagent: line 0\n"
        ),
        "{shown}"
    );
    assert!(state.creator);
    // The hidden question is still waiting: a message answers it.
    let request = sent(state.plan(Input::Message("in a file".to_string())));
    assert_eq!(
        request.command,
        Command::AnswerQuestion {
            conversation: conversation(),
            question: QuestionId("q_1".to_string()),
            answer: Answer::Text("in a file".to_string()),
        }
    );
}

#[test]
fn a_reply_streams_on_one_line_and_its_full_text_is_not_repeated() {
    let mut state = open();
    state.expect(Wait::Turn);
    assert!(!state.done(), "a turn is awaited");
    let printed = feed(
        &mut state,
        vec![
            added(text(Role::User, "add due dates")),
            started(),
            Event::ThinkingDelta {
                conversation: conversation(),
                turn: turn(),
                text: "hmm".to_string(),
            },
            delta("Sure, "),
            delta("adding them.\n"),
            delta("Done"),
            added(text(Role::Agent, "Sure, adding them.\nDone")),
        ],
    );
    assert_eq!(printed, "agent: Sure, adding them.\nDone\n");
    assert!(!state.done(), "the turn is still running");
    assert_eq!(state.apply(finished()), "");
    assert!(state.done());
}

#[test]
fn a_turn_that_finishes_unannounced_still_ends_the_wait() {
    let mut state = open();
    state.expect(Wait::Turn);
    assert_eq!(
        feed(&mut state, vec![delta("Done."), finished()]),
        "agent: Done.\n"
    );
    assert!(state.done());
}

#[test]
fn an_unstreamed_reply_is_printed_whole_and_a_cut_line_is_ended() {
    let mut state = open();
    assert_eq!(
        state.apply(added(text(Role::Agent, "Hello."))),
        "agent: Hello.\n"
    );
    assert_eq!(
        state.apply(added(text(Role::System, "Saved."))),
        "polywright: Saved.\n"
    );
    // A streamed line cut off by something else is ended first, and the
    // reply after it starts a new line.
    let printed = feed(
        &mut state,
        vec![
            started(),
            delta("Let me check"),
            added(message(
                Role::Agent,
                MessageContent::Assumption {
                    decision: DecisionId("dec_1".to_string()),
                    text: "Dates use ISO format".to_string(),
                },
            )),
            delta("ok"),
            finished(),
        ],
    );
    assert_eq!(
        printed,
        "agent: Let me check\nassumed: Dates use ISO format\nagent: ok\n"
    );
}

#[test]
fn a_question_needs_the_user_until_it_is_answered() {
    let mut state = open();
    let question = question_with(&[("localStorage", ""), ("A file", "")], false, Door::TwoWay);
    state.expect(Wait::Turn);
    let printed = feed(&mut state, vec![started(), asked(&question)]);
    assert_eq!(printed, render::question(&question));
    assert!(state.done(), "the user is needed, even mid-turn");

    // Only an option will do for this question.
    assert_eq!(
        state.plan(Input::Message("whatever".to_string())),
        Plan::Say(NEEDS_OPTION.to_string())
    );
    assert_eq!(
        state.plan(Input::Answer("maybe".to_string())),
        Plan::Say(NEEDS_OPTION.to_string())
    );
    assert_eq!(
        state.plan(Input::Answer("3".to_string())),
        Plan::Say("There is no option 3: choose 1 to 2.\n".to_string())
    );
    assert_eq!(
        state.plan(Input::Answer(" ".to_string())),
        Plan::Say(ANSWER_HOW.to_string())
    );
    let request = sent(state.plan(Input::Answer("2".to_string())));
    assert_eq!(
        request,
        Request {
            command: Command::AnswerQuestion {
                conversation: conversation(),
                question: question.id.clone(),
                answer: Answer::Option(1),
            },
            wait: Wait::Turn,
        }
    );
    // Answered: nothing is waiting any more.
    assert_eq!(
        state.plan(Input::Answer("2".to_string())),
        Plan::Say(NO_QUESTION.to_string())
    );
}

#[test]
fn answers_are_named_by_their_option_or_their_words() {
    let mut state = open();
    let question = question_with(&[("localStorage", "")], true, Door::TwoWay);
    state.apply(asked(&question));
    let answer = |answer: Answer| {
        added(message(
            Role::User,
            MessageContent::Answer {
                question: question.id.clone(),
                answer,
            },
        ))
    };
    assert_eq!(
        state.apply(answer(Answer::Option(0))),
        "you answered: localStorage\n"
    );
    assert_eq!(
        state.apply(answer(Answer::Option(4))),
        "you answered: option 5\n"
    );
    assert_eq!(
        state.apply(answer(Answer::Text("a file".to_string()))),
        "you answered: a file\n"
    );
    let unknown = added(message(
        Role::User,
        MessageContent::Answer {
            question: QuestionId("q_unknown".to_string()),
            answer: Answer::Option(0),
        },
    ));
    assert_eq!(state.apply(unknown), "you answered: option 1\n");
}

#[test]
fn a_number_answers_a_question_without_options_in_words() {
    let mut state = open();
    state.apply(asked(&question_with(&[], true, Door::TwoWay)));
    let request = sent(state.plan(Input::Answer("10".to_string())));
    assert_eq!(
        request.command,
        Command::AnswerQuestion {
            conversation: conversation(),
            question: QuestionId("q_1".to_string()),
            answer: Answer::Text("10".to_string()),
        }
    );

    // Words answer a question that takes them.
    state.apply(asked(&question_with(&[("Yes", "")], true, Door::TwoWay)));
    let request = sent(state.plan(Input::Answer("in a file".to_string())));
    assert_eq!(
        request.command,
        Command::AnswerQuestion {
            conversation: conversation(),
            question: QuestionId("q_1".to_string()),
            answer: Answer::Text("in a file".to_string()),
        }
    );

    // A degenerate question with no options and no free text cannot be
    // answered with a number either.
    state.apply(asked(&question_with(&[], false, Door::TwoWay)));
    assert_eq!(
        state.plan(Input::Answer("1".to_string())),
        Plan::Say(NEEDS_OPTION.to_string())
    );
}

#[test]
fn a_plain_message_starts_a_turn() {
    let mut state = open();
    assert_eq!(
        sent(state.plan(Input::Message("add due dates".to_string()))),
        Request {
            command: Command::SendMessage {
                conversation: conversation(),
                text: "add due dates".to_string(),
                panel: None,
                attachments: Vec::new(),
            },
            wait: Wait::Turn,
        }
    );
}

#[test]
fn without_a_conversation_nothing_is_sent() {
    let mut state = ChatState::default();
    for input in [
        Input::Message("hi".to_string()),
        Input::Answer("1".to_string()),
        Input::Stop,
    ] {
        assert_eq!(state.plan(input), Plan::Say(NO_CONVERSATION.to_string()));
    }
}

#[test]
fn simple_commands_plan_their_request() {
    let mut state = open();
    let cases = [
        (Input::Tasks, Command::LoadTasks, Wait::Reply(Reply::Tasks)),
        (
            Input::Decisions,
            Command::LoadDecisions,
            Wait::Reply(Reply::Decisions),
        ),
        (
            Input::Keep,
            Command::InitProjectState,
            Wait::Reply(Reply::StateReady),
        ),
        (Input::Stop, Command::StopTurn(conversation()), Wait::Settle),
    ];
    for (input, command, wait) in cases {
        assert_eq!(state.plan(input), Plan::Send(Request { command, wait }));
    }
    assert_eq!(state.plan(Input::Quit), Plan::Quit);
    assert_eq!(state.plan(Input::Help), Plan::Say(HELP.to_string()));
    assert_eq!(state.plan(Input::Empty), Plan::Say(String::new()));
    assert_eq!(
        state.plan(Input::Unknown("frob".to_string())),
        Plan::Say("There is no /frob command; /help lists them.\n".to_string())
    );
}

#[test]
fn a_message_to_a_task_says_what_became_of_it() {
    let mut state = open();
    let printed = feed(
        &mut state,
        vec![
            Event::TaskMessaged {
                task: TaskId("task_abc123".to_string()),
                text: "use port 3000".to_string(),
                delivery: polywright_core::MessageDelivery::NotTaking,
            },
            Event::TaskTakesMessages {
                task: TaskId("task_abc123".to_string()),
                accepts: Some(true),
            },
            // A task's agents are for the window's tree, not the chat.
            Event::TaskAgents {
                task: TaskId("task_abc123".to_string()),
                tree: polywright_core::agents::AgentTree::default(),
            },
            Event::AgentDetail {
                task: TaskId("task_abc123".to_string()),
                run: "run_1".to_string(),
                detail: Err("gone".to_string()),
            },
        ],
    );
    assert_eq!(
        printed,
        "task #abc123 told: use port 3000 (its current step doesn't take messages)\n"
    );
}

#[test]
fn a_task_names_its_changed_files_once_when_they_land() {
    let mut state = open();
    let changed = |path: &str| polywright_core::task::ChangedFile {
        path: path.to_string(),
        change: polywright_core::task::FileChange::Added,
    };
    // Its copy changed a build folder that never lands, and its source.
    let mut ended = record(
        "task_abc123",
        TaskStatus::Succeeded,
        TaskDisposition::Pending,
    );
    ended.result = Some(TaskResult {
        changed_files: vec![changed("build/CMakeCache.txt"), changed("main.cpp")],
        ..TaskResult::default()
    });
    let mut landed = ended.clone();
    landed.disposition = TaskDisposition::Landed;
    landed.landing = Some(polywright_core::task::TaskLanding {
        files: vec!["main.cpp".to_string()],
        ..polywright_core::task::TaskLanding::default()
    });
    landed.result = Some(TaskResult {
        changed_files: vec![changed("main.cpp")],
        ..TaskResult::default()
    });
    let printed = feed(
        &mut state,
        vec![
            Event::TaskUpdated(Box::new(ended)),
            Event::TaskUpdated(Box::new(landed)),
        ],
    );
    assert_eq!(
        printed,
        "task #abc123 (coder: Add due dates): succeeded\n\
         task #abc123 (coder: Add due dates): succeeded, landed 1 file\n  changed: A main.cpp\n"
    );
}

#[test]
fn a_task_streams_its_status_until_it_ends() {
    let mut state = open();
    state.expect(Wait::Turn);
    let mut done_record = record(
        "task_abc123",
        TaskStatus::Succeeded,
        TaskDisposition::Landed,
    );
    done_record.landing = Some(polywright_core::task::TaskLanding {
        files: vec!["app.js".to_string()],
        ..polywright_core::task::TaskLanding::default()
    });
    done_record.result = Some(TaskResult {
        summary: "Added due dates.".to_string(),
        changed_files: vec![polywright_core::task::ChangedFile {
            path: "app.js".to_string(),
            change: polywright_core::task::FileChange::Modified,
        }],
        ..TaskResult::default()
    });
    let printed = feed(
        &mut state,
        vec![
            started(),
            added(message(
                Role::System,
                MessageContent::TaskStarted {
                    task: TaskId("task_abc123".to_string()),
                    specialist: "coder".to_string(),
                    title: "Add due dates".to_string(),
                },
            )),
            Event::TaskUpdated(Box::new(record(
                "task_abc123",
                TaskStatus::Queued,
                TaskDisposition::Pending,
            ))),
            finished(),
        ],
    );
    assert_eq!(
        printed,
        "task #abc123 started: coder: Add due dates\ntask #abc123 (coder: Add due dates): queued\n"
    );
    assert!(!state.done(), "the task is still queued");

    assert_eq!(
        state.apply(Event::TaskUpdated(Box::new(running("task_abc123")))),
        "task #abc123 (coder: Add due dates): running (implement)\n"
    );
    assert_eq!(
        state.apply(Event::TaskUpdated(Box::new(running("task_abc123")))),
        "",
        "an update that changes nothing is not repeated"
    );
    let finished_text = feed(
        &mut state,
        vec![
            Event::TaskUpdated(Box::new(done_record)),
            added(message(
                Role::System,
                MessageContent::TaskFinished {
                    task: TaskId("task_abc123".to_string()),
                    status: TaskStatus::Succeeded,
                    summary: r#"{"summary": "Added due dates."}"#.to_string(),
                    details: Some("{}".to_string()),
                },
            )),
        ],
    );
    assert_eq!(
        finished_text,
        format!(
            "task #abc123 (coder: Add due dates): succeeded, landed 1 file\n  changed: M app.js\n\
             task #abc123 finished, succeeded: Added due dates.\n"
        )
    );
    // The task's end starts no turn: once it has ended, the wait is over.
    assert!(state.done(), "no turn follows a finished task");
}

#[test]
fn a_question_with_its_own_options_says_how_to_answer_each() {
    let mut state = open();
    let printed = state.apply(Event::TaskNeedsInput {
        task: TaskId("task_abc123".to_string()),
        interaction: "polywright.blueprint.polywright-coder".to_string(),
        prompt: "The Coder agent was changed. Replace it, or keep yours?\nDeny cancels the \
                 task.\nOptions:\n- Replace\n- Keep mine\nApprove chooses \"Replace\""
            .to_string(),
        door: Door::OneWay,
        options: vec![
            AnswerChoice::new("replace", "Replace"),
            AnswerChoice::new("keep", "Keep mine"),
        ],
        call: None,
    });
    assert_eq!(
        printed,
        "task #abc123 needs your input (a one-way door: hard to undo): The Coder agent was \
         changed. Replace it, or keep yours?\nDeny cancels the task.\n  Answer with one of these \
         (/approve alone is /approve replace):\n    /approve replace — Replace\n    /approve keep \
         — Keep mine\n    /deny — cancel the task\n"
    );
    // A word is sent as the note, which the service reads as the answer.
    let request = sent(state.plan(Input::Approve(Some("keep".to_string()))));
    assert!(matches!(
        request.command,
        Command::AnswerTask {
            answer: TaskAnswer::Allow { note: Some(_) },
            ..
        }
    ));
}

#[test]
fn a_command_approval_prints_the_whole_command_under_its_summary() {
    let mut state = open();
    let command = (0..30)
        .map(|n| format!("echo step-{n:02} && sleep 1; true | cat"))
        .collect::<Vec<_>>()
        .join("\n");
    let summary: String = command.chars().take(100).collect();
    let printed = state.apply(Event::TaskNeedsInput {
        task: TaskId("task_abc123".to_string()),
        interaction: "int_9".to_string(),
        prompt: format!(
            "Allow tool call: `shell`?\nshell: {summary}...\nApprove runs \"shell\" once"
        ),
        door: Door::OneWay,
        options: vec![AnswerChoice::new("allow", "Allow once")],
        call: Some(ToolCall {
            name: "shell".to_string(),
            arguments: command.clone(),
        }),
    });
    assert!(
        printed.contains("  shell in full:\n    echo step-00"),
        "{printed}"
    );
    for line in command.lines() {
        assert!(
            printed.contains(&format!("    {line}\n")),
            "{line}: {printed}"
        );
    }
    assert!(printed.contains("  /approve"), "{printed}");
    // A command the prompt already says whole is not printed twice.
    let again = state.apply(Event::TaskNeedsInput {
        task: TaskId("task_abc123".to_string()),
        interaction: "int_10".to_string(),
        prompt: "Allow tool call: `shell` - `npm test`?\nshell: npm test".to_string(),
        door: Door::OneWay,
        options: vec![AnswerChoice::new("allow", "Allow once")],
        call: Some(ToolCall {
            name: "shell".to_string(),
            arguments: "npm test".to_string(),
        }),
    });
    assert!(!again.contains("in full"), "{again}");
}

#[test]
fn the_agent_a_task_runs_as_is_said_once() {
    let mut state = open();
    let mut record = running("task_abc123");
    assert!(
        !state
            .apply(Event::TaskUpdated(Box::new(record.clone())))
            .contains("runs")
    );
    record.runs_as = Some("installed blueprint polywright-coder@b78931f5477e".to_string());
    let said = state.apply(Event::TaskUpdated(Box::new(record.clone())));
    assert!(
        said.starts_with(
            "task #abc123 runs as installed blueprint polywright-coder@b78931f5477e\n"
        ),
        "{said}"
    );
    assert!(
        !state
            .apply(Event::TaskUpdated(Box::new(record)))
            .contains("runs")
    );
    let mut inline = running("task_other1");
    inline.runs_as = Some("inline: its graph was adjusted".to_string());
    let said = state.apply(Event::TaskUpdated(Box::new(inline.clone())));
    assert!(
        said.starts_with("task #other1 runs inline: its graph was adjusted\n"),
        "{said}"
    );
    // Listed tasks already said it with their list.
    let mut listed = running("task_listed");
    listed.runs_as = Some("inline: x".to_string());
    state.apply(Event::Tasks(vec![listed.clone()]));
    assert!(
        !state
            .apply(Event::TaskUpdated(Box::new(listed)))
            .contains("runs")
    );
}

#[test]
fn a_task_asking_for_input_needs_the_user() {
    let mut state = open();
    state.expect(Wait::Settle);
    state.apply(Event::TaskUpdated(Box::new(running("task_abc123"))));
    assert!(!state.done());
    let printed = state.apply(needs_input("task_abc123"));
    assert_eq!(
        printed,
        "task #abc123 needs your input (a one-way door: hard to undo): run `npm install`?\n  \
         /approve [NOTE] lets it go ahead; /deny [NOTE] refuses.\n"
    );
    assert!(state.done());

    let request = sent(state.plan(Input::Approve(Some("fine".to_string()))));
    assert_eq!(
        request,
        Request {
            command: Command::AnswerTask {
                task: TaskId("task_abc123".to_string()),
                interaction: "int_1".to_string(),
                answer: TaskAnswer::Allow {
                    note: Some("fine".to_string())
                },
            },
            wait: Wait::Task(TaskId("task_abc123".to_string())),
        }
    );
    state.expect(request.wait);
    assert!(!state.done(), "waiting for the task's next update");
    state.apply(Event::TaskUpdated(Box::new(running("task_abc123"))));
    assert!(!state.done(), "it is running again");
    assert_eq!(
        state.plan(Input::Deny(None)),
        Plan::Say(NO_TASK_INPUT.to_string())
    );
}

/// A tool approval from `task`, as `interaction`, offering `scopes` beside
/// allow and deny.
fn approval(task: &str, interaction: &str, scopes: &[&str]) -> Event {
    let mut options = vec![polywright_core::AnswerChoice::new("allow", "Allow once")];
    options.extend(
        scopes
            .iter()
            .map(|id| polywright_core::AnswerChoice::new(id, id)),
    );
    options.push(polywright_core::AnswerChoice::new("deny", "Deny"));
    Event::TaskNeedsInput {
        task: TaskId(task.to_string()),
        interaction: interaction.to_string(),
        prompt: "shell: npm test".to_string(),
        door: Door::OneWay,
        options,
        call: None,
    }
}

fn answered(task: &str, interaction: &str, answer: TaskAnswer) -> Request {
    Request {
        command: Command::AnswerTask {
            task: TaskId(task.to_string()),
            interaction: interaction.to_string(),
            answer,
        },
        wait: Wait::Task(TaskId(task.to_string())),
    }
}

#[test]
fn a_tool_approval_can_be_allowed_for_the_step_or_the_task() {
    let mut state = open();
    let printed = state.apply(approval("task_abc123", "i1", &["allow-stage", "allow-run"]));
    assert_eq!(
        printed,
        "task #abc123 needs your input (a one-way door: hard to undo): shell: npm test\n  \
         /approve [NOTE] lets it go ahead once; /deny [NOTE] refuses.\n  \
         For longer: /approve step, /approve task, /approve all.\n"
    );
    assert_eq!(
        sent(state.plan(Input::ApproveFor(Scope::Step))),
        answered("task_abc123", "i1", TaskAnswer::option("allow-stage"))
    );
    state.apply(approval("task_abc123", "i2", &["allow-stage", "allow-run"]));
    assert_eq!(
        sent(state.plan(Input::ApproveFor(Scope::Task))),
        answered("task_abc123", "i2", TaskAnswer::option("allow-run"))
    );
    // A scope the request does not offer is not sent, and it still waits.
    let printed = state.apply(approval("task_abc123", "i3", &[]));
    assert!(printed.contains("For longer: /approve all."), "{printed}");
    assert_eq!(
        state.plan(Input::ApproveFor(Scope::Step)),
        Plan::Say(
            "This request can't be allowed for the rest of the step; /approve allows it once.\n"
                .to_string()
        )
    );
    assert_eq!(
        sent(state.plan(Input::Approve(None))),
        answered("task_abc123", "i3", TaskAnswer::Allow { note: None })
    );
    assert_eq!(
        state.plan(Input::ApproveFor(Scope::Task)),
        Plan::Say(NO_TASK_INPUT.to_string())
    );
}

#[test]
fn approve_all_asks_first_then_lets_agents_run_without_asking() {
    let mut state = open();
    state.apply(approval("task_abc123", "i1", &["allow-run"]));
    state.apply(needs_input("task_other1"));
    assert_eq!(
        state.plan(Input::ApproveFor(Scope::All)),
        Plan::Say(CONFIRM_ALL.to_string())
    );
    // Anything but yes leaves it off, and says so.
    assert_eq!(
        state.plan(Input::Message("hmm".to_string())),
        Plan::Say(LEFT_OFF.to_string())
    );
    assert_eq!(
        state.plan(Input::ApproveFor(Scope::All)),
        Plan::Say(CONFIRM_ALL.to_string())
    );
    assert_eq!(state.plan(Input::Tasks), Plan::Say(LEFT_OFF.to_string()));
    state.plan(Input::ApproveFor(Scope::All));
    let request = sent(state.plan(Input::Message("Yes".to_string())));
    assert_eq!(
        request,
        Request {
            command: Command::SetRunWithoutAsking(true),
            wait: Wait::Reply(Reply::Setup),
        }
    );
    // The tool approval waiting is allowed by the service; the question is
    // still the user's.
    let left = sent(state.plan(Input::Deny(None)));
    assert_eq!(
        left.command,
        Command::AnswerTask {
            task: TaskId("task_other1".to_string()),
            interaction: "int_1".to_string(),
            answer: TaskAnswer::Deny { note: None },
        }
    );
    assert_eq!(
        state.plan(Input::Deny(None)),
        Plan::Say(NO_TASK_INPUT.to_string())
    );
}

#[test]
fn a_two_way_request_says_no_door_and_a_finished_task_drops_its_requests() {
    let mut state = open();
    let text = state.apply(Event::TaskNeedsInput {
        task: TaskId("task_abc123".to_string()),
        interaction: "int_2".to_string(),
        prompt: "continue?".to_string(),
        door: Door::TwoWay,
        options: Vec::new(),
        call: None,
    });
    assert!(
        text.starts_with("task #abc123 needs your input: continue?\n"),
        "{text}"
    );
    state.apply(needs_input("task_other1"));
    let cancelled = state.apply(Event::TaskUpdated(Box::new(record(
        "task_abc123",
        TaskStatus::Cancelled,
        TaskDisposition::Pending,
    ))));
    assert!(cancelled.contains("cancelled"), "{cancelled}");
    let request = sent(state.plan(Input::Deny(None)));
    assert_eq!(
        request.command,
        Command::AnswerTask {
            task: TaskId("task_other1".to_string()),
            interaction: "int_1".to_string(),
            answer: TaskAnswer::Deny { note: None },
        }
    );
    assert_eq!(
        state.plan(Input::Deny(None)),
        Plan::Say(NO_TASK_INPUT.to_string())
    );
}

/// `record` with one file changed in its copy.
fn changed_one(mut record: TaskRecord) -> TaskRecord {
    record.result = Some(TaskResult {
        changed_files: vec![polywright_core::task::ChangedFile {
            path: "app.js".to_string(),
            change: polywright_core::task::FileChange::Modified,
        }],
        ..TaskResult::default()
    });
    record
}

const HINT: &str = "didn't land: /land brings in what it changed; /discard throws it away.\n";

#[test]
fn a_task_that_did_not_land_says_how_to_land_or_discard_it() {
    let mut state = open();
    let failed = record(
        "task_abc123",
        TaskStatus::Failed {
            message: "tests failed".to_string(),
        },
        TaskDisposition::Pending,
    );
    // What it changed could not be read: it may hold something.
    let text = state.apply(Event::TaskUpdated(Box::new(failed.clone())));
    assert!(
        text.ends_with(&format!("\n  Task #abc123 {HINT}")),
        "{text}"
    );
    // Surely nothing changed: nothing to land or discard.
    let mut nothing = failed.clone();
    nothing.id = TaskId("task_abc125".to_string());
    nothing.result = Some(TaskResult::default());
    let text = state.apply(Event::TaskUpdated(Box::new(nothing.clone())));
    assert!(!text.contains(HINT), "{text}");
    // Its changes could not be collected: it may hold something.
    nothing.id = TaskId("task_abc126".to_string());
    nothing.result = Some(TaskResult {
        notes: vec!["git was busy".to_string()],
        ..TaskResult::default()
    });
    let text = state.apply(Event::TaskUpdated(Box::new(nothing)));
    assert!(text.contains(HINT), "{text}");
    let mut failed = changed_one(failed);
    failed.id = TaskId("task_abc124".to_string());
    let text = state.apply(Event::TaskUpdated(Box::new(failed)));
    assert!(text.ends_with(&format!("Task #abc124 {HINT}")), "{text}");
    let mut stuck = changed_one(record(
        "task_def456",
        TaskStatus::Succeeded,
        TaskDisposition::Pending,
    ));
    stuck.landing = Some(polywright_core::task::TaskLanding {
        problem: Some("It couldn't land.".to_string()),
        ..polywright_core::task::TaskLanding::default()
    });
    let text = state.apply(Event::TaskUpdated(Box::new(stuck.clone())));
    assert!(text.ends_with(&format!("Task #def456 {HINT}")), "{text}");
    // On its way to landing: no hint.
    stuck.id = TaskId("task_ghi789".to_string());
    stuck.landing = None;
    let text = state.apply(Event::TaskUpdated(Box::new(stuck)));
    assert!(!text.contains(HINT), "{text}");
}

#[test]
fn a_land_hint_after_a_finished_line_names_its_task_alone() {
    let mut state = open();
    let failed = changed_one(failed("task_abc123"));
    let text = feed(
        &mut state,
        vec![
            failed_finished("tests failed"),
            Event::TaskUpdated(Box::new(failed)),
        ],
    );
    assert_eq!(
        text,
        format!("task #abc123 finished, failed: tests failed\nTask #abc123 {HINT}")
    );
}

#[test]
fn a_task_that_runs_again_and_fails_the_same_way_says_so_again() {
    let mut state = open();
    let first = feed(
        &mut state,
        vec![
            failed_finished("tests failed"),
            Event::TaskUpdated(Box::new(failed("task_abc123"))),
        ],
    );
    assert!(first.contains("tests failed"), "{first}");
    let again = feed(
        &mut state,
        vec![
            Event::TaskUpdated(Box::new(running("task_abc123"))),
            Event::TaskUpdated(Box::new(failed("task_abc123"))),
        ],
    );
    assert!(again.contains("failed: tests failed"), "{again}");
}

#[test]
fn land_discard_and_undo_pick_the_task_they_apply_to() {
    let mut state = open();
    assert_eq!(
        state.plan(Input::Land(None)),
        Plan::Say(NO_FINISHED_TASK.to_string())
    );
    assert_eq!(
        state.plan(Input::Undo(None)),
        Plan::Say(NO_LANDED_TASK.to_string())
    );
    state.expect(Wait::Reply(Reply::Tasks));
    let listed = state.apply(Event::Tasks(vec![
        record(
            "task_aaaaaa",
            TaskStatus::Succeeded,
            TaskDisposition::Pending,
        ),
        record(
            "task_bbbbbb",
            TaskStatus::Failed {
                message: "x".to_string(),
            },
            TaskDisposition::Pending,
        ),
        record(
            "task_cccccc",
            TaskStatus::Succeeded,
            TaskDisposition::Landed,
        ),
        running("task_dddddd"),
    ]));
    assert!(listed.starts_with("Tasks:\ntask #aaaaaa"), "{listed}");
    assert!(state.done());
    assert!(
        state
            .tasks
            .values()
            .all(|task| !state.live.contains(&task.id))
    );
    // Listed tasks never reported in this session, so none holds a wait.
    state.expect(Wait::Settle);
    assert!(state.done());

    // The latest pending one by default; a named one by the end of its id.
    assert_eq!(
        state.plan(Input::Land(None)),
        Plan::send(
            Command::LandTask(TaskId("task_bbbbbb".to_string())),
            Wait::Reply(Reply::Task(TaskId("task_bbbbbb".to_string())))
        )
    );
    assert_eq!(
        state.plan(Input::Discard(Some("#aaaaaa".to_string()))),
        Plan::send(
            Command::StopTask(TaskId("task_aaaaaa".to_string())),
            Wait::Reply(Reply::Task(TaskId("task_aaaaaa".to_string())))
        )
    );
    assert_eq!(
        state.plan(Input::Undo(None)),
        Plan::send(
            Command::UndoTask(TaskId("task_cccccc".to_string())),
            Wait::Reply(Reply::Task(TaskId("task_cccccc".to_string())))
        )
    );
    for named in ["cccccc", "dddddd", "zzzzzz"] {
        assert_eq!(
            state.plan(Input::Land(Some(named.to_string()))),
            Plan::Say(NO_FINISHED_TASK.to_string()),
            "{named}"
        );
    }
    assert_eq!(
        state.plan(Input::Undo(Some("aaaaaa".to_string()))),
        Plan::Say(NO_LANDED_TASK.to_string())
    );

    // The reply to a landing is the task's update.
    state.expect(Wait::Reply(Reply::Task(TaskId("task_bbbbbb".to_string()))));
    let landed = state.apply(Event::TaskUpdated(Box::new(record(
        "task_bbbbbb",
        TaskStatus::Failed {
            message: "x".to_string(),
        },
        TaskDisposition::Landed,
    ))));
    assert_eq!(
        landed,
        "task #bbbbbb (coder: Add due dates): failed: x, no files changed\n"
    );
    assert!(state.done());

    // An unasked list is kept quietly.
    assert_eq!(state.apply(Event::Tasks(Vec::new())), "");
}

#[test]
fn the_steps_that_wait_in_a_plan_are_said_when_they_change() {
    use polywright_core::chain::{ChainStepState, ChainStepView, ChainView};
    let mut state = open();
    let step = |label: &str, state| ChainStepView {
        label: label.to_string(),
        state,
    };
    let chains = vec![ChainView {
        id: "chain_1".to_string(),
        conversation: conversation(),
        steps: vec![
            step("coder: Make the tiles", ChainStepState::Running),
            step("coder: Lay out the level", ChainStepState::Queued),
        ],
    }];
    assert_eq!(
        state.apply(Event::Chains(chains.clone())),
        "  coder: Lay out the level: Queued, after coder: Make the tiles\n"
    );
    // Shown again unchanged, it is not said twice; over, it says nothing.
    assert_eq!(state.apply(Event::Chains(chains)), "");
    assert_eq!(state.apply(Event::Chains(Vec::new())), "");
}

#[test]
fn decisions_print_when_asked_for() {
    let mut state = open();
    let record = DecisionRecord {
        id: DecisionId("dec_1".to_string()),
        at: serde_json::from_value(serde_json::json!("2026-10-18T09:00:00Z")).unwrap(),
        conversation: None,
        task: None,
        summary: "Storage".to_string(),
        choice: "localStorage".to_string(),
        rationale: String::new(),
        door: Door::TwoWay,
        category: DecisionCategory::Code,
        impact: Impact::Low,
        decided_by: DecidedBy::Agent,
        status: DecisionStatus::Accepted,
        revert: None,
    };
    assert_eq!(state.apply(Event::Decisions(vec![record.clone()])), "");
    state.expect(Wait::Reply(Reply::Decisions));
    assert_eq!(
        state.apply(Event::Decisions(vec![record.clone()])),
        render::decisions(&[record])
    );
    assert!(state.done());
}

#[test]
fn consent_is_confirmed() {
    let mut state = open();
    state.expect(Wait::Reply(Reply::StateReady));
    assert_eq!(state.apply(Event::ProjectStateReady), STATE_READY);
    assert!(state.done());
}

#[test]
fn a_warning_or_a_notice_in_the_conversation_ends_a_wait() {
    let mut state = open();
    state.expect(Wait::Reply(Reply::Tasks));
    assert_eq!(
        state.apply(Event::Notice {
            level: NoticeLevel::Warning,
            text: "the store is unreadable".to_string(),
        }),
        "warning: the store is unreadable\n"
    );
    assert!(state.done());

    state.expect(Wait::Turn);
    assert_eq!(
        state.apply(added(message(
            Role::System,
            MessageContent::Notice {
                text: "No API key: see Settings".to_string(),
                tone: polywright_core::conversation::NoticeTone::Warning,
            },
        ))),
        "notice: No API key: see Settings\n"
    );
    assert!(state.done());
}

#[test]
fn a_panel_made_in_the_conversation_is_printed_in_words() {
    let mut state = open();
    let made = polywright_core::conversation::PanelMade {
        panel: "shots".to_string(),
        title: "Shots".to_string(),
        changed: false,
        shows: vec!["In columns:".to_string(), "  The shot items".to_string()],
        version: None,
    };
    let made = MessageContent::PanelMade(Box::new(made));
    assert_eq!(
        state.apply(added(message(Role::System, made))),
        format!(
            "panel made: Shots (shots)\n  In columns:\n    The shot items\n{}",
            render::PANEL_WHERE
        )
    );
}

#[test]
fn events_the_terminal_does_not_show_print_nothing() {
    let mut state = open();
    let quiet = [
        Event::ActivityUpdated {
            id: ActivityId(1),
            detail: "implement".to_string(),
        },
        Event::ActivityDoing {
            id: ActivityId(1),
            task: None,
            doing: polywright_core::progress::Doing::default(),
        },
        Event::CreationDoing {
            step: polywright_core::CreationStep::Scaffold,
            doing: polywright_core::progress::Doing::default(),
        },
        Event::Diff {
            task: TaskId("task_1".to_string()),
            diff: Ok(String::new()),
        },
        Event::Workspace(polywright_core::workspace::WorkspaceManifest::default()),
        Event::SummaryLoaded(Err("x".to_string())),
        Event::Actions(3),
        Event::ActivityFinished {
            id: ActivityId(1),
            outcome: polywright_core::ActivityOutcome::Succeeded,
        },
    ];
    for event in quiet {
        assert_eq!(state.apply(event), "");
    }
}

fn refused(subject: Subject, message: &str) -> Event {
    Event::Refused {
        subject,
        message: message.to_string(),
    }
}

#[test]
fn a_checked_leviath_after_a_quick_report_prints_only_its_line() {
    let mut quick = ready_report();
    quick.backend = BackendStatus::Unknown;
    let mut state = ChatState::default();
    state.expect(Wait::Reply(Reply::Setup));
    let first = state.apply(Event::Setup(quick.clone()));
    assert!(first.contains("  Leviath:  checking...\n"), "{first}");
    assert!(state.done(), "the quick report is enough to go on");

    // Only Leviath changed: just its line.
    assert_eq!(
        state.apply(Event::Setup(ready_report())),
        "Leviath: ready (lev 0.6.4)\n"
    );

    // A report asked for again is printed whole, changed or not.
    state.expect(Wait::Reply(Reply::Setup));
    let again = state.apply(Event::Setup(ready_report()));
    assert!(again.starts_with("Setup:\n"), "{again}");
    state.expect(Wait::Reply(Reply::Setup));
    let asked = state.apply(Event::Setup(quick));
    assert!(asked.starts_with("Setup:\n"), "{asked}");
}

#[test]
fn a_refused_settings_command_ends_its_wait() {
    let mut state = open();
    state.expect(Wait::Reply(Reply::StateReady));
    assert_eq!(
        state.apply(refused(Subject::Settings, "the folder is read-only")),
        "refused: the folder is read-only\n"
    );
    assert!(state.done());

    state.expect(Wait::Reply(Reply::Setup));
    state.apply(refused(Subject::Settings, "the keychain is locked"));
    assert!(state.done());
}

#[test]
fn a_refused_task_command_ends_the_wait_for_that_task_only() {
    let mut state = open();
    let task = TaskId("task_abc123".to_string());
    state.expect(Wait::Reply(Reply::Task(task.clone())));
    state.apply(refused(
        Subject::Task(TaskId("task_other".to_string())),
        "not that one",
    ));
    assert!(!state.done(), "a refusal about another task");
    assert_eq!(
        state.apply(refused(
            Subject::Task(task),
            "This task's changes were discarded."
        )),
        "refused: This task's changes were discarded.\n"
    );
    assert!(state.done());
}

#[test]
fn a_refused_answer_reopens_its_question() {
    let mut state = open();
    let question = question_with(&[("localStorage", ""), ("A file", "")], false, Door::TwoWay);
    state.expect(Wait::Turn);
    feed(&mut state, vec![started(), asked(&question), finished()]);
    let request = sent(state.plan(Input::Answer("1".to_string())));
    state.expect(request.wait);
    assert!(!state.done(), "waiting for the turn the answer starts");
    state.apply(refused(
        Subject::Question(question.id.clone()),
        "a turn is still running",
    ));
    assert!(state.done(), "the question is open again");
    // Answerable again, and reopened once only.
    state.apply(refused(Subject::Question(question.id.clone()), "again"));
    let again = sent(state.plan(Input::Answer("2".to_string())));
    assert_eq!(again.wait, Wait::Turn);
    assert_eq!(
        state.plan(Input::Answer("2".to_string())),
        Plan::Say(NO_QUESTION.to_string())
    );

    // A question never seen cannot be reopened.
    state.expect(Wait::Turn);
    state.apply(refused(
        Subject::Question(QuestionId("q_unknown".to_string())),
        "unknown question",
    ));
    assert!(state.done());
    assert_eq!(
        state.plan(Input::Answer("1".to_string())),
        Plan::Say(NO_QUESTION.to_string())
    );
}

#[test]
fn a_refused_message_ends_the_wait_for_its_turn() {
    let mut state = open();
    state.expect(Wait::Turn);
    assert!(!state.done());
    state.apply(refused(Subject::Conversation(conversation()), "no API key"));
    assert!(state.done());
}

#[test]
fn refusals_about_what_chat_never_asks_end_no_wait() {
    let mut state = open();
    state.expect(Wait::Turn);
    for subject in [
        Subject::Decision(DecisionId("dec_1".to_string())),
        Subject::View("board".to_string()),
        Subject::Activity(ActivityId(3)),
    ] {
        assert_eq!(state.apply(refused(subject, "no")), "refused: no\n");
    }
    assert!(!state.done());
}

#[test]
fn a_refusal_and_a_notice_saying_the_same_print_once() {
    let mut state = open();
    let notice = |text: &str| Event::Notice {
        level: NoticeLevel::Error,
        text: text.to_string(),
    };
    // Refusal first, then the notice repeating it.
    assert_eq!(
        feed(
            &mut state,
            vec![refused(Subject::Settings, "locked"), notice("locked")]
        ),
        "refused: locked\n"
    );
    // Notice first, then the refusal repeating it.
    assert_eq!(
        feed(
            &mut state,
            vec![notice("read-only"), refused(Subject::Settings, "read-only")]
        ),
        "error: read-only\n"
    );
    // Different words are both printed, and two notices alike are too.
    assert_eq!(
        feed(
            &mut state,
            vec![
                refused(Subject::Settings, "a"),
                notice("b"),
                notice("b"),
                refused(Subject::Settings, "a"),
            ]
        ),
        "refused: a\nerror: b\nerror: b\nrefused: a\n"
    );
}

#[test]
fn stop_during_a_wait_asks_for_the_stop_and_keeps_waiting() {
    let mut state = ChatState::default();
    assert_eq!(state.stop_now(), (None, NO_CONVERSATION.to_string()));

    let mut state = open();
    state.expect(Wait::Turn);
    let mut printed = feed(&mut state, vec![started(), delta("Thinking")]);
    let (command, text) = state.stop_now();
    printed.push_str(&text);
    assert_eq!(command, Some(Command::StopTurn(conversation())));
    assert_eq!(printed, format!("agent: Thinking\n{STOPPING}"));
    assert!(!state.done(), "the turn's end is still what it waits for");
    state.apply(finished());
    assert!(state.done());
}

fn note(text: &str) -> Event {
    Event::Notice {
        level: NoticeLevel::Info,
        text: text.to_string(),
    }
}

#[test]
fn a_note_prints_but_ends_no_wait() {
    // The startup note about retired routing rules comes before the setup
    // report it must not cut short.
    let mut state = ChatState::default();
    state.expect(Wait::Reply(Reply::Setup));
    assert_eq!(
        state.apply(note("PolyWright no longer keeps routing rules")),
        "note: PolyWright no longer keeps routing rules\n"
    );
    assert!(!state.done());
    // Nor does a warning end the wait for the setup report.
    assert_eq!(
        state.apply(Event::Notice {
            level: NoticeLevel::Warning,
            text: "settings unreadable".to_string(),
        }),
        "warning: settings unreadable\n"
    );
    assert!(!state.done());
    let report = state.apply(Event::Setup(ready_report()));
    assert!(report.starts_with("Setup:\n"), "{report}");
    assert!(state.done());

    // A turn goes on through a note too.
    let mut state = open();
    state.expect(Wait::Turn);
    state.apply(note("anything"));
    assert!(!state.done());
}

#[test]
fn the_keychain_hint_prints_as_a_note() {
    let mut state = ChatState::default();
    state.expect(Wait::Reply(Reply::Setup));
    let hint = "Reading the Meta key from the keychain (dev.leviath.lev): approve the macOS \
                prompt if one appears.";
    assert_eq!(state.apply(note(hint)), format!("note: {hint}\n"));
    assert!(!state.done(), "the read it announces is still under way");
}

fn step(step: CreationStep, state: StepState) -> Event {
    Event::CreationProgress(polywright_core::CreationProgress {
        step,
        state,
        detail: None,
        retries: Vec::new(),
    })
}

use polywright_core::{CreationStep, StepState};

#[test]
fn setting_up_prints_its_progress_and_holds_the_wait_until_it_is_over() {
    let mut state = ChatState::default();
    state.apply(opened(Vec::new(), true));
    state.expect(Wait::Turn);
    let printed = feed(
        &mut state,
        vec![
            started(),
            delta("Setting it up"),
            step(CreationStep::SaveConfig, StepState::Running),
            finished(),
            Event::CreationDoing {
                step: CreationStep::Scaffold,
                doing: polywright_core::progress::Doing {
                    stage: Some("build".to_string()),
                    tool: None,
                },
            },
            Event::CreationDoing {
                step: CreationStep::Scaffold,
                doing: polywright_core::progress::Doing {
                    stage: Some("build".to_string()),
                    tool: None,
                },
            },
            step(CreationStep::SaveConfig, StepState::Done),
        ],
    );
    assert_eq!(
        printed,
        "agent: Setting it up\nsetup: Save the configuration: running\n  Scaffold: \
         Building\nsetup: Save the configuration: done\n"
    );
    assert!(state.setup_in_hand());
    assert!(!state.done(), "the turn is over, but setting up is not");
    let home = ConversationId("agent_1".to_string());
    let summary = state.apply(Event::CreationFinished {
        conversation: home.clone(),
        made: vec![
            "Agents: Artist".to_string(),
            "Open requests: none".to_string(),
        ],
    });
    assert_eq!(
        summary,
        format!(
            "Setup finished (workspace ready):\n  Save the configuration: done\nWhat it made:\n  Agents: \
             Artist\n  Open requests: none\n{SET_UP}"
        )
    );
    assert!(state.done());
    assert!(!state.creator);
    assert_eq!(state.conversation, Some(home.clone()));

    // A blank line now leaves; any other line keeps going.
    assert_eq!(state.plan(Input::Empty), Plan::Quit);
    let mut state = ChatState::default();
    state.apply(opened(Vec::new(), true));
    state.apply(Event::CreationFinished {
        conversation: home.clone(),
        made: Vec::new(),
    });
    assert_eq!(
        state.plan(Input::Tasks).clone(),
        sent_plan(Command::LoadTasks)
    );
    assert_eq!(state.plan(Input::Empty), Plan::Say(String::new()));
}

fn sent_plan(command: Command) -> Plan {
    Plan::Send(Request {
        command,
        wait: Wait::Reply(Reply::Tasks),
    })
}

#[test]
fn a_setup_that_resumes_or_finishes_outside_the_interview_offers_no_way_out() {
    let mut state = open();
    let text = state.apply(Event::CreationResumed {
        mode: CreatorMode::NewProject,
        steps: vec![polywright_core::CreationProgress {
            step: CreationStep::Jobs,
            state: StepState::Running,
            detail: None,
            retries: Vec::new(),
        }],
        finished: false,
        spend: Default::default(),
    });
    assert_eq!(
        text,
        "Setting the project up, where it was left:\n  Jobs: running\n"
    );
    assert!(state.setup_in_hand());
    // What it cost prints as the card says it, when it changes.
    let mut spend = polywright_core::creation::SetupSpend::default();
    spend.turns = polywright_core::spend::CallSpend {
        priced_micros: 420_000,
        calls: 1,
        unpriced: false,
    };
    let text = state.apply(Event::SetupSpent(spend.clone()));
    assert_eq!(text, "Setup so far: $0.42\n");
    assert_eq!(state.apply(Event::SetupSpent(spend)), "");
    let text = state.apply(Event::CreationFinished {
        conversation: conversation(),
        made: Vec::new(),
    });
    assert_eq!(
        text,
        "Setup finished (workspace ready):\n  Jobs: running\nStill running by itself: Jobs.\nSetup: $0.42\n"
    );
    assert_eq!(state.plan(Input::Empty), Plan::Say(String::new()));
    // The project's own calls are History's and the window's, not a line.
    let calls = polywright_core::spend::CallLedger::default();
    assert_eq!(state.apply(Event::CallsSpent(calls)), "");
}

fn unknown(request: &str) -> Event {
    Event::CapabilityNeeded {
        request: CapabilityRequestId(request.to_string()),
        for_what: "Music maker".to_string(),
        needs: vec![polywright_core::capability::ContentNeed {
            mime: "audio/*".to_string(),
            direction: polywright_core::capability::Direction::Write,
            why: String::new(),
            purpose: Some("music".to_string()),
        }],
        status: polywright_core::capability::CapabilityStatus::Unknown,
        holds: None,
    }
}

use polywright_core::CapabilityRequestId;

fn cap(request: &str) -> CapabilityRequestId {
    CapabilityRequestId(request.to_string())
}

#[test]
fn a_model_request_prints_its_choices_and_needs_the_user() {
    let mut state = ChatState::default();
    state.apply(opened(Vec::new(), true));
    state.expect(Wait::Turn);
    state.apply(step(CreationStep::Jobs, StepState::Running));
    assert!(!state.done());
    // The interview's turn ends; setting up goes on.
    state.apply(finished());
    assert!(!state.done());
    let text = state.apply(unknown("cap_1"));
    assert!(
        text.starts_with(
            "model request 1, for Music maker: needs a model that can write audio/* for music.\n  \
             No model you have can. /research 1"
        ),
        "{text}"
    );
    assert!(state.done(), "setting up waits on the user's answer");
    assert_eq!(state.plan(Input::Requests), Plan::Say(text));
}

#[test]
fn allow_and_dismiss_send_their_commands_and_wait_for_the_service() {
    let mut state = open();
    state.apply(unknown("cap_1"));
    let plan = state.plan(Input::Research {
        request: None,
        brave_key: false,
    });
    assert_eq!(
        plan,
        Plan::SendAll {
            said: "model request 1: web search allowed.\n".to_string(),
            commands: vec![Command::AllowWebResearch {
                request: cap("cap_1"),
                allow: true,
                brave_key: None,
            }],
            wait: Wait::Settle,
        }
    );
    state.expect(Wait::Settle);
    assert!(!state.done(), "the answer is under way");
    assert_eq!(
        state.apply(Event::ScoutStarted {
            request: cap("cap_1"),
        }),
        "model request 1: searching the web for a model...\n"
    );
    assert!(!state.done());
    let found = state.apply(Event::ScoutFinished {
        request: cap("cap_1"),
        unconnected: None,
        finding: None,
    });
    assert!(found.contains("found no model"), "{found}");
    assert!(state.done());
    // A refusal puts it back where it was.
    state.plan(Input::Research {
        request: Some(1),
        brave_key: false,
    });
    state.expect(Wait::Settle);
    assert!(!state.done());
    state.apply(Event::Refused {
        subject: Subject::Capability(cap("cap_1")),
        message: "Couldn't install the web search tools".to_string(),
    });
    assert!(state.done());

    assert_eq!(
        state.plan(Input::Dismiss(None)),
        Plan::SendAll {
            said: "model request 1 dismissed.\n".to_string(),
            commands: vec![Command::DismissCapability(cap("cap_1"))],
            wait: Wait::Settle,
        }
    );
    assert_eq!(
        state.plan(Input::Decline(None)),
        Plan::Say("No model request is waiting for /decline.\n".to_string())
    );
    state.apply(unknown("cap_2"));
    assert_eq!(
        state.plan(Input::Decline(Some(2))),
        Plan::SendAll {
            said: "model request 2: web search declined; the request is closed.\n".to_string(),
            commands: vec![Command::AllowWebResearch {
                request: cap("cap_2"),
                allow: false,
                brave_key: None,
            }],
            wait: Wait::Settle,
        }
    );
    assert_eq!(
        state.plan(Input::Usage(super::super::input::SCRIPT_USAGE)),
        Plan::Say(super::super::input::SCRIPT_USAGE.to_string())
    );
}

#[test]
fn a_key_is_read_from_the_line_after_the_command() {
    let mut state = open();
    let offer = polywright_core::capability::ProviderOffer {
        provider: polywright_core::capability::ProviderInfo {
            id: "elevenlabs".to_string(),
            name: "ElevenLabs".to_string(),
            auth: polywright_core::capability::ProviderAuth::ApiKey,
            configured: false,
        },
        models: Vec::new(),
        how: polywright_core::capability::ConnectHow::ApiKey {
            provider: "elevenlabs".to_string(),
            get_key_url: None,
            steps: Vec::new(),
        },
    };
    state.apply(Event::CapabilityNeeded {
        request: cap("cap_1"),
        for_what: String::new(),
        needs: Vec::new(),
        status: polywright_core::capability::CapabilityStatus::NeedsProvider {
            offer: offer.clone(),
        },
        holds: None,
    });
    let ask = state.plan(Input::Connect(None));
    assert_eq!(
        ask,
        Plan::Say(
            "Give the ElevenLabs key on the next line. It goes straight to Leviath, and is \
             never shown or kept.\n"
                .to_string()
        )
    );
    assert_eq!(
        state.plan(Input::Message("sk-123".to_string())),
        Plan::SendAll {
            said: "model request 1: connecting elevenlabs, with its key.\n".to_string(),
            commands: vec![Command::ConnectProvider {
                request: cap("cap_1"),
                how: offer.how.clone(),
                key: Some(Secret::new("sk-123".to_string())),
            }],
            wait: Wait::Settle,
        }
    );
    // A connect that is refused can be tried again; a line that isn't a key
    // sends nothing.
    state.apply(Event::Refused {
        subject: Subject::Capability(cap("cap_1")),
        message: "Couldn't connect".to_string(),
    });
    state.plan(Input::Connect(Some(1)));
    assert_eq!(state.plan(Input::Tasks), Plan::Say(NO_KEY.to_string()));
    // In a terminal, the key is never asked for.
    state.terminal = true;
    assert_eq!(
        state.plan(Input::Connect(Some(1))),
        Plan::Say(super::super::capability::KEY_FROM_TERMINAL.to_string())
    );
    // A script, approved.
    assert_eq!(
        state.plan(Input::Script {
            request: None,
            approve: true,
        }),
        Plan::Say("No model request is waiting for /script.\n".to_string())
    );
}

#[test]
fn a_sign_in_and_a_met_request_print_their_lines() {
    let mut state = open();
    state.apply(unknown("cap_1"));
    assert_eq!(
        state.apply(Event::CapabilitySignIn {
            request: cap("cap_1"),
            url: "https://codex.dev/login".to_string(),
            code: None,
        }),
        "model request 1: finish signing in at https://codex.dev/login. PolyWright checks \
         every few seconds; /dismiss 1 drops the request.\n"
    );
    state.expect(Wait::Settle);
    assert!(!state.done(), "a sign-in under way holds the wait");
    assert_eq!(
        state.apply(Event::CapabilityResolved {
            request: cap("cap_1"),
            route: polywright_core::capability::ModelRoute {
                provider: "codex".to_string(),
                model: "gpt-image".to_string(),
            },
        }),
        "model request 1 met: gpt-image.\n"
    );
    assert!(state.done());
}

#[test]
fn a_sign_in_says_where_to_finish_it() {
    let mut state = open();
    let shown = state.apply(Event::OpenInBrowser {
        url: "https://auth.example/codex".to_string(),
    });
    assert!(
        shown.ends_with("Finish signing in in your browser: https://auth.example/codex\n"),
        "{shown:?}"
    );
}

/// A task's approval arriving mid-reply is printed on a line of its own,
/// but the wait goes on until the reply ends, so the rest of the reply is
/// not cut up by prompts.
#[test]
fn an_approval_mid_reply_waits_for_the_reply_to_end() {
    let mut state = open();
    state.expect(Wait::Turn);
    let printed = feed(
        &mut state,
        vec![
            started(),
            Event::TaskUpdated(Box::new(running("task_abc123"))),
            delta("Working on "),
            needs_input("task_abc123"),
        ],
    );
    assert!(
        printed.contains("Working on \ntask #abc123 needs your input"),
        "{printed}"
    );
    assert!(!state.done(), "the reply is still streaming");
    state.apply(delta("it."));
    assert!(!state.done());
    state.apply(finished());
    assert!(
        state.done(),
        "the approval needs the user once the reply ends"
    );
}

/// Two workers' requests: answering the later one shows the earlier one
/// again, which is neither kept twice nor printed twice, and is answered
/// next.
#[test]
fn a_request_shown_again_is_kept_and_printed_once() {
    let mut state = open();
    assert!(!state.apply(approval("task_abc123", "w1", &[])).is_empty());
    assert!(!state.apply(approval("task_abc123", "w2", &[])).is_empty());
    assert_eq!(
        sent(state.plan(Input::Approve(None))),
        answered("task_abc123", "w2", TaskAnswer::Allow { note: None })
    );
    // The Project Agent shows the next waiting request: w1, again.
    assert_eq!(state.apply(approval("task_abc123", "w1", &[])), "");
    assert_eq!(
        sent(state.plan(Input::Approve(None))),
        answered("task_abc123", "w1", TaskAnswer::Allow { note: None })
    );
    assert_eq!(
        state.plan(Input::Approve(None)),
        Plan::Say(NO_TASK_INPUT.to_string())
    );
}

/// A request settled elsewhere (answered in Leviath, timed out) is no
/// longer answerable here, and no longer holds the chat; a task that runs
/// again has none left.
#[test]
fn a_request_settled_elsewhere_goes() {
    let mut state = open();
    state.apply(approval("task_abc123", "w1", &[]));
    state.apply(approval("task_abc123", "w2", &[]));
    assert!(state.done(), "two requests wait on the user");
    let settled = state.apply(Event::TaskInputSettled {
        task: TaskId("task_abc123".to_string()),
        interaction: "w2".to_string(),
    });
    assert_eq!(settled, "");
    assert_eq!(
        sent(state.plan(Input::Approve(None))),
        answered("task_abc123", "w1", TaskAnswer::Allow { note: None })
    );
    state.apply(approval("task_abc123", "w3", &[]));
    // Still waiting on the user, it keeps its request.
    let waiting = record(
        "task_abc123",
        TaskStatus::NeedsAttention {
            reason: "shell: npm test".to_string(),
        },
        TaskDisposition::Pending,
    );
    state.apply(Event::TaskUpdated(Box::new(waiting)));
    assert!(state.done(), "w3 still waits");
    state.apply(Event::TaskUpdated(Box::new(running("task_abc123"))));
    assert_eq!(
        state.plan(Input::Approve(None)),
        Plan::Say(NO_TASK_INPUT.to_string())
    );
}

#[test]
fn each_scope_says_what_the_backend_says_it_covers() {
    // A compound line: Leviath's run scope covers only `npm test`, and the
    // user sees that before choosing /approve task.
    let mut state = open();
    let options = vec![
        polywright_core::AnswerChoice::new("allow", "Allow once"),
        polywright_core::AnswerChoice::new("allow-stage", "Allow npm test for this stage"),
        polywright_core::AnswerChoice::new(
            "allow-run",
            "Allow for this run (nothing reusable - it will ask again)",
        ),
        polywright_core::AnswerChoice::new("deny", "Deny"),
    ];
    let printed = state.apply(Event::TaskNeedsInput {
        task: TaskId("task_abc123".to_string()),
        interaction: "i1".to_string(),
        prompt: "shell: node --check app.js && npm test".to_string(),
        door: Door::TwoWay,
        options,
        call: None,
    });
    // The run scope keeps nothing, so it is not offered; what the step's
    // covers leaves out is said under it.
    assert!(
        printed.contains(&format!(
            "For longer: /approve step (covers: npm test), /approve all.\n  {COVERS_ONLY}\n"
        )),
        "{printed}"
    );
    assert!(!printed.contains(ONLY_ONCE), "{printed}");
    // The scope asked for keeps nothing, and the other one is on offer:
    // that is what `/approve task` says, not that nothing can be allowed.
    assert_eq!(
        state.plan(Input::ApproveFor(Scope::Task)),
        Plan::Say(
            "/approve task keeps nothing for this request, so it would allow it only once; \
             /approve step (covers: npm test) is on offer, or /approve allows it once.\n"
                .to_string()
        )
    );
    assert_eq!(
        sent(state.plan(Input::ApproveFor(Scope::Step))),
        answered("task_abc123", "i1", TaskAnswer::option("allow-stage"))
    );
}

#[test]
fn a_step_that_keeps_nothing_points_at_the_task_that_does() {
    // A stage grant covers the line for now, so the stage keeps nothing
    // new, while the run would keep `npm test` past the stage.
    let mut state = open();
    let options = vec![
        polywright_core::AnswerChoice::new("allow", "Allow once"),
        polywright_core::AnswerChoice::new(
            "allow-stage",
            "Allow for this stage (nothing reusable - it will ask again)",
        ),
        polywright_core::AnswerChoice::new("allow-run", "Allow npm test for this run"),
        polywright_core::AnswerChoice::new("deny", "Deny"),
    ];
    let printed = state.apply(Event::TaskNeedsInput {
        task: TaskId("task_abc123".to_string()),
        interaction: "i1".to_string(),
        prompt: "shell: npm test".to_string(),
        door: Door::TwoWay,
        options,
        call: None,
    });
    assert!(
        printed.contains("For longer: /approve task (covers: npm test), /approve all."),
        "{printed}"
    );
    assert_eq!(
        state.plan(Input::ApproveFor(Scope::Step)),
        Plan::Say(
            "/approve step keeps nothing for this request, so it would allow it only once; \
             /approve task (covers: npm test) is on offer, or /approve allows it once.\n"
                .to_string()
        )
    );
}

#[test]
fn a_command_leviath_keeps_nothing_of_is_offered_only_once_and_says_why() {
    // Live run 8: `G=/Applications/Godot.app/Contents/MacOS/Godot; $G
    // --version` was offered "/approve task", which kept nothing, and the
    // task asked again for the same programs seconds later.
    let mut state = open();
    let nothing = |scope| format!("Allow for this {scope} (nothing reusable - it will ask again)");
    let options = vec![
        polywright_core::AnswerChoice::new("allow", "Allow once"),
        polywright_core::AnswerChoice::new("allow-stage", &nothing("stage")),
        polywright_core::AnswerChoice::new("allow-run", &nothing("run")),
        polywright_core::AnswerChoice::new("deny", "Deny"),
    ];
    let printed = state.apply(Event::TaskNeedsInput {
        task: TaskId("task_abc123".to_string()),
        interaction: "i1".to_string(),
        prompt: "shell: G=/opt/godot; $G --version".to_string(),
        door: Door::TwoWay,
        options,
        call: None,
    });
    assert_eq!(
        printed,
        format!(
            "task #abc123 needs your input: shell: G=/opt/godot; $G --version\n  \
             /approve [NOTE] lets it go ahead once; /deny [NOTE] refuses.\n  \
             {ONLY_ONCE}\n  For longer: /approve all.\n"
        )
    );
    // `/approve task` is not taken for more than it gives.
    assert_eq!(
        state.plan(Input::ApproveFor(Scope::Task)),
        Plan::Say(format!("{ONLY_ONCE} /approve allows it once.\n"))
    );
    assert_eq!(
        sent(state.plan(Input::Approve(None))),
        answered("task_abc123", "i1", TaskAnswer::Allow { note: None })
    );
}

fn failed_finished(summary: &str) -> Event {
    added(message(
        Role::System,
        MessageContent::TaskFinished {
            task: TaskId("task_abc123".to_string()),
            status: TaskStatus::Failed {
                message: "tests failed".to_string(),
            },
            summary: summary.to_string(),
            details: None,
        },
    ))
}

/// A failed task that changed nothing.
fn failed(id: &str) -> TaskRecord {
    let mut failed = record(
        id,
        TaskStatus::Failed {
            message: "tests failed".to_string(),
        },
        TaskDisposition::Pending,
    );
    failed.result = Some(TaskResult::default());
    failed
}

#[test]
fn a_failed_task_s_message_is_printed_once() {
    // Its status line first: the finished line repeats nothing.
    let mut state = open();
    let text = feed(
        &mut state,
        vec![
            Event::TaskUpdated(Box::new(failed("task_abc123"))),
            failed_finished("tests failed"),
        ],
    );
    assert_eq!(
        text,
        "task #abc123 (coder: Add due dates): failed: tests failed\n"
    );
    // Its finished line first: the status line is not printed again.
    let mut state = open();
    let text = feed(
        &mut state,
        vec![
            failed_finished("tests failed"),
            Event::TaskUpdated(Box::new(failed("task_abc123"))),
        ],
    );
    assert_eq!(text, "task #abc123 finished, failed: tests failed\n");
    // A summary that says more is kept, once.
    let mut state = open();
    let text = state.apply(failed_finished("tests failed: 2 of 9 in app.test.js"));
    assert_eq!(
        text,
        "task #abc123 finished, failed: tests failed: 2 of 9 in app.test.js\n"
    );
    let text = state.apply(failed_finished("The build broke."));
    assert_eq!(
        text,
        "task #abc123 finished, failed: tests failed: The build broke.\n"
    );
}

#[test]
fn an_approval_is_printed_once() {
    let mut state = open();
    let asked = state.apply(approval("task_abc123", "i1", &[]));
    assert!(asked.contains("needs your input"), "{asked}");
    let waiting = record(
        "task_abc123",
        TaskStatus::NeedsAttention {
            reason: "shell: npm test".to_string(),
        },
        TaskDisposition::Pending,
    );
    assert_eq!(
        state.apply(Event::TaskUpdated(Box::new(waiting.clone()))),
        ""
    );
    // Waiting on nothing it printed, it still says so.
    let mut state = open();
    let text = state.apply(Event::TaskUpdated(Box::new(waiting)));
    assert!(text.contains("needs attention: shell: npm test"), "{text}");
}

fn proposed(n: &str, id: &str, name: &str) -> Event {
    Event::SpecialistProposed {
        proposal: polywright_core::SpecialistProposalId(format!("prop_{n}")),
        specialist: crate::fakes::specialist(id, name),
        issues: Vec::new(),
    }
}

/// Setup's standing as run 8 printed it.
fn agents_standing(detail: &str) -> Event {
    Event::CreationProgress(polywright_core::CreationProgress {
        step: CreationStep::Agents,
        state: StepState::Done,
        detail: Some(detail.to_string()),
        retries: Vec::new(),
    })
}

#[test]
fn setup_s_proposals_print_end_the_wait_and_are_answered_here() {
    // Run 8: setup designed four agents that change files, proposed each
    // for the user's OK, and the chat printed nothing and could not answer.
    let mut state = ChatState::default();
    state.apply(opened(Vec::new(), true));
    state.apply(step(CreationStep::Agents, StepState::Running));
    state.expect(Wait::Settle);
    assert!(!state.done(), "setting up holds the wait");
    let shown = state.apply(proposed("1", "game-coder", "Game Coder"));
    assert!(
        shown.starts_with(
            "agent proposal 1: New specialist: Game Coder (changes files), waiting for your OK\n"
        ),
        "{shown}"
    );
    assert!(shown.ends_with("/decline 1 doesn't.\n"), "{shown}");
    assert!(state.done(), "the user is needed");
    let shown = state.apply(proposed("2", "level-designer", "Level Designer"));
    assert!(shown.starts_with("agent proposal 2: "), "{shown}");

    // The standing names them; the chat says how to give the OK.
    let standing = state.apply(agents_standing(
        "3 of 7 made; waiting for your OK: Game Coder, Level Designer",
    ));
    assert_eq!(
        standing,
        "setup: Agents: done (3 of 7 made; waiting for your OK: Game Coder, Level Designer)\n  \
         Waiting for your OK: Game Coder (agent proposal 1), Level Designer (agent proposal 2). \
         /accept N adds one and /decline N doesn't; /requests shows them again.\n"
    );
    // The same standing again says nothing, the hint included.
    let again = state.apply(agents_standing(
        "3 of 7 made; waiting for your OK: Game Coder, Level Designer",
    ));
    assert_eq!(again, "");

    // Each is answered alone, in any order.
    let Plan::SendAll {
        said,
        commands,
        wait,
    } = state.plan(Input::Accept(Some(1)))
    else {
        panic!("expected commands");
    };
    assert_eq!(said, "agent proposal 1: adding Game Coder.\n");
    let one = polywright_core::SpecialistProposalId("prop_1".to_string());
    assert_eq!(commands, [Command::AcceptSpecialist(one.clone())]);
    assert_eq!(wait, Wait::Settle);
    let Plan::SendAll { commands, .. } = state.plan(Input::Decline(None)) else {
        panic!("expected commands");
    };
    let two = polywright_core::SpecialistProposalId("prop_2".to_string());
    assert_eq!(commands, [Command::DeclineSpecialist(two)]);
    state.expect(Wait::Settle);
    assert!(!state.done(), "the accepted one is being saved");
    // The agent list is no answer: a redesign keeps the agent's id.
    let listed = state.apply(Event::Agents(vec![crate::fakes::agent(
        "game-coder",
        false,
    )]));
    assert_eq!(listed, "");
    assert!(!state.done(), "still being saved");
    let added = state.apply(Event::SpecialistAccepted {
        proposal: one.clone(),
    });
    assert_eq!(
        added,
        "agent proposal 1: Added Game Coder to this project’s agents.\n"
    );
    // With none waiting, the standing is as it was.
    let standing = state.apply(agents_standing("4 of 7 made"));
    assert_eq!(standing, "setup: Agents: done (4 of 7 made)\n");
    assert_eq!(
        state.plan(Input::Requests),
        Plan::Say(super::super::capability::NO_REQUESTS.to_string())
    );
}

fn agents_designing(detail: &str) -> Event {
    Event::CreationProgress(polywright_core::CreationProgress {
        step: CreationStep::Agents,
        state: StepState::Running,
        detail: Some(detail.to_string()),
        retries: Vec::new(),
    })
}

#[test]
fn at_the_end_of_the_input_setting_up_is_waited_for_while_it_still_moves() {
    // Run 8's shape: the first proposal ended the wait at the end of the
    // input, and the process left while three agents were still designed.
    let mut state = ChatState::default();
    state.apply(opened(Vec::new(), true));
    state.apply(agents_designing("0 of 4 made; still designing B, C, D"));
    state.input_over = true;
    state.expect(Wait::Settle);
    state.apply(proposed("1", "game-coder", "Game Coder"));
    assert!(!state.done(), "agents are still being designed");
    state.apply(agents_standing(
        "0 of 4 made; waiting for your OK: Game Coder, B, C, D",
    ));
    assert!(state.done(), "everything left waits on the user");
    assert_eq!(
        state.left_waiting(),
        "Setting up waits for you: Game Coder (agent proposal 1). `polywright chat` in this \
         project shows them again to be answered.\n"
    );
    // A model request waiting while a step runs it doesn't hold: the
    // step still moves, so the wait goes on, and the chat says what for.
    let mut state = ChatState::default();
    state.apply(opened(Vec::new(), true));
    state.apply(agents_designing("still designing B"));
    state.apply(step(CreationStep::Jobs, StepState::Running));
    state.input_over = true;
    state.expect(Wait::Settle);
    let needed = |n: &str, for_what: &str, holds| Event::CapabilityNeeded {
        request: polywright_core::CapabilityRequestId(format!("cap_{n}")),
        for_what: for_what.to_string(),
        needs: Vec::new(),
        status: polywright_core::capability::CapabilityStatus::Unknown,
        holds,
    };
    state.apply(needed("1", "Composer", Some(CreationStep::Jobs)));
    assert!(!state.done(), "the Agents step still moves");
    assert_eq!(
        state.going_on(),
        "The input has ended: waiting while setting up goes on (Agents).\n"
    );
    // The step it holds, and the one left, now both wait on the user.
    state.apply(needed("2", "", Some(CreationStep::Agents)));
    assert!(state.done(), "every running step is held on the user");
    assert_eq!(state.going_on(), "");
    // Shown again as it was, a request changes nothing and prints nothing.
    assert_eq!(
        state.apply(needed("1", "Composer", Some(CreationStep::Jobs))),
        ""
    );
    assert!(state.done());
    assert!(
        state.left_waiting().starts_with(
            "Setting up waits for you: model request 1 (for Composer), model request 2."
        ),
        "{}",
        state.left_waiting()
    );
    // Once setting up is over, nothing is left to say. It ends with every
    // step over, as the service ends it.
    state.apply(agents_standing("4 of 4 made"));
    state.apply(step(CreationStep::Jobs, StepState::Done));
    state.apply(Event::CreationFinished {
        conversation: conversation(),
        made: Vec::new(),
    });
    assert_eq!(state.left_waiting(), "");
}

#[test]
fn what_the_service_shows_again_on_open_prints_nothing_and_keeps_answers() {
    // The service shows every proposal and request still waiting each time
    // a conversation opens.
    let mut state = open();
    let request = Event::CapabilityNeeded {
        request: cap("cap_1"),
        for_what: "Composer".to_string(),
        needs: Vec::new(),
        status: polywright_core::capability::CapabilityStatus::Unknown,
        holds: None,
    };
    let first = state.apply(proposed("1", "game-coder", "Game Coder"));
    assert!(first.starts_with("agent proposal 1: "), "{first}");
    let shown = state.apply(request.clone());
    assert!(
        shown.starts_with("model request 2, for Composer"),
        "{shown}"
    );
    // Both answered; the answers are under way.
    let _ = state.plan(Input::Accept(Some(1)));
    let _ = state.plan(Input::Research {
        request: Some(2),
        brave_key: false,
    });
    let again = feed(
        &mut state,
        vec![
            opened(Vec::new(), false),
            proposed("1", "game-coder", "Game Coder"),
            request.clone(),
        ],
    );
    assert!(!again.contains("agent proposal"), "{again}");
    assert!(!again.contains("model request"), "{again}");
    state.expect(Wait::Settle);
    assert!(!state.done(), "both answers are still under way");
    let listed = state.plan(Input::Requests);
    let Plan::Say(listed) = listed else {
        panic!("expected a listing");
    };
    assert!(
        listed.starts_with("agent proposal 1: adding Game Coder;"),
        "{listed}"
    );
    assert!(listed.contains("model request 2, for Composer"), "{listed}");
    // News about a request (it can be met now) still prints.
    let met = Event::CapabilityNeeded {
        request: cap("cap_1"),
        for_what: "Composer".to_string(),
        needs: Vec::new(),
        status: polywright_core::capability::CapabilityStatus::Available {
            route: polywright_core::capability::ModelRoute {
                provider: "acme".to_string(),
                model: "tune-1".to_string(),
            },
        },
        holds: None,
    };
    let news = state.apply(met);
    assert!(news.starts_with("model request 2, for Composer"), "{news}");
}

#[test]
fn an_unanswered_proposal_or_request_does_not_end_a_message_s_wait() {
    // Run 8: one left unanswered ended every later wait as it began, so
    // piped lines went in mid-turn.
    let mut state = open();
    state.apply(proposed("1", "game-coder", "Game Coder"));
    state.apply(Event::CapabilityNeeded {
        request: polywright_core::CapabilityRequestId("cap_1".to_string()),
        for_what: String::new(),
        needs: Vec::new(),
        status: polywright_core::capability::CapabilityStatus::Unknown,
        holds: None,
    });
    state.expect(Wait::Turn);
    assert!(!state.done(), "the turn has not started");
    state.apply(started());
    let shown = state.apply(proposed("2", "level-designer", "Level Designer"));
    assert!(shown.starts_with("agent proposal 3: "), "{shown}");
    assert!(!state.done(), "a proposal mid-turn does not hold the turn");
    state.apply(finished());
    assert!(state.done());
}

#[test]
fn setup_s_end_and_its_resumption_say_how_to_give_a_waiting_ok() {
    let hint = "  Waiting for your OK: Story Writer (agent proposal 1). /accept N adds one and \
                /decline N doesn't; /requests shows them again.\n";
    let mut state = ChatState::default();
    state.apply(proposed("1", "story", "Story Writer"));
    let resumed = state.apply(Event::CreationResumed {
        mode: CreatorMode::NewProject,
        steps: Vec::new(),
        finished: false,
        spend: Default::default(),
    });
    assert!(resumed.ends_with(hint), "{resumed}");
    let finished = state.apply(Event::CreationFinished {
        conversation: conversation(),
        made: Vec::new(),
    });
    assert!(finished.ends_with(hint), "{finished}");
}

#[test]
fn a_refused_answer_to_a_proposal_says_which_agent_waits_again() {
    let gone = "That specialist is no longer waiting for an answer.";
    let back = "agent proposal 1 (Game Coder) wasn't added, and waits for your OK again: \
                /accept 1 tries again; /decline 1 drops it.\n";
    let one = polywright_core::SpecialistProposalId("prop_1".to_string());
    let mut state = open();
    state.apply(proposed("1", "game-coder", "Game Coder"));
    let _ = state.plan(Input::Accept(None));
    // The service warns, then refuses with the same words: the warning
    // prints, and the refusal adds which agent it was about.
    let printed = feed(
        &mut state,
        vec![
            Event::Notice {
                level: NoticeLevel::Warning,
                text: gone.to_string(),
            },
            Event::Refused {
                subject: Subject::Specialist(one.clone()),
                message: gone.to_string(),
            },
        ],
    );
    assert_eq!(printed, format!("warning: {gone}\n{back}"));
    // A refusal alone prints both: a failed save, which the service keeps.
    let _ = state.plan(Input::Accept(None));
    let printed = state.apply(Event::Refused {
        subject: Subject::Specialist(one),
        message: "Couldn't save the specialist: disk full".to_string(),
    });
    assert_eq!(
        printed,
        format!("refused: Couldn't save the specialist: disk full\n{back}")
    );
    // One the chat never showed reads as any refusal.
    let other = polywright_core::SpecialistProposalId("prop_9".to_string());
    let printed = state.apply(Event::Refused {
        subject: Subject::Specialist(other),
        message: gone.to_string(),
    });
    assert_eq!(printed, format!("refused: {gone}\n"));
}

#[test]
fn into_a_pipe_a_reply_prints_once_whole_when_it_ends() {
    // Run 8: each streamed piece came out on a line of its own.
    let mut state = open();
    state.stream.whole = true;
    let printed = feed(
        &mut state,
        vec![
            started(),
            delta("Created"),
            delta(" **Forest"),
            delta(" Temple**."),
        ],
    );
    assert_eq!(printed, "", "nothing until the reply ends");
    assert!(!state.mid_reply());
    let printed = feed(
        &mut state,
        vec![
            added(text(Role::Agent, "Created **Forest Temple**.")),
            finished(),
        ],
    );
    assert_eq!(printed, "agent: Created **Forest Temple**.\n");
    // A turn that ends without its full message prints what it held, and
    // a full message after that is not printed again.
    let printed = feed(
        &mut state,
        vec![
            started(),
            delta("Stopped half"),
            delta("way\n"),
            finished(),
            added(text(Role::Agent, "Stopped halfway")),
        ],
    );
    assert_eq!(printed, "agent: Stopped halfway\n");
    // What was held prints before a conversation that opens, and is then
    // gone.
    state.apply(delta("Kept"));
    let printed = state.apply(opened(Vec::new(), false));
    assert!(
        printed.starts_with("agent: Kept\nConversation"),
        "{printed}"
    );
    assert_eq!(state.apply(finished()), "");
}

#[test]
fn into_a_pipe_what_comes_mid_reply_prints_after_the_reply_so_far() {
    // Held to the turn's end, the reply came out after a notice that
    // followed it: "polywright: the model failed", then the reply.
    let mut state = open();
    state.stream.whole = true;
    let printed = feed(
        &mut state,
        vec![
            started(),
            delta("Working on"),
            delta(" it."),
            added(text(Role::System, "the model failed")),
            delta(" Retrying."),
            added(text(Role::Agent, "Working on it. Retrying.")),
            finished(),
        ],
    );
    assert_eq!(
        printed,
        "agent: Working on it.\npolywright: the model failed\nagent: Retrying.\n"
    );
    // A held reply that is only whitespace prints nothing.
    let printed = feed(&mut state, vec![started(), delta("  \n"), finished()]);
    assert_eq!(printed, "");
}

#[test]
fn what_the_chat_says_itself_ends_an_open_reply_line() {
    // "/requests" mid-reply printed "agent: Created aagent proposal 1".
    let mut state = open();
    assert_eq!(state.apply(delta("Created a")), "agent: Created a");
    assert_eq!(
        state.say("No model requests.\n".to_string()),
        "\nNo model requests.\n"
    );
    assert!(!state.mid_reply(), "the prompt can follow");
    assert_eq!(state.say(String::new()), "");
}

#[test]
fn a_reply_line_closes_when_its_round_ends_before_a_tool_call() {
    // The service posts a round's text as the agent's message before it
    // runs the round's tool calls: the line closes there, and the prompt
    // can show during a silent call.
    let mut state = open();
    state.apply(started());
    state.apply(delta("Let me look."));
    let printed = state.apply(added(text(Role::Agent, "Let me look.")));
    assert_eq!(printed, "\n");
    assert!(!state.mid_reply());
    let doing = Event::ActivityDoing {
        id: ActivityId(1),
        task: None,
        doing: polywright_core::progress::Doing {
            stage: None,
            tool: Some("read_file".to_string()),
        },
    };
    assert_eq!(state.apply(doing), "");
    assert!(!state.mid_reply());
}

#[test]
fn a_streamed_reply_s_line_is_open_until_it_ends() {
    let mut state = open();
    assert!(!state.mid_reply());
    assert_eq!(state.apply(delta("Created")), "agent: Created");
    assert!(state.mid_reply(), "the prompt waits for its end");
    assert_eq!(state.apply(delta(" **Forest")), " **Forest");
    assert_eq!(state.apply(finished()), "\n");
    assert!(!state.mid_reply());
}
