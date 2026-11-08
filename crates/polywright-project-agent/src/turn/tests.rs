//! The loop's pure helpers.

use polywright_core::conversation::QuestionOption;
use polywright_core::decision::{DecisionCategory, Door, Impact};

use super::*;

fn question() -> Question {
    Question {
        id: QuestionId::generate(),
        prompt: "Which?".to_string(),
        options: vec![QuestionOption {
            label: "This one".to_string(),
            description: String::new(),
        }],
        recommended: None,
        allow_free_text: true,
        long_answer: false,
        door: Door::TwoWay,
        category: DecisionCategory::Design,
        impact: Impact::Low,
    }
}

#[test]
fn answers_read_as_the_users_choice() {
    let mut question = question();
    assert_eq!(
        choice_text(&question, &Answer::Option(0)),
        Ok("This one".to_string())
    );
    assert_eq!(
        choice_text(&question, &Answer::Option(1)),
        Err(NO_SUCH_OPTION)
    );
    assert_eq!(
        choice_text(&question, &Answer::Text("my own".to_string())),
        Ok("my own".to_string())
    );
    question.allow_free_text = false;
    assert_eq!(
        choice_text(&question, &Answer::Text("my own".to_string())),
        Err(OPTIONS_ONLY)
    );
    assert_eq!(
        choice_text(&question, &Answer::Option(0)),
        Ok("This one".to_string())
    );
}

#[test]
fn a_conversation_too_long_for_the_model_suggests_a_new_one() {
    for error in [
        ReasonerError::Protocol(
            "HTTP 400: This model's maximum context length is 1000000 tokens".to_string(),
        ),
        ReasonerError::Protocol("the model reported an error: context_length_exceeded".to_string()),
        ReasonerError::Transport("Prompt is too long".to_string()),
    ] {
        let text = explain(&error);
        assert!(
            text.starts_with("This conversation has grown too long for the model ("),
            "{text}"
        );
        assert!(text.contains("Start a new conversation"), "{text}");
    }
}

#[test]
fn replies_that_stop_early_explain_why() {
    assert!(
        stop_notice(StopReason::MaxTokens)
            .unwrap()
            .contains("length limit")
    );
    assert!(
        stop_notice(StopReason::Refusal)
            .unwrap()
            .contains("declined")
    );
    for stop in [
        StopReason::EndTurn,
        StopReason::ToolUse,
        StopReason::Cancelled,
    ] {
        assert_eq!(stop_notice(stop), None);
    }
}

#[test]
fn model_failures_say_what_to_do() {
    let cases = [
        (
            ReasonerError::NoCredentials("none".to_string()),
            "Add your Meta API key in Settings",
        ),
        (
            ReasonerError::Unauthorized("401".to_string()),
            "Check or replace it in Settings",
        ),
        (
            ReasonerError::RateLimited("429".to_string()),
            "Wait a moment",
        ),
        (
            ReasonerError::Transport("dns".to_string()),
            "Check your connection",
        ),
        (
            ReasonerError::Protocol("json".to_string()),
            "check for a PolyWright update",
        ),
        (
            ReasonerError::Unavailable("none".to_string()),
            "Connect one in Settings",
        ),
        (
            ReasonerError::NoModel("none".to_string()),
            "has no model to run this on",
        ),
        (
            ReasonerError::Bug("unwrap on None".to_string()),
            "Help > Report a Bug… can include it",
        ),
    ];
    for (error, hint) in cases {
        let text = explain(&error);
        assert!(text.contains(hint), "{text}");
    }
}
