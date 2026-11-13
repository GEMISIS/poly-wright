use std::cell::RefCell;
use std::collections::VecDeque;
use std::io;
use std::rc::Rc;

use polywright_core::conversation::{ConversationKind, Role};
use polywright_core::creation::SetupPause;
use polywright_core::{ConversationId, TurnId};

use super::*;
use crate::fakes::{ClosedPipe, FailOn, FakeService, Keys, Step, line, ready_report, text};
use crate::headless::SERVICE_STOPPED;

fn conversation() -> ConversationId {
    ConversationId("conv_1".to_string())
}

fn turn() -> TurnId {
    TurnId("turn_1".to_string())
}

/// A service that sets up, opens an empty conversation, replies "Hi there"
/// in two deltas, and lists no tasks.
fn chatty() -> FakeService {
    chatty_then(Vec::new())
}

/// [`chatty`], playing `steps` once it has nothing to answer.
fn chatty_then(steps: Vec<Step>) -> FakeService {
    FakeService::new(
        |command| match command {
            Command::LoadSetup => vec![Event::Setup(ready_report())],
            Command::OpenConversation => vec![Event::ConversationOpened {
                conversation: conversation(),
                messages: Vec::new(),
                kind: ConversationKind::ProjectAgent,
            }],
            Command::SendMessage { text: said, .. } => vec![
                Event::MessageAdded {
                    conversation: conversation(),
                    message: text(Role::User, said),
                },
                Event::TurnStarted {
                    conversation: conversation(),
                    turn: turn(),
                },
                Event::ReplyDelta {
                    conversation: conversation(),
                    turn: turn(),
                    text: "Hi".to_string(),
                },
                Event::ReplyDelta {
                    conversation: conversation(),
                    turn: turn(),
                    text: " there".to_string(),
                },
                Event::MessageAdded {
                    conversation: conversation(),
                    message: text(Role::Agent, "Hi there"),
                },
                Event::TurnFinished {
                    conversation: conversation(),
                    turn: turn(),
                },
            ],
            Command::LoadTasks => vec![Event::Tasks(Vec::new())],
            _ => Vec::new(),
        },
        steps,
    )
}

/// What a session printed, and how it ended.
struct Outcome {
    result: anyhow::Result<()>,
    out: String,
}

fn chat(service: &FakeService, typed: &'static [u8]) -> Outcome {
    let link = service.link();
    let mut keys = Keys::typing(typed);
    let mut out = Vec::new();
    let wait = || service.wait();
    let result = Session::new(&link, &mut keys, false, &mut out, &wait).run();
    Outcome {
        result,
        out: String::from_utf8(out).unwrap(),
    }
}

/// What the session prints before the first prompt.
fn opening() -> String {
    format!(
        "Setup:\n{}Conversation with the Project Agent\n{}",
        crate::setup::lines(&ready_report()),
        state::READY
    )
}

#[test]
fn a_conversation_streams_replies_and_answers_commands() {
    let service = chatty();
    let outcome = chat(&service, b"hello\n/tasks\n\n/help\n/quit\nnever read\n");
    outcome.result.unwrap();
    assert_eq!(
        outcome.out,
        format!(
            "{}{PROMPT}agent: Hi there\n{PROMPT}No tasks yet.\n{PROMPT}{PROMPT}{HELP}{PROMPT}",
            opening()
        )
    );
    assert_eq!(
        *service.commands.borrow(),
        [
            Command::LoadSetup,
            Command::OpenConversation,
            Command::LoadInbox,
            Command::LoadTasks,
            Command::ReadWorkspace,
            Command::SendMessage {
                conversation: conversation(),
                text: "hello".to_string(),
                panel: None,
                attachments: Vec::new(),
            },
            Command::LoadTasks,
        ]
    );
}

#[test]
fn the_end_of_the_input_ends_the_session() {
    let outcome = chat(&chatty(), b"");
    outcome.result.unwrap();
    assert_eq!(outcome.out, format!("{}{PROMPT}", opening()));
}

#[test]
fn what_arrives_while_the_user_types_is_shown_before_the_prompt() {
    let service = chatty();
    let link = service.link();
    let (mut input, mut out) = (Keys::typing(b""), Vec::new());
    let wait = || service.wait();
    let mut session = Session::new(&link, &mut input, false, &mut out, &wait);
    service.emit(Event::ProjectStateReady);
    session.prompt().unwrap();
    assert!(String::from_utf8(out).unwrap().ends_with(&format!(
        "(conversations and task records are git-ignored).\n{PROMPT}"
    )),);
}

/// A keyboard on which nothing is typed for the first `nones` looks, and
/// then `lines`, as a user who reads the output before typing.
struct Later {
    nones: usize,
    lines: VecDeque<Typed>,
}

impl Keyboard for Later {
    fn next(&mut self) -> Option<Typed> {
        if self.nones > 0 {
            self.nones -= 1;
            return None;
        }
        Some(self.lines.pop_front().unwrap_or(Typed::End))
    }

    fn typed(&mut self) -> Option<Typed> {
        None
    }
}

