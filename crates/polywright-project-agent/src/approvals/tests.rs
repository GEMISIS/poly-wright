//! Answers to a specialist's requests, in the backend's terms.

use polywright_core::AnswerChoice;
use polywright_core::task::ALLOW_STEP;

use super::*;

fn interaction(kind: InteractionKind, options: &[&str], offers: &[&str]) -> Interaction {
    Interaction {
        id: "i".to_string(),
        kind,
        prompt: "?".to_string(),
        options: options.iter().map(|o| o.to_string()).collect(),
        tool: None,
        answer_options: offers
            .iter()
            .map(|id| AnswerChoice::new(id, &id.replace('-', " ")))
            .collect(),
        call: None,
    }
}

/// A tool approval offering every answer Leviath lists for one.
fn approval() -> Interaction {
    interaction(
        InteractionKind::ToolApproval,
        &[],
        &[ALLOW_ONCE, ALLOW_STEP, ALLOW_TASK, DENY, DENY_WITH_NOTE],
    )
}

fn option(id: &str, feedback: Option<&str>) -> InteractionAnswer {
    InteractionAnswer::Option {
        id: id.to_string(),
        feedback: feedback.map(str::to_string),
    }
}

fn note() -> Option<String> {
    Some("because".to_string())
}

#[test]
fn answers_fit_what_the_specialist_asked() {
    let answer = |asked: Option<&Interaction>, answer| interaction_answer(asked, answer).unwrap();
    assert_eq!(
        answer(None, TaskAnswer::Deny { note: note() }),
        InteractionAnswer::Deny { feedback: note() }
    );
    assert_eq!(
        answer(None, TaskAnswer::Allow { note: None }),
        InteractionAnswer::Approve
    );
    let plain = interaction(InteractionKind::ToolApproval, &[], &[]);
    assert_eq!(
        answer(Some(&plain), TaskAnswer::Allow { note: None }),
        InteractionAnswer::Approve
    );
    let choice = interaction(InteractionKind::Choice, &["first", "second"], &[]);
    assert_eq!(
        answer(Some(&choice), TaskAnswer::Allow { note: None }),
        InteractionAnswer::Choice("first".to_string())
    );
    let no_options = interaction(InteractionKind::Choice, &[], &[]);
    assert_eq!(
        answer(Some(&no_options), TaskAnswer::Allow { note: None }),
        InteractionAnswer::Approve
    );
    let free = interaction(InteractionKind::FreeText, &[], &[]);
    assert_eq!(
        answer(Some(&free), TaskAnswer::Allow { note: None }),
        InteractionAnswer::Text("Yes".to_string())
    );
    assert_eq!(
        answer(Some(&free), TaskAnswer::Allow { note: note() }),
        InteractionAnswer::Text("because".to_string())
    );
    assert_eq!(
        answer(Some(&choice), TaskAnswer::Deny { note: None }),
        InteractionAnswer::Deny { feedback: None }
    );
}

#[test]
fn a_request_that_lists_its_answers_is_answered_by_their_words() {
    let asked = approval();
    let answer = |answer| interaction_answer(Some(&asked), answer).unwrap();
    assert_eq!(
        answer(TaskAnswer::Allow { note: None }),
        option(ALLOW_ONCE, None)
    );
    assert_eq!(answer(TaskAnswer::Deny { note: None }), option(DENY, None));
    assert_eq!(
        answer(TaskAnswer::Deny { note: note() }),
        option(DENY_WITH_NOTE, Some("because"))
    );
    for id in [ALLOW_STEP, ALLOW_TASK] {
        assert_eq!(answer(TaskAnswer::option(id)), option(id, None));
        // A note goes with a refusal only.
        let noted = TaskAnswer::Option {
            id: id.to_string(),
            note: note(),
        };
        assert_eq!(answer(noted), option(id, None));
    }
    let refusal = TaskAnswer::Option {
        id: DENY_WITH_NOTE.to_string(),
        note: note(),
    };
    assert_eq!(answer(refusal), option(DENY_WITH_NOTE, Some("because")));
}

#[test]
fn an_answer_the_request_does_not_offer_is_refused() {
    let once_only = interaction(InteractionKind::ToolApproval, &[], &[ALLOW_ONCE]);
    let refused = interaction_answer(Some(&once_only), TaskAnswer::option(ALLOW_STEP));
    assert_eq!(
        refused,
        Err(
            "That request can’t be answered with “allow-stage”; it may have changed. Try again."
                .to_string()
        )
    );
    // Without a list to check against, the backend decides.
    assert_eq!(
        interaction_answer(None, TaskAnswer::option(ALLOW_TASK)),
        Ok(option(ALLOW_TASK, None))
    );
    // A note without the word for it goes as a plain refusal.
    let deny_only = interaction(InteractionKind::ToolApproval, &[], &[DENY]);
    assert_eq!(
        interaction_answer(Some(&deny_only), TaskAnswer::Deny { note: note() }),
        Ok(InteractionAnswer::Deny { feedback: note() })
    );
}

#[test]
fn a_question_s_option_is_chosen_by_its_words_only_while_it_offers_it() {
    let choose = |option: &str| TaskAnswer::Choose {
        option: option.to_string(),
    };
    let asked = interaction(InteractionKind::Choice, &["Postgres", "SQLite"], &[]);
    // Any option, not only the first.
    assert_eq!(
        interaction_answer(Some(&asked), choose("SQLite")),
        Ok(InteractionAnswer::Choice("SQLite".to_string()))
    );
    let refused =
        "That question doesn’t offer “MySQL”; it may have changed. Try again.".to_string();
    assert_eq!(
        interaction_answer(Some(&asked), choose("MySQL")),
        Err(refused)
    );
    // Not a question with options, or no question at all: refused.
    let words = interaction(InteractionKind::FreeText, &["SQLite"], &[]);
    assert!(interaction_answer(Some(&words), choose("SQLite")).is_err());
    assert!(interaction_answer(None, choose("SQLite")).is_err());
}

#[test]
fn a_call_allowed_without_asking_is_allowed_for_the_rest_of_its_task_when_it_can_be() {
    assert_eq!(unasked_answer(&approval()), option(ALLOW_TASK, None));
    let plain = interaction(InteractionKind::ToolApproval, &[], &[]);
    assert_eq!(unasked_answer(&plain), InteractionAnswer::Approve);
    // Live run 8: a run scope Leviath keeps nothing of allows the call once
    // whatever it is called, so the call is allowed once.
    let mut nothing = approval();
    for option in &mut nothing.answer_options {
        if option.id == ALLOW_STEP || option.id == ALLOW_TASK {
            option.label = "Allow for this run (nothing reusable - it will ask again)".to_string();
        }
    }
    assert_eq!(unasked_answer(&nothing), option(ALLOW_ONCE, None));
}
