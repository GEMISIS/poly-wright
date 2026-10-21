use polywright_core::TaskStatus;
use polywright_core::conversation::CreatorMode;

use super::*;
use crate::tests::fixtures::{conv, message, message_at, question, text, time};

fn other() -> ConversationId {
    ConversationId("conv_other".to_string())
}

fn turn(id: &str) -> TurnId {
    TurnId(id.to_string())
}

fn opened(messages: Vec<Message>) -> Conversation {
    let mut conversation = Conversation::default();
    conversation.opened(conv(), messages, ConversationKind::ProjectAgent);
    conversation
}

#[test]
fn opening_replaces_everything_and_indexes_the_history() {
    let mut conversation = Conversation {
        opening: true,
        outgoing: vec!["old".to_string()],
        ..Conversation::default()
    };
    let asked = question("q1");
    let task = TaskId("t1".to_string());
    conversation.opened(
        conv(),
        vec![
            message(Role::Agent, MessageContent::Question(asked.clone())),
            message(
                Role::User,
                MessageContent::Answer {
                    question: asked.id.clone(),
                    answer: Answer::Option(1),
                },
            ),
            message_at(
                Role::System,
                MessageContent::TaskFinished {
                    task: task.clone(),
                    status: TaskStatus::Succeeded,
                    summary: "Done".to_string(),
                    details: None,
                },
                30,
            ),
        ],
        ConversationKind::Creator(CreatorMode::NewProject),
    );
    assert_eq!(conversation.id, Some(conv()));
    assert!(conversation.kind.is_creator() && !conversation.opening);
    assert!(conversation.outgoing.is_empty());
    assert_eq!(conversation.messages.len(), 3);
    assert_eq!(conversation.questions.get(&asked.id), Some(&asked));
    assert_eq!(
        conversation.answer_to(&asked.id),
        Some((&Answer::Option(1), false))
    );
    assert_eq!(conversation.finished.get(&task), Some(&time(30)));
}

#[test]
fn events_for_another_conversation_are_ignored() {
    let mut conversation = opened(Vec::new());
    conversation.added(&other(), text(Role::User, "x"));
    conversation.turn_started(&other(), turn("a"));
    conversation.reply_delta(&other(), turn("a"), "x");
    conversation.thinking_delta(&other(), turn("a"), "x");
    conversation.turn_finished(&other(), &turn("a"));
    assert!(conversation.messages.is_empty());
    assert_eq!(conversation.turn, None);

    let mut closed = Conversation::default();
    closed.added(&conv(), text(Role::User, "x"));
    assert!(closed.messages.is_empty());
}

#[test]
fn an_echoed_message_stops_being_pending() {
    let mut conversation = opened(Vec::new());
    conversation.outgoing = vec!["one".to_string(), "two".to_string(), "one".to_string()];
    conversation.added(&conv(), text(Role::User, "one"));
    assert_eq!(conversation.outgoing, ["two", "one"]);
    conversation.added(&conv(), text(Role::User, "something else"));
    assert_eq!(conversation.outgoing, ["two", "one"]);
    assert_eq!(conversation.messages.len(), 2);
}

#[test]
fn a_turn_streams_its_reply_and_reasoning_then_ends() {
    let mut conversation = opened(Vec::new());
    conversation.stopping = true;
    conversation.turn_started(&conv(), turn("a"));
    assert!(!conversation.stopping);
    conversation.reply_delta(&conv(), turn("a"), "Hel");
    conversation.reply_delta(&conv(), turn("a"), "lo");
    conversation.thinking_delta(&conv(), turn("a"), "Reading");
    let streaming = conversation.turn.clone().expect("a turn");
    assert_eq!(
        streaming,
        Turn {
            id: turn("a"),
            reply: "Hello".to_string(),
            thinking: "Reading".to_string(),
        }
    );

    // The final reply replaces the streamed one; reasoning stays.
    conversation.added(&conv(), text(Role::Agent, "Hello."));
    let after = conversation.turn.clone().expect("still running");
    assert_eq!(
        (after.reply.as_str(), after.thinking.as_str()),
        ("", "Reading")
    );

    // Another turn's end does not end this one.
    conversation.stopping = true;
    conversation.turn_finished(&conv(), &turn("b"));
    assert!(conversation.turn.is_some() && conversation.stopping);
    conversation.turn_finished(&conv(), &turn("a"));
    assert_eq!(conversation.turn, None);
    assert!(!conversation.stopping);
}

#[test]
fn a_delta_for_a_turn_the_shell_missed_starts_it() {
    let mut conversation = opened(Vec::new());
    conversation.thinking_delta(&conv(), turn("a"), "Hm");
    conversation.reply_delta(&conv(), turn("b"), "Yes");
    assert_eq!(
        conversation.turn,
        Some(Turn {
            id: turn("b"),
            reply: "Yes".to_string(),
            thinking: String::new(),
        })
    );
    conversation.turn_finished(&conv(), &turn("b"));
    // An agent message with no turn running is just a message.
    conversation.added(&conv(), text(Role::Agent, "Later"));
    assert_eq!(conversation.turn, None);
}

#[test]
fn answers_read_as_their_words() {
    let asked = question("q1");
    let mut conversation = opened(vec![message(
        Role::Agent,
        MessageContent::Question(asked.clone()),
    )]);
    assert_eq!(conversation.answer_to(&asked.id), None);
    conversation
        .answering
        .insert(asked.id.clone(), Answer::Text("dark".to_string()));
    assert_eq!(
        conversation.answer_to(&asked.id),
        Some((&Answer::Text("dark".to_string()), true))
    );
    assert_eq!(
        conversation.answer_text(&asked.id, &Answer::Option(0)),
        "Follow the system"
    );
    assert_eq!(
        conversation.answer_text(&asked.id, &Answer::Option(5)),
        "Option 6"
    );
    let unknown = QuestionId("q9".to_string());
    assert_eq!(
        conversation.answer_text(&unknown, &Answer::Option(0)),
        "Option 1"
    );
    assert_eq!(
        conversation.answer_text(&unknown, &Answer::Text("mine".to_string())),
        "mine"
    );

    conversation.added(
        &conv(),
        message(
            Role::User,
            MessageContent::Answer {
                question: asked.id.clone(),
                answer: Answer::Text("dark".to_string()),
            },
        ),
    );
    assert!(conversation.answering.is_empty());
    assert_eq!(
        conversation.answer_to(&asked.id),
        Some((&Answer::Text("dark".to_string()), false))
    );
}

#[test]
fn a_stopped_worker_clears_what_was_waiting() {
    let mut conversation = opened(Vec::new());
    conversation.opening = true;
    conversation.stopping = true;
    conversation
        .answering
        .insert(QuestionId("q".to_string()), Answer::Option(0));
    conversation.changing.insert(DecisionId("d".to_string()));
    conversation.worker_stopped();
    assert!(!conversation.opening && !conversation.stopping);
    assert!(conversation.answering.is_empty() && conversation.changing.is_empty());
}