/// A keyboard that looks in turn at what it holds: a line typed, or
/// nothing yet; then the end.
struct Script(VecDeque<Option<Typed>>);

impl Keyboard for Script {
    fn next(&mut self) -> Option<Typed> {
        self.0.pop_front().unwrap_or(Some(Typed::End))
    }

    fn typed(&mut self) -> Option<Typed> {
        None
    }
}

/// Run a session on `chatty` playing `steps` while the prompt waits, typing
/// `/quit` after `nones` looks find nothing, printing to `out`.
fn idle_run(steps: Vec<Step>, nones: usize, out: &mut dyn io::Write) -> anyhow::Result<()> {
    let service = chatty_then(steps);
    let link = service.link();
    let mut keys = Later {
        nones,
        lines: VecDeque::from([line("/quit")]),
    };
    let wait = || service.wait();
    Session::new(&link, &mut keys, false, out, &wait).run()
}

/// [`idle_run`], printing to a string.
fn idle_chat(steps: Vec<Step>, nones: usize) -> String {
    let mut out = Vec::new();
    idle_run(steps, nones, &mut out).unwrap();
    String::from_utf8(out).unwrap()
}

/// Output that fails when it is asked to write the prompt alone a second
/// time: the prompt printed again after news.
#[derive(Default)]
struct NoSecondPrompt {
    prompts: usize,
}

