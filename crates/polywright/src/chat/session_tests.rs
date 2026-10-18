use polywright_core::conversation::Role;
use polywright_core::{ConversationId, TurnId};

use super::*;
use crate::fakes::{ClosedPipe, FailOn, FakeService, Step, ready_report, text};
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
    FakeService::new(
        |command| match command {
            Command::LoadSetup => vec![Event::Setup(ready_report())],
            Command::OpenConversation => vec![Event::ConversationOpened {
                conversation: conversation(),
                messages: Vec::new(),
                creator: false,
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
        Vec::new(),
    )
}

/// What a session printed, and how it ended.
struct Outcome {
    result: anyhow::Result<()>,
    out: String,
}

fn chat(service: &FakeService, typed: &[u8]) -> Outcome {
    let link = service.link();
    let mut input = typed;
    let mut out = Vec::new();
    let wait = || service.wait();
    let result = Session::new(&link, &mut input, &mut out, &wait).run();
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
            Command::SendMessage {
                conversation: conversation(),
                text: "hello".to_string(),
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
    let (mut input, mut out) = (&b""[..], Vec::new());
    let wait = || service.wait();
    let mut session = Session::new(&link, &mut input, &mut out, &wait);
    service.emit(Event::ProjectStateReady);
    session.prompt().unwrap();
    assert!(String::from_utf8(out).unwrap().ends_with(&format!(
        "(conversations and task records are git-ignored).\n{PROMPT}"
    )),);
}

#[test]
fn a_service_that_stops_ends_the_session_with_an_error() {
    let outcome = chat(&FakeService::silent(vec![Step::Stop]), b"hello\n");
    assert_eq!(outcome.result.unwrap_err().to_string(), SERVICE_STOPPED);

    // Stopping after the opening fails the next message.
    let service = chatty();
    let link = service.link();
    let (mut input, mut out) = (&b"hello\n"[..], Vec::new());
    let wait = || service.wait();
    let mut session = Session::new(&link, &mut input, &mut out, &wait);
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
                creator: false,
            }],
            _ => Vec::new(),
        },
        Vec::new(),
    );
    let link = service.link();
    let (mut input, mut out) = (&b"hello\n"[..], Vec::new());
    // The service answers the opening, then stops before the message.
    let wait = || {
        service.wait();
        if service.commands.borrow().len() == 2 {
            service.stop();
        }
    };
    let result = Session::new(&link, &mut input, &mut out, &wait).run();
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
    let mut input = &b""[..];
    let result = Session::new(&link, &mut input, &mut ClosedPipe, &wait).run();
    assert_eq!(
        format!("{:#}", result.unwrap_err()),
        "could not write the output: broken pipe"
    );

    // Closed at the prompt.
    let link = service.link();
    let mut input = &b""[..];
    let mut out = FailOn {
        needle: PROMPT,
        written: Vec::new(),
    };
    let result = Session::new(&link, &mut input, &mut out, &wait).run();
    assert!(result.is_err());
    assert_eq!(String::from_utf8(out.written).unwrap(), opening());

    // Closed when there is something to say about a line.
    let link = service.link();
    let mut input = &b""[..];
    let wait = || service.wait();
    let mut closed = ClosedPipe;
    let mut session = Session::new(&link, &mut input, &mut closed, &wait);
    assert!(session.handle("/help\n").is_err());
}
