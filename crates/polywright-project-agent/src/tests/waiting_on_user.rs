//! What waits on the user never holds the conversation up: a proposed
//! agent and a dispatch held for a model answer their call at once, and
//! the user's answer comes to the Project Agent later as a message of its
//! own. A proposal is kept with the project until it is answered, so a
//! close does not throw its design away.
//!
//! In live run 8 (2026-11-11, Guide me) the agent creator's design of the
//! Spell author agent waited for the user, the create_specialist call
//! waited with it, and a message sent then got no turn for 15 minutes;
//! `/stop` said nothing was running. The same run's reopen marked four
//! setup agents whose designs waited "PolyWright closed before you
//! answered its proposal", and Try again paid for each design again.

use polywright_backend::TurnItem;
use polywright_backend::tools::{CREATE_SPECIALIST, DISPATCH_SPECIALIST};
use polywright_core::conversation::MessageContent;
use polywright_core::decision::{AutonomyLevel, DecisionStatus};
use polywright_core::settings::UserSettings;
use polywright_core::specialist::ProjectSpecialist;
use polywright_core::store::StateStore;
use polywright_core::task::TaskStatus;
use polywright_core::{Command, Event, SpecialistProposalId, Subject};
use serde_json::json;

use super::routing::*;
use super::support::*;

fn guide_me() -> UserSettings {
    UserSettings {
        autonomy: AutonomyLevel::GuideMe,
        ..UserSettings::default()
    }
}

/// Wait for the next proposal.
fn proposed(h: &mut Harness) -> (SpecialistProposalId, ProjectSpecialist) {
    match h.next("a proposal", &|e| {
        matches!(e, Event::SpecialistProposed { .. })
    }) {
        Event::SpecialistProposed {
            proposal,
            specialist,
            ..
        } => (proposal, specialist),
        other => unreachable!("{other:?}"),
    }
}

/// Wait for the Project Agent to say `text`.
fn said(h: &mut Harness, text: &str) {
    h.message(
        text,
        &|c| matches!(c, MessageContent::Text { text: t } if t == text),
    );
}

/// The text the user's side of the `index`th model request ends with.
fn told(h: &mut Harness, index: usize) -> String {
    match last_item(&h.requests(index + 1)[index]) {
        TurnItem::User { text, .. } => text,
        other => panic!("{other:?}"),
    }
}

/// A design that changes files, which Guide me always proposes.
fn fixer() -> String {
    draft("mesh-fixer", false, &["read_file", "write_file"])
}

/// Ask for a specialist in a new conversation and finish its design:
/// the harness, the conversation, and the proposal.
fn proposing(
    rig: Rig,
) -> (
    Harness,
    polywright_core::ConversationId,
    SpecialistProposalId,
    ProjectSpecialist,
) {
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Fix my meshes");
    let task = h.task_started();
    answer(&h, &task, TaskStatus::Succeeded, &fixer());
    let (proposal, specialist) = proposed(&mut h);
    (h, conversation, proposal, specialist)
}

#[test]
fn a_message_sent_while_a_proposal_waits_gets_a_turn_and_the_answer_comes_later() {
    let rig = Rig::new(vec![
        calls(vec![call("c", CREATE_SPECIALIST, creating(false, vec![]))]),
        reply("It waits for your answer."),
        reply("Still waiting on you."),
        reply("Dispatching it now."),
    ])
    .settings(guide_me());
    let (mut h, conversation, proposal, _) = proposing(rig);
    // The call is answered once the design is proposed, and the turn goes
    // on: nothing holds the conversation while the user decides.
    said(&mut h, "It waits for your answer.");
    let (text, is_error) = result_of(&h.requests(2)[1], "c");
    assert!(!is_error);
    assert_eq!(
        text,
        "Proposed the specialist \"Mesh checker\" (id \"mesh-fixer\") to the user, who accepts \
         or declines it on its card. It is not saved yet, so don't dispatch it. Their answer \
         comes to you as a message: until then, tell them it waits for their answer, and carry \
         on with anything that doesn't need it."
    );
    // A message now gets its own turn at once.
    h.say(&conversation, "Is it ready?");
    said(&mut h, "Still waiting on you.");
    assert_eq!(told(&mut h, 2), "Is it ready?");
    // With no turn running, a stop says so, and that is the truth.
    h.send(Command::StopTurn(conversation.clone()));
    assert_eq!(
        h.refused(&Subject::Conversation(conversation)),
        crate::turn::NOTHING_TO_STOP
    );
    // The answer comes as a message, and the Project Agent acts on it.
    h.send(Command::AcceptSpecialist(proposal));
    said(&mut h, "Dispatching it now.");
    let note = told(&mut h, 3);
    assert!(
        note.starts_with(
            "About the specialist you proposed with create_specialist: The user accepted it: the \
             specialist \"Mesh checker\" is saved for this project."
        ),
        "{note}"
    );
    assert_eq!(
        h.rig.store.inner.load_specialists().unwrap()[0].id,
        "mesh-fixer"
    );
    h.stop();
}

