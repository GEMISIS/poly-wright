//! The proposals' model: the list, the open one's own conversation, and
//! its draft.

use polywright_core::clock::Timestamp;
use polywright_core::conversation::{Message, MessageContent, Role};
use polywright_core::worker::ProposalCommand;
use polywright_core::{Command, Event, MessageId, TurnId};

use super::*;
use crate::model::Model;

pub(crate) fn proposal(id: &str, state: ProposalState) -> PanelProposal {
    PanelProposal {
        id: ProposalId(id.to_owned()),
        words: "a gameplay panel".to_owned(),
        reworks: None,
        origin: None,
        conversation: ConversationId(format!("conv_{id}")),
        brief: None,
        draft: None,
        state,
        made: 0,
        set: false,
        left: Vec::new(),
        at: Timestamp::now(),
    }
}

fn said(role: Role, text: &str) -> Message {
    Message {
        id: MessageId::generate(),
        role,
        author: None,
        panel: None,
        attachments: Vec::new(),
        file: None,
        at: Timestamp::now(),
        content: MessageContent::Text {
            text: text.to_owned(),
        },
    }
}

/// `open`'s conversation opened with `messages` and `draft`.
pub(crate) fn opened(open: &PanelProposal, messages: Vec<Message>, draft: Option<&str>) -> Event {
    Event::Proposal(ProposalEvent::Opened {
        proposal: open.id.clone(),
        conversation: open.conversation.clone(),
        messages,
        draft: draft.map(str::to_owned),
    })
}

#[test]
fn the_proposals_are_those_last_listed_and_the_open_one_has_its_window() {
    let mut proposals = Proposals::default();
    let (open, parked, other) = (
        proposal("pp_a", ProposalState::Open),
        proposal("pp_b", ProposalState::Parked),
        proposal("pp_c", ProposalState::Open),
    );
    let all = vec![open.clone(), parked.clone(), other.clone()];
    proposals.apply(ProposalEvent::Listed(all.clone()));
    assert_eq!(proposals.get(&parked.id), Some(&parked));
    assert_eq!(proposals.get(&ProposalId("pp_x".to_owned())), None);
    // Those being discussed wait, each until its window is open.
    assert_eq!(proposals.waiting().collect::<Vec<_>>(), [&open, &other]);
    assert!(proposals.open.is_none());
    let Event::Proposal(event) = opened(&open, vec![said(Role::User, "a panel")], None) else {
        unreachable!()
    };
    proposals.apply(event);
    assert_eq!(proposals.waiting().collect::<Vec<_>>(), [&other]);
    let window = proposals.open.as_ref().unwrap();
    assert_eq!((window.draft.as_deref(), window.drafts), (None, 1));
    assert_eq!(window.conversation.messages.len(), 1);
    assert_eq!(window.conversation.kind, ConversationKind::PanelProposal);
    // Its draft, as each one passes the check; another's is not its.
    for (about, spec) in [(&other, "panel_id: c"), (&open, "panel_id: a")] {
        proposals.apply(ProposalEvent::Drafted {
            proposal: about.id.clone(),
            revision: 1,
            spec: spec.to_owned(),
        });
    }
    let window = proposals.open.as_ref().unwrap();
    assert_eq!(
        (window.draft.as_deref(), window.drafts),
        (Some("panel_id: a"), 2)
    );
    // Only its own conversation is its window's.
    assert!(proposals.talk(&open.conversation).is_some());
    assert!(proposals.talk(&other.conversation).is_none());
    // Listed again with it still there, the window stays; closed, the
    // proposal waits again; thrown away elsewhere, its window goes.
    proposals.apply(ProposalEvent::Listed(all));
    assert!(proposals.open.is_some());
    proposals.open = None;
    assert_eq!(proposals.waiting().count(), 2);
    assert!(proposals.talk(&open.conversation).is_none());
    let Event::Proposal(event) = opened(&open, Vec::new(), Some("panel_id: a")) else {
        unreachable!()
    };
    proposals.apply(event);
    proposals.apply(ProposalEvent::Listed(vec![other]));
    assert!(proposals.open.is_none());
    proposals.apply(ProposalEvent::Drafted {
        proposal: open.id,
        revision: 2,
        spec: "panel_id: a".to_owned(),
    });
    assert!(proposals.open.is_none());
}

/// The panel `id` of a set discussed in `conv_set`.
pub(crate) fn of_set(id: &str, state: ProposalState) -> PanelProposal {
    PanelProposal {
        conversation: ConversationId("conv_set".to_owned()),
        set: true,
        ..proposal(id, state)
    }
}