impl io::Write for NoSecondPrompt {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.prompts += usize::from(buf == PROMPT.as_bytes());
        match self.prompts {
            2 => Err(io::Error::from(io::ErrorKind::BrokenPipe)),
            _ => Ok(buf.len()),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// What the session prints for [`Event::ProjectStateReady`].
fn news_text() -> String {
    ChatState::default().apply(Event::ProjectStateReady)
}

#[test]
fn news_while_the_prompt_waits_is_printed_at_once_with_the_prompt_again() {
    // The service speaks while nobody types: a scout that finished, say.
    // It shows up without a keypress, on a line of its own, and the prompt
    // follows, so a scripted user sees it and knows it is their turn.
    let news = vec![
        Event::TurnStarted {
            conversation: conversation(),
            turn: turn(),
        },
        Event::ProjectStateReady,
    ];
    let out = idle_chat(vec![Step::Emit(news.clone()), Step::Emit(Vec::new())], 3);
    let ready = news_text();
    assert_eq!(out, format!("{}{PROMPT}\n{ready}{PROMPT}", opening()));

    // A line typed just after the news needs no second prompt.
    let out = idle_chat(vec![Step::Emit(news.clone())], 2);
    assert_eq!(out, format!("{}{PROMPT}\n{ready}", opening()));

    // News that comes together is one block, after one line break.
    let twice = vec![Event::ProjectStateReady, Event::ProjectStateReady];
    let out = idle_chat(vec![Step::Emit(twice), Step::Emit(Vec::new())], 3);
    assert_eq!(
        out,
        format!("{}{PROMPT}\n{ready}{ready}{PROMPT}", opening())
    );

    // A prompt that can't be printed again, or a service that stops while
    // the prompt waits, ends the session with the error.
    let mut out = NoSecondPrompt::default();
    let failed = idle_run(vec![Step::Emit(news)], 3, &mut out).unwrap_err();
    assert_eq!(
        format!("{failed:#}"),
        "could not write the output: broken pipe"
    );
    let stopped = idle_run(vec![Step::Stop], 5, &mut Vec::new()).unwrap_err();
    assert_eq!(stopped.to_string(), SERVICE_STOPPED);
}

#[test]
fn a_reply_streaming_while_the_prompt_waits_is_not_cut_up_by_prompts() {
    // Run 8: a reply that streamed in while the prompt waited came out a
    // piece a line, with a prompt after each.
    let piece = |text: &str| Event::ReplyDelta {
        conversation: conversation(),
        turn: turn(),
        text: text.to_string(),
    };
    let steps = vec![
        Step::Emit(vec![
            Event::TurnStarted {
                conversation: conversation(),
                turn: turn(),
            },
            piece("Created"),
        ]),
        Step::Emit(vec![piece(" **Forest")]),
        Step::Emit(vec![piece(" Temple**.")]),
        Step::Emit(vec![Event::TurnFinished {
            conversation: conversation(),
            turn: turn(),
        }]),
        Step::Emit(Vec::new()),
    ];
    let out = idle_chat(steps, 9);
    assert_eq!(
        out,
        format!(
            "{}{PROMPT}\nagent: Created **Forest Temple**.\n{PROMPT}",
            opening()
        )
    );
}

#[test]
fn the_prompt_waits_for_a_reply_still_streaming_when_a_wait_ends() {
    // The wait for a message ends while its reply still streams (the
    // user is needed elsewhere): the prompt follows the reply's end.
    let service = FakeService::new(
        |command| match command {
            Command::LoadSetup => vec![Event::Setup(ready_report())],
            Command::OpenConversation => vec![Event::ConversationOpened {
                conversation: conversation(),
                messages: Vec::new(),
                kind: ConversationKind::ProjectAgent,
            }],
            Command::LoadTasks => vec![
                Event::Tasks(Vec::new()),
                Event::ReplyDelta {
                    conversation: conversation(),
                    turn: turn(),
                    text: "Still".to_string(),
                },
            ],
            _ => Vec::new(),
        },
        vec![
            Step::Emit(vec![Event::ReplyDelta {
                conversation: conversation(),
                turn: turn(),
                text: " going".to_string(),
            }]),
            Step::Emit(vec![Event::TurnFinished {
                conversation: conversation(),
                turn: turn(),
            }]),
            Step::Emit(Vec::new()),
        ],
    );
    let link = service.link();
    let mut keys = Script(VecDeque::from([
        Some(line("/tasks")),
        None,
        None,
        None,
        None,
        None,
        Some(line("/quit")),
    ]));
    let mut out = Vec::new();
    let wait = || service.wait();
    Session::new(&link, &mut keys, false, &mut out, &wait)
        .run()
        .unwrap();
    let out = String::from_utf8(out).unwrap();
    assert!(
        out.ends_with("No tasks yet.\nagent: Still going\nyou> "),
        "{out}"
    );
}

#[test]
fn a_service_that_stops_ends_the_session_with_an_error() {
    let outcome = chat(&FakeService::silent(vec![Step::Stop]), b"hello\n");
    assert_eq!(outcome.result.unwrap_err().to_string(), SERVICE_STOPPED);

    // Stopping after the opening fails the next message.
    let service = chatty();
    let link = service.link();
    let (mut input, mut out) = (Keys::typing(b"hello\n"), Vec::new());
    let wait = || service.wait();
    let mut session = Session::new(&link, &mut input, false, &mut out, &wait);
    session.state.conversation = Some(conversation());
    service.stop();
    let err = session.handle("hello\n").unwrap_err();
    assert_eq!(err.to_string(), SERVICE_STOPPED);
}

#[test]
fn a_message_after_the_service_stopped_fails_the_run() {
    let service = FakeService::new(
        |command| match command {
            Command::LoadSetup => vec![Event::Setup(ready_report())],
            Command::OpenConversation => vec![Event::ConversationOpened {
                conversation: conversation(),
                messages: Vec::new(),
                kind: ConversationKind::ProjectAgent,
            }],
            _ => Vec::new(),
        },
        Vec::new(),
    );
    let link = service.link();
    let (mut input, mut out) = (Keys::typing(b"hello\n"), Vec::new());
    // The service answers the opening, then stops before the inbox is read.
    let wait = || {
        service.wait();
        if service.commands.borrow().len() == 2 {
            service.stop();
        }
    };
    let result = Session::new(&link, &mut input, false, &mut out, &wait).run();
    assert_eq!(result.unwrap_err().to_string(), SERVICE_STOPPED);
}

#[test]
fn unreadable_input_fails_the_session() {
    let outcome = chat(&chatty(), b"\xff\xfe\n");
    assert_eq!(
        format!("{:#}", outcome.result.unwrap_err()),
        "could not read the input: stream did not contain valid UTF-8"
    );
}

#[test]
fn output_that_cannot_be_written_fails_the_session() {
    let service = chatty();
    let link = service.link();
    let wait = || service.wait();

    // Closed from the start: the opening cannot be shown.
    let mut input = Keys::typing(b"");
    let result = Session::new(&link, &mut input, false, &mut ClosedPipe, &wait).run();
    assert_eq!(
        format!("{:#}", result.unwrap_err()),
        "could not write the output: broken pipe"
    );

    // Closed at the prompt.
    let link = service.link();
    let mut input = Keys::typing(b"");
    let mut out = FailOn {
        needle: PROMPT,
        written: Vec::new(),
    };
    let result = Session::new(&link, &mut input, false, &mut out, &wait).run();
    assert!(result.is_err());
    assert_eq!(String::from_utf8(out.written).unwrap(), opening());

    // Closed when there is something to say about a line.
    let link = service.link();
    let mut input = Keys::typing(b"");
    let wait = || service.wait();
    let mut closed = ClosedPipe;
    let mut session = Session::new(&link, &mut input, false, &mut closed, &wait);
    assert!(session.handle("/help\n").is_err());
}

/// A service whose turn runs until it is stopped: it starts and says
/// "Thinking", and finishes only on StopTurn.
fn slow() -> FakeService {
    FakeService::new(
        |command| match command {
            Command::LoadSetup => vec![Event::Setup(ready_report())],
            Command::OpenConversation => vec![Event::ConversationOpened {
                conversation: conversation(),
                messages: Vec::new(),
                kind: ConversationKind::ProjectAgent,
            }],
            Command::SendMessage { .. } => vec![
                Event::TurnStarted {
                    conversation: conversation(),
                    turn: turn(),
                },
                Event::ReplyDelta {
                    conversation: conversation(),
                    turn: turn(),
                    text: "Thinking".to_string(),
                },
            ],
            Command::StopTurn(_) => vec![Event::TurnFinished {
                conversation: conversation(),
                turn: turn(),
            }],
            _ => Vec::new(),
        },
        Vec::new(),
    )
}

/// What a session in a terminal (or, without `interrupts`, on a pipe) did.
struct Interrupted {
    outcome: Outcome,
    /// What was typed during the wait and never taken.
    left: usize,
}

/// Run a session on `service` that types `typed` at the prompt, and types
/// `during` while it waits, once the service has taken the message.
fn interrupted(
    service: &FakeService,
    typed: &'static [u8],
    during: Vec<Typed>,
    interrupts: bool,
    out: &mut dyn Write,
) -> Interrupted {
    let link = service.link();
    let mut keys = Keys::typing(typed);
    let typing = Rc::clone(&keys.during);
    let pending = RefCell::new(Some(during));
    let wait = || {
        service.wait();
        let messaged = service
            .commands
            .borrow()
            .iter()
            .any(|command| format!("{command:?}").starts_with("SendMessage"));
        if messaged && let Some(during) = pending.borrow_mut().take() {
            typing.borrow_mut().extend(during);
        }
    };
    let mut captured = Vec::new();
    let mut tee = Tee {
        out,
        copy: &mut captured,
    };
    let result = Session::new(&link, &mut keys, interrupts, &mut tee, &wait).run();
    let left = keys.during.borrow().len();
    Interrupted {
        outcome: Outcome {
            result,
            out: String::from_utf8(captured).unwrap(),
        },
        left,
    }
}

/// Forwards to `out` and keeps a copy of whatever it accepted.
struct Tee<'a, 'b> {
    out: &'a mut dyn Write,
    copy: &'b mut Vec<u8>,
}

impl Write for Tee<'_, '_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let written = self.out.write(buf)?;
        self.copy.extend_from_slice(&buf[..written]);
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.out.flush()
    }
}

