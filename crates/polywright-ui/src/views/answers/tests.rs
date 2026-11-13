//! What each pick sends, and which scopes a request offers.

use polywright_core::AnswerChoice;
use polywright_core::decision::Door;

use super::*;

fn request(offers: &[&str]) -> NeedsInput {
    NeedsInput {
        interaction: "i1".to_string(),
        prompt: "Allow tool call: `shell`?".to_string(),
        door: Door::OneWay,
        options: offers.iter().map(|id| AnswerChoice::new(id, id)).collect(),
        call: None,
    }
}

fn task() -> TaskId {
    TaskId("t1".to_string())
}

fn answer(answer: TaskAnswer) -> Command {
    Command::AnswerTask {
        task: task(),
        interaction: "i1".to_string(),
        answer,
    }
}

#[test]
fn only_the_scopes_a_request_offers_are_listed_in_order() {
    let every = request(&["allow", "allow-run", "allow-stage", "deny"]);
    assert_eq!(
        scopes(&every),
        [
            (ALLOW_STEP, FOR_STEP.to_string()),
            (ALLOW_TASK, FOR_TASK.to_string())
        ]
    );
    assert_eq!(
        scopes(&request(&["allow-run"])),
        [(ALLOW_TASK, FOR_TASK.to_string())]
    );
    assert!(scopes(&request(&[])).is_empty());
    // What the backend says the scope covers is added when narrower: for
    // a compound command it may cover only part of the line. A generic
    // label keeps PolyWright's words alone.
    let compound = NeedsInput {
        options: vec![
            AnswerChoice::new("allow-stage", "Allow for this stage"),
            AnswerChoice::new("allow-run", "Allow npm test for this run"),
        ],
        ..request(&[])
    };
    assert_eq!(
        scopes(&compound),
        [
            (ALLOW_STEP, FOR_STEP.to_string()),
            (ALLOW_TASK, format!("{FOR_TASK} · covers npm test"))
        ]
    );
}

#[test]
fn a_scope_that_keeps_nothing_is_not_listed() {
    // Live run 8: "for the rest of this task" on a command Leviath keeps
    // nothing of allowed it once, and the same programs asked again.
    let nothing = NeedsInput {
        options: vec![
            AnswerChoice::new(
                "allow-stage",
                "Allow for this stage (nothing reusable - it will ask again)",
            ),
            AnswerChoice::new(
                "allow-run",
                "Allow for this run (nothing reusable - it will ask again)",
            ),
        ],
        ..request(&[])
    };
    assert!(scopes(&nothing).is_empty());
}

#[test]
fn each_pick_sends_its_answer() {
    let asked = request(&["allow", "allow-run"]);
    let note = || Some("why".to_string());
    assert_eq!(
        commands(&task(), &asked, Pick::Allow, note()),
        [answer(TaskAnswer::Allow { note: note() })]
    );
    assert_eq!(
        commands(&task(), &asked, Pick::Scope(ALLOW_STEP), None),
        [answer(TaskAnswer::option(ALLOW_STEP))]
    );
    assert_eq!(
        commands(&task(), &asked, Pick::Deny, note()),
        [answer(TaskAnswer::Deny { note: note() })]
    );
    assert!(commands(&task(), &asked, Pick::Tell, None).is_empty());
    assert_eq!(
        commands(&task(), &asked, Pick::AllowAll, None),
        [
            answer(TaskAnswer::option(ALLOW_TASK)),
            Command::SetRunWithoutAsking(true)
        ]
    );
}