#[test]
fn a_set_has_one_window_that_moves_between_its_panels() {
    let mut proposals = Proposals::default();
    let (first, second, other) = (
        of_set("pp_a", ProposalState::Open),
        of_set("pp_b", ProposalState::Open),
        proposal("pp_c", ProposalState::Open),
    );
    let talk = first.conversation.clone();
    let all = vec![first.clone(), second.clone(), other.clone()];
    proposals.apply(ProposalEvent::Listed(all.clone()));
    // A set waits as one, by its first panel.
    assert_eq!(proposals.waiting().collect::<Vec<_>>(), [&first, &other]);
    assert_eq!(proposals.members(&talk), [&first, &second]);
    assert_eq!(proposals.members(&other.conversation), [&other]);
    let apply = |proposals: &mut Proposals, event: Event| {
        let Event::Proposal(event) = event else {
            unreachable!()
        };
        proposals.apply(event);
    };
    apply(
        &mut proposals,
        opened(
            &first,
            vec![said(Role::User, "a tool")],
            Some("panel_id: a"),
        ),
    );
    assert_eq!(proposals.waiting().collect::<Vec<_>>(), [&other]);
    // Another panel of the set shown: the conversation goes on as it is,
    // and the draft is that panel's.
    apply(&mut proposals, opened(&second, Vec::new(), None));
    let window = proposals.open.as_ref().unwrap();
    assert_eq!(window.id, second.id);
    assert_eq!(window.conversation.messages.len(), 1, "kept");
    assert_eq!(
        (window.draft.as_deref(), window.drafts, window.moved),
        (None, 2, false)
    );
    // The panel shown leaves the set (built, or removed): the window
    // moves to the one that is left, whose draft is still to be asked for.
    proposals.apply(ProposalEvent::Listed(vec![first.clone(), other.clone()]));
    let window = proposals.open.as_ref().unwrap();
    assert_eq!(window.id, first.id);
    assert_eq!(
        (window.draft.as_deref(), window.drafts, window.moved),
        (None, 3, true)
    );
    apply(
        &mut proposals,
        opened(&first, Vec::new(), Some("panel_id: a")),
    );
    let window = proposals.open.as_ref().unwrap();
    assert_eq!(
        (window.draft.as_deref(), window.moved),
        (Some("panel_id: a"), false)
    );
    // The last one gone, so is the window.
    proposals.apply(ProposalEvent::Listed(vec![other]));
    assert!(proposals.open.is_none());
    // With no window open, a list is only kept.
    proposals.apply(ProposalEvent::Listed(all));
    assert!(proposals.open.is_none());
}

#[test]
fn a_proposal_s_conversation_is_told_apart_from_the_open_one() {
    let mut model = Model::default();
    let main = ConversationId("conv_main".to_owned());
    model.apply(
        Event::ConversationOpened {
            conversation: main.clone(),
            messages: Vec::new(),
            kind: ConversationKind::ProjectAgent,
        },
        0.0,
    );
    let open = proposal("pp_a", ProposalState::Open);
    model.apply(
        Event::Proposal(ProposalEvent::Listed(vec![open.clone()])),
        0.0,
    );
    model.apply(opened(&open, Vec::new(), None), 0.0);
    let talk = open.conversation.clone();
    // What the user writes in the window is its own, on its way.
    let send = |conversation: &ConversationId, text: &str| Command::SendMessage {
        conversation: conversation.clone(),
        text: text.to_owned(),
        panel: None,
        attachments: Vec::new(),
    };
    model.sent(&send(&talk, "List every shot"));
    model.sent(&send(&main, "How is the build?"));
    let window = |model: &Model| {
        model
            .proposals
            .open
            .as_ref()
            .unwrap()
            .conversation
            .outgoing
            .clone()
    };
    assert_eq!(window(&model), ["List every shot"]);
    assert_eq!(model.conversation.outgoing, ["How is the build?"]);
    // The proposer's turn streams into the window, not the chat.
    let turn = TurnId("turn_p".to_owned());
    for event in [
        Event::MessageAdded {
            conversation: talk.clone(),
            message: said(Role::User, "List every shot"),
        },
        Event::TurnStarted {
            conversation: talk.clone(),
            turn: turn.clone(),
        },
        Event::ThinkingDelta {
            conversation: talk.clone(),
            turn: turn.clone(),
            text: "Looking".to_owned(),
        },
        Event::ReplyDelta {
            conversation: talk.clone(),
            turn: turn.clone(),
            text: "It lists".to_owned(),
        },
    ] {
        model.apply(event, 0.0);
    }
    let talking = &model.proposals.open.as_ref().unwrap().conversation;
    assert!(talking.outgoing.is_empty(), "echoed");
    assert_eq!(talking.messages.len(), 1);
    let streamed = talking.turn.as_ref().unwrap();
    assert_eq!(
        (streamed.reply.as_str(), streamed.thinking.as_str()),
        ("It lists", "Looking")
    );
    assert!(model.conversation.messages.is_empty() && model.conversation.turn.is_none());
    // Stopping it is the window's too.
    model.sent(&Command::StopTurn(talk.clone()));
    assert!(model.proposals.open.as_ref().unwrap().conversation.stopping);
    assert!(!model.conversation.stopping);
    model.apply(
        Event::TurnFinished {
            conversation: talk.clone(),
            turn,
        },
        0.0,
    );
    assert!(
        model
            .proposals
            .open
            .as_ref()
            .unwrap()
            .conversation
            .turn
            .is_none()
    );
    // With the window closed, its news is nobody's, and a proposal's
    // command leaves nothing pending.
    model.proposals.open = None;
    model.apply(
        Event::MessageAdded {
            conversation: talk,
            message: said(Role::Agent, "Done."),
        },
        0.0,
    );
    assert!(model.conversation.messages.is_empty());
    model.sent(&Command::Proposal(ProposalCommand::Park(open.id)));
    assert!(model.workspace.pending.is_empty());
}