#[test]
fn stop_typed_during_a_turn_stops_it_at_once() {
    let service = slow();
    let run = interrupted(
        &service,
        b"hello\n",
        vec![line("/stop")],
        true,
        &mut io::sink(),
    );
    run.outcome.result.unwrap();
    assert_eq!(
        run.outcome.out,
        format!(
            "{}{PROMPT}{}agent: Thinking\n{PROMPT}",
            opening(),
            state::STOPPING
        )
    );
    assert_eq!(
        *service.commands.borrow(),
        [
            Command::LoadSetup,
            Command::OpenConversation,
            Command::LoadInbox,
            Command::LoadTasks,
            Command::ReadWorkspace,
            Command::SendMessage {
                conversation: conversation(),
                text: "hello".to_string(),
                panel: None,
                attachments: Vec::new(),
            },
            Command::StopTurn(conversation()),
        ]
    );
}

#[test]
fn quit_typed_during_a_turn_ends_the_session_at_once() {
    let service = slow();
    let run = interrupted(
        &service,
        b"hello\n",
        vec![line("/quit"), line("never taken")],
        true,
        &mut io::sink(),
    );
    run.outcome.result.unwrap();
    assert_eq!(run.outcome.out, format!("{}{PROMPT}", opening()));
    assert_eq!(run.left, 1, "nothing is read after /quit");
    assert_eq!(service.commands.borrow().len(), 6, "no StopTurn");
}

#[test]
fn other_lines_typed_during_a_wait_are_taken_after_it() {
    let service = chatty();
    let run = interrupted(
        &service,
        b"hello\n",
        vec![line("/tasks"), Typed::End],
        true,
        &mut io::sink(),
    );
    run.outcome.result.unwrap();
    assert_eq!(
        run.outcome.out,
        format!(
            "{}{PROMPT}agent: Hi there\n{PROMPT}No tasks yet.\n{PROMPT}",
            opening()
        )
    );
    assert_eq!(service.commands.borrow().last(), Some(&Command::LoadTasks));
}

#[test]
fn piped_input_is_read_during_a_wait_but_taken_a_line_at_a_time() {
    let service = chatty();
    let run = interrupted(
        &service,
        b"hello\n",
        vec![line("/quit")],
        false,
        &mut io::sink(),
    );
    run.outcome.result.unwrap();
    assert_eq!(
        run.outcome.out,
        format!("{}{PROMPT}agent: Hi there\n{PROMPT}", opening())
    );
    assert_eq!(run.left, 0, "the /quit was read during the wait");
}

#[test]
fn quit_typed_during_the_opening_leaves_before_it_is_over() {
    let service = chatty();
    let link = service.link();
    let mut keys = Keys::typing(b"never read\n");
    keys.during.borrow_mut().push_back(line("/quit"));
    let mut out = Vec::new();
    let wait = || service.wait();
    Session::new(&link, &mut keys, true, &mut out, &wait)
        .run()
        .unwrap();
    assert_eq!(String::from_utf8(out).unwrap(), "");
    assert_eq!(service.waits.get(), 0);
    assert_eq!(keys.lines.len(), 2, "the prompt never came");
}

