//! The inline budget: when the Project Agent's tool results tell it to hand
//! the rest to a task, and propose_panel's cap on rejected calls.

use std::sync::atomic::Ordering;

use polywright_backend::tools::{DISPATCH_SPECIALIST, LIST_DIR, PROPOSE_PANEL};
use polywright_core::store::StateStore;
use polywright_core::{Command, Event};
use serde_json::{Value, json};

use super::support::*;
use crate::budget::{HAND_OFF_NOW, INLINE_ROUNDS, PANEL_TRIES};

/// What list_dir says of the project's root.
const ROOT: &str = "src/\nindex.html";

/// A round that lists the project's root, as call `c<n>`.
fn list(n: u32) -> Step {
    calls(vec![call(&format!("c{n}"), LIST_DIR, json!({}))])
}

/// A propose_panel argument for `id` with the document `pipeui`.
fn panel(id: &str, pipeui: Value) -> Value {
    json!({"id": id, "title": "Todos", "pipeui": pipeui})
}

#[test]
fn a_hand_off_starts_the_inline_budget_again() {
    // A round short of the budget, a dispatch, a round short again, then a
    // dispatch that fails, which hands nothing off.
    let mut steps: Vec<Step> = (0..INLINE_ROUNDS - 1).map(list).collect();
    steps.push(calls(vec![call(
        "d",
        DISPATCH_SPECIALIST,
        dispatch_args("coder"),
    )]));
    steps.extend((10..10 + INLINE_ROUNDS - 1).map(list));
    steps.push(calls(vec![call(
        "bad",
        DISPATCH_SPECIALIST,
        dispatch_args("nobody"),
    )]));
    steps.push(reply("Started."));
    let count = steps.len();
    let mut h = Rig::new(steps).start();
    let conversation = h.open();
    h.say(&conversation, "Look, then build it");
    h.turn_finished();
    let last = &h.requests(count)[count - 1];
    assert_eq!(result_of(last, "c6").0, ROOT);
    assert_eq!(result_of(last, "c16").0, ROOT);
    let (failed, error) = result_of(last, "bad");
    assert!(error && failed.ends_with(HAND_OFF_NOW), "{failed}");
    h.stop();
}

#[test]
fn a_turn_that_runs_long_is_told_to_hand_off() {
    let unit = Rig::new(vec![list(0), reply("Done.")]).unit();
    // No time at all: the first round is already past it.
    unit.service.inline_ms.store(0, Ordering::SeqCst);
    unit.service.handle(Command::OpenConversation);
    let conversation = unit
        .events()
        .into_iter()
        .find_map(|event| match event {
            Event::ConversationOpened { conversation, .. } => Some(conversation),
            _ => None,
        })
        .unwrap();
    unit.service.handle(Command::SendMessage {
        conversation,
        text: "Look around".to_string(),
        panel: None,
        attachments: Vec::new(),
    });
    unit.events();
    let requests = unit.rig.reasoner.requests();
    assert_eq!(
        result_of(&requests[1], "c0").0,
        format!("{ROOT}{HAND_OFF_NOW}")
    );
}

#[test]
fn propose_panel_takes_a_document_sent_as_a_string() {
    let first = panel("todos", json!(r#"{"pipeui": 1, "ui": {"kind": "text"}}"#));
    let mut broken = panel("todos", json!(r#"{"pipeui": 1,"#));
    broken["base"] = json!(version_of(&first));
    let mut h = Rig::new(vec![
        calls(vec![
            call("s", PROPOSE_PANEL, first),
            call("broken", PROPOSE_PANEL, broken),
        ]),
        reply("Proposed."),
    ])
    .start();
    let conversation = h.open();
    h.say(&conversation, "Show my todos");
    h.turn_finished();
    let request = &h.requests(2)[1];
    assert!(result_of(request, "s").0.starts_with("Proposed the panel"));
    let (broken, error) = result_of(request, "broken");
    assert!(error, "{broken}");
    assert!(
        broken.starts_with("`pipeui` was sent as a string, and it is not JSON: "),
        "{broken}"
    );
    assert!(broken.contains("line 1, column 13: EOF"), "{broken}");
    assert!(broken.contains("it is cut short"), "{broken}");
    let saved = h.rig.store.inner.load_workspace().unwrap();
    assert_eq!(saved.views[0].doc["ui"], json!({"kind": "text"}));
    h.stop();
}

#[test]
fn propose_panel_is_refused_after_two_rejections_in_a_turn() {
    let good = || panel("todos", json!({"pipeui": 1, "ui": {"kind": "text"}}));
    let mut h = Rig::new(vec![
        calls(vec![
            call(
                "unparsed",
                PROPOSE_PANEL,
                json!({"id": "todos", "title": "T"}),
            ),
            call(
                "unchecked",
                PROPOSE_PANEL,
                panel("todos", json!({"pipeui": 1})),
            ),
            call("refused", PROPOSE_PANEL, good()),
        ]),
        reply("Handing it off."),
        calls(vec![call("again", PROPOSE_PANEL, good())]),
        reply("Proposed."),
    ])
    .start();
    let conversation = h.open();
    h.say(&conversation, "Show my todos");
    h.turn_finished();
    // A new turn has its tries again.
    h.say(&conversation, "Try once more");
    h.turn_finished();
    let requests = h.requests(4);
    assert!(
        result_of(&requests[1], "unparsed")
            .0
            .contains("missing field `pipeui`")
    );
    let (refused, error) = result_of(&requests[1], "refused");
    assert!(error, "{refused}");
    assert!(
        refused.starts_with(&format!(
            "Not run: propose_panel was rejected {PANEL_TRIES} times this turn"
        )),
        "{refused}"
    );
    assert!(
        refused.contains("Dispatch the `panel_designer`"),
        "{refused}"
    );
    assert!(
        refused.ends_with("found:\nerror[json] /ui: a panel needs a ui element"),
        "the last report, without its advice to call again: {refused}"
    );
    assert!(
        result_of(&requests[3], "again")
            .0
            .starts_with("Proposed the panel")
    );
    let saved = h.rig.store.inner.load_workspace().unwrap();
    assert_eq!(saved.views.len(), 1);
    h.stop();
}
