//! The inline budget: when the Project Agent's tool results tell it to hand
//! the rest to a task.

use std::sync::atomic::Ordering;

use polywright_backend::tools::{DISPATCH_SPECIALIST, LIST_DIR};
use polywright_core::{Command, Event};
use serde_json::json;

use super::support::*;
use crate::budget::{HAND_OFF_NOW, INLINE_ROUNDS};

/// What list_dir says of the project's root.
const ROOT: &str = "src/\nindex.html";

/// A round that lists the project's root, as call `c<n>`.
fn list(n: u32) -> Step {
    calls(vec![call(&format!("c{n}"), LIST_DIR, json!({}))])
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