#[test]
fn a_decline_comes_later_as_a_message_too() {
    let rig = Rig::new(vec![
        calls(vec![call("c", CREATE_SPECIALIST, creating(false, vec![]))]),
        reply("It waits for your answer."),
        reply("What would you like instead?"),
    ])
    .settings(guide_me());
    let (mut h, _, proposal, _) = proposing(rig);
    said(&mut h, "It waits for your answer.");
    h.send(Command::DeclineSpecialist(proposal));
    let notice = h.notice_message();
    assert!(
        notice.starts_with("You declined the Mesh checker agent"),
        "{notice}"
    );
    said(&mut h, "What would you like instead?");
    assert_eq!(
        told(&mut h, 2),
        "About the specialist you proposed with create_specialist: The user declined the \
         specialist \"Mesh checker\", so it was not saved. Don't dispatch it; ask what they want \
         instead."
    );
    assert!(h.rig.store.inner.load_specialists().unwrap().is_empty());
    h.stop();
}

#[test]
fn a_proposal_is_kept_across_a_close_and_proposed_again_as_it_was() {
    let rig = Rig::new(vec![
        calls(vec![call("c", CREATE_SPECIALIST, creating(false, vec![]))]),
        reply("It waits for your answer."),
        reply("Dispatching it now."),
    ])
    .settings(guide_me());
    let (mut h, conversation, proposal, specialist) = proposing(rig);
    said(&mut h, "It waits for your answer.");
    let rig = h.stop();
    assert!(rig.store.inner.load_specialists().unwrap().is_empty());
    let designs = rig.backend.started().len();
    // Reopened: the same proposal is shown again, and nothing is
    // designed again.
    let mut h = rig.start();
    assert_eq!(h.open(), conversation);
    let (again, kept) = proposed(&mut h);
    assert_eq!((&again, &kept), (&proposal, &specialist));
    assert_eq!(h.rig.backend.started().len(), designs);
    h.send(Command::AcceptSpecialist(again));
    let decision = match h.next("the decision", &|e| matches!(e, Event::DecisionRecorded(_))) {
        Event::DecisionRecorded(record) => record,
        other => unreachable!("{other:?}"),
    };
    assert_eq!(decision.status, DecisionStatus::Accepted);
    h.next("the agents", &|e| matches!(e, Event::Agents(_)));
    said(&mut h, "Dispatching it now.");
    let note = told(&mut h, 2);
    assert!(note.contains("The user accepted it"), "{note}");
    assert_eq!(
        h.rig.store.inner.load_specialists().unwrap()[0].id,
        "mesh-fixer"
    );
    // Answered, it is no longer kept: the next open proposes nothing.
    let rig = h.stop();
    let mut h = rig.start();
    h.open();
    h.sync();
    let shown = h.count(&|e| matches!(e, Event::SpecialistProposed { .. }));
    assert_eq!(shown, 0);
    h.stop();
}

/// A rig whose Project Agent dispatches the saved mesh checker, which
/// needs a model that reads meshes and none does, then says `replies`.
fn holding(replies: &[&str]) -> Rig {
    let mut steps = vec![calls(vec![call(
        "d",
        DISPATCH_SPECIALIST,
        dispatch_args("mesh-checker"),
    )])];
    steps.extend(replies.iter().map(|text| reply(text)));
    let rig = Rig::new(steps);
    let mut specialist = mine("mesh-checker", vec![obj()], true);
    for stage in specialist.graph["stages"].as_array_mut().unwrap() {
        stage["model"]["models"] = json!([{"provider": "acme", "model": "mesh-1"}]);
    }
    specialist.graph["stages"][0]["layout"] = layout(vec![taking("meshes", "model/stl")]);
    rig.store.inner.save_specialist(&specialist).unwrap();
    rig
}

#[test]
fn a_message_sent_while_a_dispatch_waits_for_a_model_gets_a_turn() {
    let rig = holding(&["It waits for a model.", "Nothing else yet.", "Told them."]);
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Look at my meshes");
    let (request, _) = needed(&mut h);
    said(&mut h, "It waits for a model.");
    let (text, is_error) = result_of(&h.requests(2)[1], "d");
    assert!(!is_error);
    assert_eq!(
        text,
        "Held: “Make it blue” waits for a model that can handle its content, which the user is \
         asked to connect. It starts by itself once they do, and you'll hear how it went as a \
         message; don't dispatch it again."
    );
    h.say(&conversation, "Anything else?");
    said(&mut h, "Nothing else yet.");
    assert_eq!(told(&mut h, 2), "Anything else?");
    h.send(Command::DismissCapability(request));
    said(&mut h, "Told them.");
    let note = told(&mut h, 3);
    assert!(
        note.starts_with(
            "About “Make it blue”, which waited for a model: Not run: the user dismissed the \
             request"
        ),
        "{note}"
    );
    h.stop();
}
