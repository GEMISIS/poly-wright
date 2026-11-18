//! Panel proposals in the chat: printed when written and when changed,
//! and acted on by the commands the print names.

use polywright_core::ConversationId;
use polywright_core::clock::Timestamp;
use polywright_core::panel_proposal::{Draft, Limit, NeedFirst, ProposalBrief, Section};

use super::*;
use crate::chat::input::parse;
use crate::chat::state::{ChatState, Plan};

/// The proposal `id`, as started: no brief yet.
fn started(id: &str) -> PanelProposal {
    PanelProposal {
        id: ProposalId(id.to_owned()),
        words: "A place to tune the game".to_owned(),
        reworks: None,
        origin: None,
        conversation: ConversationId(format!("conv_{id}")),
        brief: None,
        draft: None,
        state: ProposalState::Open,
        made: 0,
        set: false,
        left: Vec::new(),
        at: Timestamp::now(),
    }
}

/// The proposal `id`, written by the proposer.
pub(crate) fn written(id: &str) -> PanelProposal {
    PanelProposal {
        brief: Some(ProposalBrief {
            title: "Gameplay".to_owned(),
            panel_id: "gameplay".to_owned(),
            purpose: " Play, tune and extend the game. ".to_owned(),
            main: None,
            sections: vec![Section {
                name: "Ask the coder".to_owned(),
                shows: "The game coder's status.".to_owned(),
                controls: Vec::new(),
            }],
            needs_first: vec![NeedFirst::LiveView {
                command: "command/run".to_owned(),
                why: "to play it here".to_owned(),
            }],
            cant_do_yet: vec![Limit {
                what: "Step through frames".to_owned(),
                why: "the live view only plays".to_owned(),
            }],
            assumptions: Vec::new(),
        }),
        ..started(id)
    }
}

fn listed(proposals: Vec<PanelProposal>) -> ProposalEvent {
    ProposalEvent::Listed(proposals)
}

/// What a plan sends, and what it says.
fn sent(plan: Plan) -> (Vec<Command>, String) {
    match plan {
        Plan::SendAll { commands, said, .. } => (commands, said),
        Plan::Say(said) => (Vec::new(), said),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_proposal_prints_when_it_is_written_and_again_only_when_it_changes() {
    let mut proposals = Proposals::default();
    // Started, the proposer has written nothing: nothing to print.
    assert_eq!(proposals.apply(listed(vec![started("pp_1")])), "");
    let first = proposals.apply(listed(vec![written("pp_1")]));
    assert_eq!(
        first,
        format!(
            "Panel proposal: Gameplay\n  Play, tune and extend the game.\n  - Ask the coder: The \
             game coder's status.\n  Needs first:\n    1. A live view of command/run: to play \
             it here\n  Can't do yet:\n    - Step through frames: the live view only plays\n  \
             {NO_DRAFT}\n{PROPOSAL_HOW}\n"
        )
    );
    // Listed again as it is: not printed twice. A window opening and a
    // draft's spec print nothing either.
    assert_eq!(proposals.apply(listed(vec![written("pp_1")])), "");
    let opened = ProposalEvent::Opened {
        proposal: ProposalId("pp_1".to_owned()),
        conversation: ConversationId("conv_pp_1".to_owned()),
        messages: Vec::new(),
        draft: None,
    };
    assert_eq!(proposals.apply(opened), "");
    let drafted = ProposalEvent::Drafted {
        proposal: ProposalId("pp_1".to_owned()),
        revision: 1,
        spec: "panel_id: gameplay".to_owned(),
    };
    assert_eq!(proposals.apply(drafted), "");
    // Its draft passed the check: printed again, saying so, with no
    // heading for what it has none of.
    let drafted = PanelProposal {
        brief: Some(ProposalBrief {
            needs_first: Vec::new(),
            cant_do_yet: Vec::new(),
            ..written("pp_1").brief.unwrap()
        }),
        draft: Some(Draft {
            revision: 2,
            hash: "h".to_owned(),
        }),
        ..written("pp_1")
    };
    let again = proposals.apply(listed(vec![drafted.clone()]));
    assert!(again.contains("  Draft 2 passed the check.\n"), "{again}");
    assert!(
        !again.contains("Needs first") && !again.contains("Can't do yet"),
        "{again}"
    );
    assert!(!again.contains("Left undone"), "{again}");
    // A build that stopped leaves it open with what was left undone: said.
    let stopped = PanelProposal {
        left: vec!["Read the tuning: The items are still empty.".to_owned()],
        ..drafted.clone()
    };
    let after = proposals.apply(listed(vec![stopped]));
    assert!(
        after.contains(
            "  Left undone by what made these:\n    - Read the tuning: The items are still \
             empty.\n"
        ),
        "{after}"
    );
    assert_ne!(proposals.apply(listed(vec![drafted.clone()])), "");
    // Set aside or being built, it is not the chat's to print; thrown
    // away and proposed again, it prints as new.
    for state in [
        ProposalState::Parked,
        ProposalState::Building {
            task: polywright_core::TaskId("task_b".to_owned()),
        },
    ] {
        let quiet = PanelProposal {
            state,
            brief: written("pp_1").brief,
            ..drafted.clone()
        };
        assert_eq!(proposals.apply(listed(vec![quiet])), "");
    }
    assert_eq!(proposals.apply(listed(Vec::new())), "");
    assert_eq!(proposals.apply(listed(vec![written("pp_1")])), first);
}

#[test]
fn the_commands_act_on_the_latest_proposal_being_discussed() {
    let mut state = ChatState::default();
    // With none, each says so, and /panel needs its words.
    for line in ["/proposal bigger", "/build", "/later"] {
        assert_eq!(
            sent(state.plan(parse(line))),
            (Vec::new(), NO_PROPOSAL.to_owned())
        );
    }
    assert_eq!(
        sent(state.plan(parse("/panel"))),
        (Vec::new(), PANEL_USAGE.to_owned())
    );
    assert_eq!(
        sent(state.plan(parse("/proposal"))),
        (Vec::new(), PROPOSAL_USAGE.to_owned())
    );
    // /panel starts one with the user's own words.
    let start = Command::Proposal(ProposalCommand::Start {
        words: "a place to tune the game".to_owned(),
        reworks: None,
    });
    assert_eq!(
        sent(state.plan(parse("/panel  a place to tune the game "))),
        (vec![start], STARTING.to_owned())
    );
    // Two being discussed, one set aside: the latest open one answers.
    let parked = PanelProposal {
        state: ProposalState::Parked,
        ..written("pp_3")
    };
    let printed = state.apply(polywright_core::Event::Proposal(listed(vec![
        written("pp_1"),
        written("pp_2"),
        parked,
    ])));
    assert_eq!(printed.matches("Panel proposal: Gameplay").count(), 2);
    let latest = ProposalId("pp_2".to_owned());
    let message = Command::SendMessage {
        conversation: ConversationId("conv_pp_2".to_owned()),
        text: "a bigger map".to_owned(),
        panel: None,
        attachments: Vec::new(),
    };
    assert_eq!(
        sent(state.plan(parse("/proposal a bigger map"))),
        (vec![message], String::new())
    );
    assert_eq!(
        sent(state.plan(parse("/build"))),
        (
            vec![Command::Proposal(ProposalCommand::Build(latest.clone()))],
            BUILDING.to_owned()
        )
    );
    assert_eq!(
        sent(state.plan(parse("/later"))),
        (
            vec![Command::Proposal(ProposalCommand::Park(latest))],
            SET_ASIDE.to_owned()
        )
    );
}
