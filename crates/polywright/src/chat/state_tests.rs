use polywright_core::conversation::{Answer, ConversationKind, CreatorMode, MessageContent, Role};
use polywright_core::decision::{DecidedBy, DecisionCategory, DecisionStatus, Impact};
use polywright_core::setup::BackendStatus;
use polywright_core::task::TaskResult;
use polywright_core::{ActivityId, DecisionId, TurnId};

use super::super::input::{Input, Scope};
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
    assert!(first.starts_with("Setup:\n  API key:  found"), "{first}");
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
    let text = state.apply(Event::TaskUpdated(Box::new(failed)));
    assert!(text.ends_with(LAND_HINT), "{text}");
    let mut stuck = record(
        "task_def456",
        TaskStatus::Succeeded,
        TaskDisposition::Pending,
    );
    stuck.landing = Some(polywright_core::task::TaskLanding {
        problem: Some("It couldn't land.".to_string()),
        ..polywright_core::task::TaskLanding::default()
    });
    let text = state.apply(Event::TaskUpdated(Box::new(stuck.clone())));
    assert!(text.ends_with(LAND_HINT), "{text}");
    // On its way to landing: no hint.
    stuck.id = TaskId("task_ghi789".to_string());
    stuck.landing = None;
    let text = state.apply(Event::TaskUpdated(Box::new(stuck)));
    assert!(!text.contains(LAND_HINT), "{text}");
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
fn any_notice_ends_a_wait() {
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
        Event::CreationResumed {
            mode: polywright_core::conversation::CreatorMode::NewProject,
            steps: Vec::new(),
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