#[test]
fn stop_typed_before_a_conversation_is_open_says_so() {
    let service = chatty();
    let link = service.link();
    let mut keys = Keys::typing(b"");
    keys.during.borrow_mut().push_back(line("/stop"));
    let mut out = Vec::new();
    let wait = || service.wait();
    Session::new(&link, &mut keys, true, &mut out, &wait)
        .run()
        .unwrap();
    assert_eq!(
        String::from_utf8(out).unwrap(),
        format!("{}{}{PROMPT}", state::NO_CONVERSATION, opening())
    );
    assert_eq!(service.commands.borrow().len(), 5, "no StopTurn");
}

#[test]
fn a_read_that_failed_during_a_wait_fails_the_session_after_it() {
    let service = chatty();
    let run = interrupted(
        &service,
        b"hello\n",
        vec![Typed::Failed(io::Error::other("the terminal went away"))],
        true,
        &mut io::sink(),
    );
    assert_eq!(
        format!("{:#}", run.outcome.result.unwrap_err()),
        "could not read the input: the terminal went away"
    );
    assert!(
        run.outcome
            .out
            .ends_with(&format!("agent: Hi there\n{PROMPT}")),
        "{}",
        run.outcome.out
    );
}

#[test]
fn a_stop_that_cannot_be_sent_or_shown_fails_the_session() {
    // The service stopped: the StopTurn cannot be sent.
    let service = slow();
    let link = service.link();
    let mut keys = Keys::typing(b"hello\n");
    let typing = Rc::clone(&keys.during);
    let wait = || {
        service.wait();
        if service.commands.borrow().len() == 4 {
            typing.borrow_mut().push_back(line("/stop"));
            service.stop();
        }
    };
    let mut out = Vec::new();
    let err = Session::new(&link, &mut keys, true, &mut out, &wait)
        .run()
        .unwrap_err();
    assert_eq!(err.to_string(), SERVICE_STOPPED);

    // The output is closed: the stop cannot be shown.
    let service = slow();
    let mut out = FailOn {
        needle: state::STOPPING,
        written: Vec::new(),
    };
    let run = interrupted(&service, b"hello\n", vec![line("/stop")], true, &mut out);
    assert_eq!(
        format!("{:#}", run.outcome.result.unwrap_err()),
        "could not write the output: broken pipe"
    );
}

#[test]
fn stop_piped_in_during_a_turn_stops_it_at_once() {
    let service = slow();
    let run = interrupted(
        &service,
        b"hello\n",
        vec![line("/stop")],
        false,
        &mut io::sink(),
    );
    run.outcome.result.unwrap();
    assert_eq!(
        service.commands.borrow().last(),
        Some(&Command::StopTurn(conversation()))
    );
    assert!(
        run.outcome.out.contains(state::STOPPING),
        "{}",
        run.outcome.out
    );
}

/// A service whose message starts setting up, which finishes on the next
/// wait.
fn setting_up() -> FakeService {
    use polywright_core::{CreationProgress, CreationStep, StepState};
    let progress = |state| {
        Event::CreationProgress(CreationProgress {
            step: CreationStep::Jobs,
            state,
            detail: None,
            retries: Vec::new(),
        })
    };
    FakeService::new(
        move |command| match command {
            Command::LoadSetup => vec![Event::Setup(ready_report())],
            Command::OpenConversation => vec![Event::ConversationOpened {
                conversation: conversation(),
                messages: Vec::new(),
                kind: ConversationKind::ProjectAgent,
            }],
            Command::LoadTasks => vec![Event::Tasks(Vec::new()), progress(StepState::Running)],
            _ => Vec::new(),
        },
        vec![
            Step::Emit(Vec::new()),
            Step::Emit(vec![
                progress(StepState::Done),
                Event::CreationFinished {
                    conversation: conversation(),
                    made: Vec::new(),
                },
            ]),
        ],
    )
}

#[test]
fn the_end_of_the_input_waits_for_setting_up_to_be_over() {
    let service = setting_up();
    let outcome = chat(&service, b"/tasks\n");
    outcome.result.unwrap();
    assert!(
        outcome.out.ends_with(
            "you> No tasks yet.\nyou> The input has ended: waiting while setting up goes on \
             (Jobs).\nsetup: Jobs: done\nSetup finished (workspace ready):\n  Jobs: done\n"
        ),
        "{}",
        outcome.out
    );
    // What it waits for can't be said: the session fails.
    let service = setting_up();
    let link = service.link();
    let mut keys = Keys::typing(b"/tasks\n");
    let mut out = FailOn {
        needle: "The input has ended",
        written: Vec::new(),
    };
    let wait = || service.wait();
    let failed = Session::new(&link, &mut keys, false, &mut out, &wait)
        .run()
        .unwrap_err();
    assert_eq!(
        format!("{failed:#}"),
        "could not write the output: broken pipe"
    );
}

