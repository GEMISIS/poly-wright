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
        door: Door::TwoWay,
        category: DecisionCategory::Design,
        impact: Impact::Low,
    }
}

#[test]
fn answers_read_as_the_users_choice() {
    let question = question();
    assert_eq!(
        choice_text(&question, &Answer::Option(0)).as_deref(),
        Some("This one")
    );
    assert_eq!(choice_text(&question, &Answer::Option(1)), None);
    assert_eq!(
        choice_text(&question, &Answer::Text("my own".to_string())).as_deref(),
        Some("my own")
    );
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
    ];
    for (error, hint) in cases {
        let text = explain(&error);
        assert!(text.contains(hint), "{text}");
    }
}
