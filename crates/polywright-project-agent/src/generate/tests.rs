//! How a workspace generation's turn ending becomes its Panels step.

use polywright_backend::StopReason;

use super::*;

fn running(panels: &[&str]) -> Conversation {
    Conversation {
        generation: Some(Generation {
            running: true,
            panels: panels.iter().map(|panel| panel.to_string()).collect(),
        }),
        ..Conversation::default()
    }
}

#[test]
fn panels_are_counted_in_words() {
    assert_eq!(panels_label(1), "1 panel");
    assert_eq!(panels_label(2), "2 panels");
    assert_eq!(panels_label(4), "4 panels");
}

#[test]
fn a_model_failure_is_explained_in_plain_words() {
    let detail = || "detail".to_string();
    assert_eq!(
        failure(&ReasonerError::NoCredentials(detail())),
        NEEDS_MODEL
    );
    assert_eq!(failure(&ReasonerError::Unauthorized(detail())), NEEDS_MODEL);
    for error in [
        ReasonerError::RateLimited(detail()),
        ReasonerError::Transport(detail()),
        ReasonerError::Protocol(detail()),
    ] {
        assert_eq!(failure(&error), GENERATION_FAILED);
    }
}

#[test]
fn any_panel_made_means_the_step_is_done() {
    for end in [
        End::Done(StopReason::EndTurn),
        End::Waiting,
        End::Capped,
        End::Cancelled,
        End::Failed(ReasonerError::Transport("offline".to_string())),
    ] {
        let mut conversation = running(&["roadmap", "tests"]);
        assert_eq!(
            generation_outcome(&mut conversation, &end),
            Some((StepState::Done, Some("2 panels".to_string())))
        );
        assert_eq!(conversation.generation, None, "it ended");
    }
}

#[test]
fn no_panel_made_means_the_step_failed() {
    let failed = |message: &str| StepState::Failed(message.to_string());
    let cases = [
        (
            End::Failed(ReasonerError::Unauthorized("bad key".to_string())),
            failed(NEEDS_MODEL),
            Some("the API key was rejected: bad key".to_string()),
        ),
        (End::Cancelled, failed(PANELS_STOPPED), None),
        (End::Done(StopReason::EndTurn), failed(NO_PANELS), None),
        (End::Capped, failed(NO_PANELS), None),
    ];
    for (end, state, detail) in cases {
        let mut conversation = running(&[]);
        let outcome = generation_outcome(&mut conversation, &end);
        assert_eq!(outcome.as_ref().map(|(state, _)| state), Some(&state));
        if let Some(detail) = detail {
            assert_eq!(outcome.unwrap().1.unwrap(), detail);
        }
    }
}

#[test]
fn a_turn_that_was_not_a_generation_reports_nothing() {
    let mut idle = Conversation::default();
    assert_eq!(generation_outcome(&mut idle, &End::Waiting), None);
    let mut queued = Conversation {
        generation: Some(Generation::default()),
        ..Conversation::default()
    };
    assert_eq!(generation_outcome(&mut queued, &End::Waiting), None);
    assert_eq!(
        queued.generation,
        Some(Generation::default()),
        "still queued"
    );
}