/// Setting up whose agents are designed one by one, each proposed for the
/// user's OK, until both wait on them.
fn agents_waiting() -> FakeService {
    use polywright_core::{CreationProgress, CreationStep, StepState};
    let agents = |state, detail: &str| {
        Event::CreationProgress(CreationProgress {
            step: CreationStep::Agents,
            state,
            detail: Some(detail.to_string()),
            retries: Vec::new(),
        })
    };
    let proposed = |n: &str, name: &str| Event::SpecialistProposed {
        proposal: polywright_core::SpecialistProposalId(format!("prop_{n}")),
        specialist: crate::fakes::specialist(n, name),
        issues: Vec::new(),
    };
    let first = proposed("1", "Game Coder");
    FakeService::new(
        move |command| match command {
            Command::LoadSetup => vec![Event::Setup(ready_report())],
            Command::OpenConversation => vec![Event::ConversationOpened {
                conversation: conversation(),
                messages: Vec::new(),
                kind: ConversationKind::ProjectAgent,
            }],
            Command::LoadTasks => vec![
                Event::Tasks(Vec::new()),
                agents(
                    StepState::Running,
                    "still designing Game Coder, Story Writer",
                ),
                first.clone(),
            ],
            _ => Vec::new(),
        },
        vec![
            Step::Emit(vec![proposed("2", "Story Writer")]),
            Step::Emit(vec![agents(
                StepState::Done,
                "0 of 2 made; waiting for your OK: Game Coder, Story Writer",
            )]),
        ],
    )
}

#[test]
fn the_end_of_the_input_leaves_once_setting_up_waits_only_on_the_user() {
    // Run 8's shape: the first agent proposed ended the wait at the end of
    // the input while the others were still being designed.
    let outcome = chat(&agents_waiting(), b"/tasks\n");
    outcome.result.unwrap();
    assert!(
        outcome.out.ends_with(
            "Setting up waits for you: Game Coder (agent proposal 1), Story Writer (agent \
             proposal 2). `polywright chat` in this project shows them again to be answered.\n"
        ),
        "{}",
        outcome.out
    );
    assert!(
        outcome.out.contains("agent proposal 2: "),
        "{}",
        outcome.out
    );
    // What waits can't be said: the session fails.
    let service = agents_waiting();
    let link = service.link();
    let mut keys = Keys::typing(b"/tasks\n");
    let mut out = FailOn {
        needle: "Setting up waits",
        written: Vec::new(),
    };
    let wait = || service.wait();
    let failed = Session::new(&link, &mut keys, false, &mut out, &wait)
        .run()
        .unwrap_err();
    assert_eq!(
        format!("{failed:#}"),
        "could not write the output: broken pipe"
    );
}

#[test]
fn a_model_request_answer_sends_every_command_it_takes() {
    use polywright_core::CapabilityRequestId;
    use polywright_core::capability::{CapabilityStatus, ConnectHow, ScoutFinding};
    let request = CapabilityRequestId("cap_1".to_string());
    let script = ConnectHow::Script {
        name: "acme".to_string(),
        source: "x".to_string(),
        base_url: None,
        models: Vec::new(),
        needs_key: true,
        steps: Vec::new(),
    };
    let (asked, found, how) = (request.clone(), request.clone(), script.clone());
    let service = FakeService::new(
        move |command| match command {
            Command::LoadSetup => vec![Event::Setup(ready_report())],
            Command::OpenConversation => vec![
                Event::ConversationOpened {
                    conversation: conversation(),
                    messages: Vec::new(),
                    kind: ConversationKind::ProjectAgent,
                },
                Event::CapabilityNeeded {
                    request: asked.clone(),
                    for_what: String::new(),
                    needs: Vec::new(),
                    status: CapabilityStatus::Unknown,
                    holds: None,
                },
                Event::ScoutFinished {
                    request: found.clone(),
                    unconnected: None,
                    finding: Some(ScoutFinding {
                        summary: "A script.".to_string(),
                        how: how.clone(),
                        sources: Vec::new(),
                        serves: Vec::new(),
                    }),
                },
            ],
            Command::ConnectProvider { .. } => vec![Event::CapabilityResolved {
                request: found.clone(),
                route: polywright_core::capability::ModelRoute {
                    provider: "acme".to_string(),
                    model: "m".to_string(),
                },
            }],
            _ => Vec::new(),
        },
        Vec::new(),
    );
    let outcome = chat(&service, b"/script approve\nsk-secret\n");
    outcome.result.unwrap();
    assert!(!outcome.out.contains("sk-secret"), "{}", outcome.out);
    assert!(outcome.out.contains("model request 1 met: m.\n"));
    assert_eq!(
        service.commands.borrow()[5..],
        [
            Command::ApproveScript {
                request: request.clone(),
                approve: true,
            },
            Command::ConnectProvider {
                request,
                how: script,
                key: Some(polywright_core::Secret::new("sk-secret".to_string())),
            },
        ]
    );
}

#[test]
fn a_service_that_stops_fails_a_model_request_answer_and_the_wait_for_setting_up() {
    use polywright_core::CapabilityRequestId;
    use polywright_core::capability::CapabilityStatus;
    // The service stops after the opening: neither the inbox nor an answer can be sent.
    let service = FakeService::new(
        |command| match command {
            Command::LoadSetup => vec![Event::Setup(ready_report())],
            Command::OpenConversation => vec![
                Event::ConversationOpened {
                    conversation: conversation(),
                    messages: Vec::new(),
                    kind: ConversationKind::ProjectAgent,
                },
                Event::CapabilityNeeded {
                    request: CapabilityRequestId("cap_1".to_string()),
                    for_what: String::new(),
                    needs: Vec::new(),
                    status: CapabilityStatus::Unknown,
                    holds: None,
                },
            ],
            _ => Vec::new(),
        },
        Vec::new(),
    );
    let link = service.link();
    let mut keys = Keys::typing(b"/dismiss\n");
    let mut out = Vec::new();
    let wait = || {
        service.wait();
        if service.commands.borrow().len() == 2 {
            service.stop();
        }
    };
    let result = Session::new(&link, &mut keys, false, &mut out, &wait).run();
    assert_eq!(result.unwrap_err().to_string(), SERVICE_STOPPED);

    // The service stops while the project is set up, and the input ends.
    let service = FakeService::new(
        |command| match command {
            Command::LoadSetup => vec![Event::Setup(ready_report())],
            Command::OpenConversation => vec![
                Event::ConversationOpened {
                    conversation: conversation(),
                    messages: Vec::new(),
                    kind: ConversationKind::ProjectAgent,
                },
                Event::CreationProgress(polywright_core::CreationProgress {
                    step: polywright_core::CreationStep::Jobs,
                    state: polywright_core::StepState::Running,
                    detail: None,
                    retries: Vec::new(),
                }),
            ],
            _ => Vec::new(),
        },
        vec![Step::Stop],
    );
    let outcome = chat(&service, b"");
    assert_eq!(outcome.result.unwrap_err().to_string(), SERVICE_STOPPED);
}

#[test]
fn a_declined_script_and_a_dismissed_request_each_say_so() {
    use polywright_core::CapabilityRequestId;
    use polywright_core::capability::{CapabilityStatus, ConnectHow, ScoutFinding};
    let service = FakeService::new(
        |command| match command {
            Command::LoadSetup => vec![Event::Setup(ready_report())],
            Command::OpenConversation => {
                let mut events = vec![Event::ConversationOpened {
                    conversation: conversation(),
                    messages: Vec::new(),
                    kind: ConversationKind::ProjectAgent,
                }];
                for n in ["cap_1", "cap_2"] {
                    let request = CapabilityRequestId(n.to_string());
                    events.push(Event::CapabilityNeeded {
                        request: request.clone(),
                        for_what: String::new(),
                        needs: Vec::new(),
                        status: CapabilityStatus::Unknown,
                        holds: None,
                    });
                    let how = ConnectHow::Script {
                        name: "acme".to_string(),
                        source: "x".to_string(),
                        base_url: None,
                        models: Vec::new(),
                        needs_key: false,
                        steps: Vec::new(),
                    };
                    events.push(Event::ScoutFinished {
                        request,
                        unconnected: None,
                        finding: Some(ScoutFinding {
                            summary: "A script.".to_string(),
                            how,
                            sources: Vec::new(),
                            serves: Vec::new(),
                        }),
                    });
                }
                events
            }
            _ => Vec::new(),
        },
        Vec::new(),
    );
    let outcome = chat(&service, b"/script decline 1\n/dismiss 2\n");
    outcome.result.unwrap();
    let declined = "model request 1: script acme declined; the request is closed.\n";
    assert!(outcome.out.contains(declined), "{}", outcome.out);
    assert!(outcome.out.contains("model request 2 dismissed.\n"));
    // The output is closed: the confirmation cannot be shown, and nothing
    // is sent.
    let link = service.link();
    let mut keys = Keys::typing(b"/dismiss 2\n");
    let mut out = FailOn {
        needle: "dismissed",
        written: Vec::new(),
    };
    let wait = || service.wait();
    let sent = service.commands.borrow().len();
    let result = Session::new(&link, &mut keys, false, &mut out, &wait).run();
    assert_eq!(
        format!("{:#}", result.unwrap_err()),
        "could not write the output: broken pipe"
    );
    let commands = service.commands.borrow();
    assert!(
        !commands[sent..].contains(&Command::DismissCapability(CapabilityRequestId(
            "cap_2".to_string()
        )))
    );
}

/// A service whose project's setup is over, read back as it opens with
/// Writer to try again (issue #246), answering a retry with `retried`.
fn set_up_with_a_retry(retried: Vec<Event>, steps: Vec<Step>) -> FakeService {
    use polywright_core::StepState;
    let resumed = Event::CreationResumed {
        mode: CreatorMode::NewProject,
        steps: vec![crate::fakes::agents_step(
            StepState::Failed("no".to_string()),
            &[("writer", "Writer")],
        )],
        finished: true,
        spend: Default::default(),
    };
    FakeService::new(
        move |command| match command {
            Command::LoadSetup => vec![Event::Setup(ready_report())],
            Command::OpenConversation => vec![
                resumed.clone(),
                Event::ConversationOpened {
                    conversation: conversation(),
                    messages: Vec::new(),
                    kind: ConversationKind::ProjectAgent,
                },
            ],
            Command::RetrySetupAgent(_) => retried.clone(),
            _ => Vec::new(),
        },
        steps,
    )
}

/// A service whose project was closed in the middle of its setup: read back
/// as it opens, and paused at its panels, which had not started, answering
/// a continue with `continued`.
fn paused_setup(continued: Vec<Event>, steps: Vec<Step>) -> FakeService {
    use polywright_core::{CreationProgress, CreationStep, StepState};
    let resumed = Event::CreationResumed {
        mode: CreatorMode::NewProject,
        steps: vec![
            CreationProgress::new(CreationStep::SaveConfig, StepState::Done, None),
            CreationProgress::new(CreationStep::Panels, StepState::Pending, None),
        ],
        finished: false,
        spend: Default::default(),
    };
    FakeService::new(
        move |command| match command {
            Command::LoadSetup => vec![Event::Setup(ready_report())],
            Command::OpenConversation => vec![
                resumed.clone(),
                Event::CreationPaused(SetupPause::ReadBack),
                Event::ConversationOpened {
                    conversation: conversation(),
                    messages: Vec::new(),
                    kind: ConversationKind::ProjectAgent,
                },
            ],
            Command::ContinueSetup => continued.clone(),
            _ => Vec::new(),
        },
        steps,
    )
}

/// How many times the session asked `service` to continue setting up.
fn continues(service: &FakeService) -> usize {
    let sent = service.commands.borrow();
    sent.iter()
        .filter(|command| **command == Command::ContinueSetup)
        .count()
}

#[test]
fn a_paused_setup_starts_nothing_and_says_how_to_continue_at_both_ends() {
    let service = paused_setup(Vec::new(), Vec::new());
    // Opening the project is no gesture to continue, and the end of the
    // input waits for nothing: no step of it moves.
    let outcome = chat(&service, b"");
    outcome.result.unwrap();
    assert!(
        outcome.out.starts_with(&format!(
            "Setup:\n{}Setting the project up, where it was left:\n  Save the configuration: \
             done\n  Panels: waiting\nSetting up is paused. PolyWright closed before setting \
             up was over. Nothing new starts until you continue. /continue carries setting \
             up on.\n",
            crate::setup::lines(&ready_report())
        )),
        "{}",
        outcome.out
    );
    assert!(
        outcome.out.ends_with(&format!(
            "{PROMPT}Setting up is still paused: /continue, in `polywright chat` in this \
             project, carries it on.\n"
        )),
        "{}",
        outcome.out
    );
    assert_eq!(continues(&service), 0, "nothing asked for it");
}

#[test]
fn continue_carries_a_paused_setup_on_to_its_end() {
    use polywright_core::{CreationProgress, CreationStep, StepState};
    let running = Event::CreationProgress(CreationProgress::new(
        CreationStep::Panels,
        StepState::Running,
        None,
    ));
    let done = Event::CreationProgress(CreationProgress::new(
        CreationStep::Panels,
        StepState::Done,
        None,
    ));
    let over = Event::CreationFinished {
        conversation: conversation(),
        made: Vec::new(),
    };
    let service = paused_setup(vec![running], vec![Step::Emit(vec![done, over])]);
    let outcome = chat(&service, b"/continue\n");
    outcome.result.unwrap();
    assert!(
        outcome.out.ends_with(&format!(
            "{PROMPT}Setting up continues.\nsetup: Panels: running\nsetup: Panels: done\nSetup \
             finished (workspace ready):\n  Save the configuration: done\n  Panels: \
             done\n{PROMPT}"
        )),
        "{}",
        outcome.out
    );
    assert_eq!(continues(&service), 1);
}

#[test]
fn the_end_of_the_input_on_a_finished_setup_ends_the_session_at_once() {
    let service = set_up_with_a_retry(Vec::new(), Vec::new());
    let outcome = chat(&service, b"");
    outcome.result.unwrap();
    assert!(
        outcome.out.starts_with(&format!(
            "Setup:\n{}Setup finished (ready, with gaps):\n  Agents: failed: no\n",
            crate::setup::lines(&ready_report())
        )),
        "{}",
        outcome.out
    );
    assert!(outcome.out.ends_with(PROMPT), "{}", outcome.out);
}

#[test]
fn a_retry_after_setup_is_over_is_waited_for_to_its_end() {
    use polywright_core::StepState;
    let designing = Event::CreationProgress(crate::fakes::agents_step(StepState::Running, &[]));
    let made = Event::CreationProgress(crate::fakes::agents_step(StepState::Done, &[]));
    let service = set_up_with_a_retry(vec![designing], vec![Step::Emit(vec![made])]);
    let outcome = chat(&service, b"/retry\n");
    outcome.result.unwrap();
    assert!(
        outcome.out.ends_with(&format!(
            "{PROMPT}setup retry 1: designing Writer again.\nsetup: Agents: running\nsetup: \
             Agents: done\n{PROMPT}"
        )),
        "{}",
        outcome.out
    );
}
