use polywright_core::capability::{
    CapabilityStatus, ConnectHow, ModelRoute, ProviderAuth, ProviderInfo, ProviderOffer,
    ScoutFinding,
};
use polywright_core::{CapabilityRequestId, Command, SpecialistProposalId};

use super::*;
use crate::tests::fixtures::{agent, mesh_specialist, obj_need};

fn cap(id: &str) -> CapabilityRequestId {
    CapabilityRequestId(id.to_string())
}

fn prop(id: &str) -> SpecialistProposalId {
    SpecialistProposalId(id.to_string())
}

fn route() -> ModelRoute {
    ModelRoute {
        provider: "openai".to_string(),
        model: "gpt-4o".to_string(),
    }
}

fn offer() -> ProviderOffer {
    ProviderOffer {
        provider: ProviderInfo {
            id: "openai".to_string(),
            name: "OpenAI".to_string(),
            auth: ProviderAuth::ApiKey,
            configured: false,
        },
        models: Vec::new(),
        how: ConnectHow::ApiKey {
            provider: "openai".to_string(),
            get_key_url: None,
            steps: Vec::new(),
        },
    }
}

fn proposal(id: &str) -> Proposal {
    Proposal {
        id: prop(id),
        specialist: mesh_specialist(),
        issues: Vec::new(),
        after: 2,
        state: ProposalState::Open,
        refusal: None,
    }
}

fn with_request(status: CapabilityStatus) -> Agents {
    let mut agents = Agents::default();
    agents.needed(
        cap("c1"),
        "Mesh checker".into(),
        vec![obj_need()],
        status,
        3,
    );
    agents
}

#[test]
fn a_check_becomes_a_card_at_the_point_it_arrived() {
    let mut agents = with_request(CapabilityStatus::Unknown);
    let request = &agents.requests[0];
    assert_eq!(request.after, 3);
    assert_eq!(request.step, Step::Research);
    assert!(!request.settled());

    // Checked again: the same card moves on and reopens.
    agents.pending(&Command::DismissCapability(cap("c1")));
    agents.request_refused(&cap("c1"), "No.".into());
    agents.needed(
        cap("c1"),
        "Mesh".into(),
        Vec::new(),
        CapabilityStatus::NeedsProvider { offer: offer() },
        9,
    );
    let request = &agents.requests[0];
    assert_eq!(agents.requests.len(), 1);
    assert_eq!(request.after, 3, "it stays where it was");
    assert_eq!(request.step, Step::Connect(offer()));
    assert_eq!((request.closed, &request.refusal), (None, &None));
    assert_eq!(request.for_what, "Mesh");

    agents.needed(
        cap("c1"),
        "Mesh".into(),
        Vec::new(),
        CapabilityStatus::Available { route: route() },
        9,
    );
    assert!(agents.requests[0].settled());
}

#[test]
fn a_request_shown_again_as_it_was_keeps_the_answer_under_way() {
    // The worker shows every request still open each time a conversation
    // opens; a repeat reset an answer under way.
    let mut agents = with_request(CapabilityStatus::Unknown);
    agents.pending(&Command::AllowWebResearch {
        request: cap("c1"),
        allow: true,
        brave_key: None,
    });
    agents.needed(
        cap("c1"),
        "Mesh checker".into(),
        vec![obj_need()],
        CapabilityStatus::Unknown,
        9,
    );
    let request = &agents.requests[0];
    assert_eq!(request.sent, Some(Sent::Researching));
    assert_eq!(request.after, 3);
    assert_eq!(agents.requests.len(), 1);
}

#[test]
fn each_step_answers_what_was_sent() {
    let mut agents = with_request(CapabilityStatus::Unknown);
    let id = cap("c1");
    agents.pending(&Command::AllowWebResearch {
        request: id.clone(),
        allow: true,
        brave_key: None,
    });
    assert_eq!(agents.requests[0].sent, Some(Sent::Researching));
    agents.stepped(&id, Step::Scouting { since: 2.0 });
    assert_eq!(agents.requests[0].sent, None);
    let finding = ScoutFinding {
        summary: "Found one.".into(),
        how: ConnectHow::SignIn {
            provider: "codex".into(),
        },
        sources: Vec::new(),
        serves: Vec::new(),
    };
    agents.stepped(&id, Step::Found(finding));
    agents.pending(&Command::ConnectProvider {
        request: id.clone(),
        how: ConnectHow::SignIn {
            provider: "codex".into(),
        },
        key: None,
    });
    assert_eq!(agents.requests[0].sent, Some(Sent::SigningIn));
    agents.sign_in(&id, "https://example.com/auth".into(), Some("AB-12".into()));
    agents.sign_in(&id, "file:///etc/passwd".into(), None);
    assert_eq!(
        agents.take_urls(),
        ["https://example.com/auth"],
        "only web pages open"
    );
    assert!(agents.take_urls().is_empty());
    assert_eq!(
        agents.requests[0].step,
        Step::SignIn {
            url: "file:///etc/passwd".into(),
            code: None
        }
    );
    agents.pending(&Command::ConnectProvider {
        request: id.clone(),
        how: offer().how,
        key: None,
    });
    assert_eq!(agents.requests[0].sent, Some(Sent::Connecting));
    agents.stepped(&id, Step::Connected(route()));
    assert!(agents.requests[0].settled());
    assert_eq!(agents.requests[0].sent, None);
}

#[test]
fn news_of_an_unknown_request_is_ignored() {
    let mut agents = with_request(CapabilityStatus::Unknown);
    let before = agents.requests.clone();
    let other = cap("other");
    agents.stepped(&other, Step::NothingFound);
    agents.sign_in(&other, "https://example.com".into(), None);
    agents.request_refused(&other, "No.".into());
    agents.pending(&Command::DismissCapability(other.clone()));
    agents.pending(&Command::ConnectProvider {
        request: other.clone(),
        how: offer().how,
        key: None,
    });
    agents.retrying(&Command::DismissCapability(other));
    agents.proposal_refused(&prop("nope"), "No.".into());
    agents.pending(&Command::AcceptSpecialist(prop("nope")));
    agents.retrying(&Command::AcceptSpecialist(prop("nope")));
    assert_eq!(agents.requests, before);
    assert!(agents.take_urls().is_empty());
}

#[test]
fn setting_a_request_aside_shows_at_once_and_a_refusal_reopens_it() {
    let id = cap("c1");
    for (command, closed) in [
        (
            Command::AllowWebResearch {
                request: id.clone(),
                allow: false,
                brave_key: None,
            },
            Closed::NotNow,
        ),
        (
            Command::ApproveScript {
                request: id.clone(),
                approve: false,
            },
            Closed::ScriptDeclined,
        ),
        (Command::DismissCapability(id.clone()), Closed::Dismissed),
    ] {
        let mut agents = with_request(CapabilityStatus::Unknown);
        agents.pending(&command);
        assert_eq!(agents.requests[0].closed, Some(closed));
        assert!(agents.requests[0].settled());
        agents.request_refused(&id, "Couldn’t.".into());
        assert_eq!(agents.requests[0].closed, None);
        assert_eq!(agents.requests[0].refusal.as_deref(), Some("Couldn’t."));
        agents.retrying(&command);
        assert_eq!(agents.requests[0].refusal, None);
    }
    let mut agents = with_request(CapabilityStatus::Unknown);
    agents.pending(&Command::ApproveScript {
        request: id,
        approve: true,
    });
    assert_eq!(agents.requests[0].sent, Some(Sent::Connecting));
}

#[test]
fn a_proposal_is_accepted_on_the_accept_s_own_answer_never_on_the_list() {
    let mut agents = Agents::default();
    agents.proposed(proposal("p1"));
    agents.proposed(proposal("p2"));
    agents.proposed(proposal("p1"));
    let ids: Vec<&str> = agents.proposals.iter().map(|p| p.id.0.as_str()).collect();
    assert_eq!(ids, ["p1", "p2"], "a repeat keeps its card where it was");

    agents.pending(&Command::AcceptSpecialist(prop("p1")));
    agents.pending(&Command::DeclineSpecialist(prop("p2")));
    assert_eq!(agents.proposals[0].state, ProposalState::Accepting);
    assert!(agents.proposals[1].settled(), "declining needs no answer");
    assert!(!agents.proposals[0].settled());

    // A list holding its agent is no answer: a redesign keeps the id.
    agents.listed(vec![agent("mesh-checker", "Mesh checker")]);
    assert_eq!(agents.proposals[0].state, ProposalState::Accepting);
    // The accept's own answer saves it; one for a proposal not held does
    // nothing.
    agents.accepted(&prop("p9"));
    agents.accepted(&prop("p1"));
    assert_eq!(agents.proposals[0].state, ProposalState::Accepted);
    assert!(agents.proposals[0].settled());
    // Shown again by the worker, it keeps where it stands.
    agents.proposed(proposal("p1"));
    assert_eq!(agents.proposals[0].state, ProposalState::Accepted);
}

#[test]
fn a_refused_decision_reopens_the_proposal() {
    let mut agents = Agents::default();
    agents.proposed(proposal("p1"));
    agents.pending(&Command::AcceptSpecialist(prop("p1")));
    agents.proposal_refused(&prop("p1"), "Couldn’t save it.".into());
    assert_eq!(agents.proposals[0].state, ProposalState::Open);
    assert_eq!(
        agents.proposals[0].refusal.as_deref(),
        Some("Couldn’t save it.")
    );
    agents.retrying(&Command::DeclineSpecialist(prop("p1")));
    assert_eq!(agents.proposals[0].refusal, None);
}

#[test]
fn listing_settles_loading_and_removal() {
    let mut agents = Agents::default();
    assert!(!agents.waiting());
    agents.pending(&Command::LoadAgents);
    agents.pending(&Command::RemoveSpecialist("mesh".into()));
    agents.pending(&Command::RemoveSpecialist("gone".into()));
    assert!(agents.loading && agents.waiting());
    agents.refused("No.".into());
    assert!(!agents.waiting());
    assert_eq!(agents.refusal.as_deref(), Some("No."));
    agents.retrying(&Command::RemoveSpecialist("mesh".into()));
    assert_eq!(agents.refusal, None);
    agents.refused("No.".into());
    agents.retrying(&Command::LoadAgents);
    assert_eq!(agents.refusal, None);

    agents.pending(&Command::RemoveSpecialist("mesh".into()));
    agents.pending(&Command::RemoveSpecialist("gone".into()));
    agents.listed(vec![agent("mesh", "Mesh")]);
    let removing: Vec<&str> = agents.removing.iter().map(String::as_str).collect();
    assert_eq!(removing, ["mesh"], "still listed, still being removed");
    assert_eq!(agents.list.as_ref().map(Vec::len), Some(1));
    assert!(!agents.loading);
}

#[test]
fn updating_waits_until_the_agents_are_listed_again_or_refused() {
    let mut agents = Agents::default();
    agents.pending(&Command::UpdateAgents(vec!["a".into(), "b".into()]));
    agents.pending(&Command::UndoAgentUpdate("c".into()));
    let updating: Vec<&str> = agents.updating.iter().map(String::as_str).collect();
    assert_eq!(updating, ["a", "b", "c"]);
    assert!(agents.waiting());
    agents.listed(vec![agent("a", "A")]);
    assert!(!agents.waiting());
    agents.pending(&Command::UndoAgentUpdate("c".into()));
    agents.refused("No.".into());
    assert!(!agents.waiting());
    agents.retrying(&Command::UpdateAgents(Vec::new()));
    assert_eq!(agents.refusal, None);
    agents.refused("No.".into());
    agents.retrying(&Command::UndoAgentUpdate("c".into()));
    assert_eq!(agents.refusal, None);
    agents.pending(&Command::UpdateAgents(vec!["a".into()]));
    agents.worker_stopped();
    assert!(!agents.waiting());
}

#[test]
fn other_commands_leave_the_agents_alone() {
    let mut agents = with_request(CapabilityStatus::Unknown);
    agents.refused("No.".into());
    agents.pending(&Command::LoadTasks);
    agents.retrying(&Command::LoadTasks);
    assert_eq!(agents.refusal.as_deref(), Some("No."));
    assert_eq!(agents.requests[0].sent, None);
}

#[test]
fn a_new_conversation_keeps_only_cards_that_need_the_user() {
    let mut agents = with_request(CapabilityStatus::Unknown);
    agents.needed(
        cap("c2"),
        "Renderer".into(),
        Vec::new(),
        CapabilityStatus::Available { route: route() },
        1,
    );
    agents.proposed(proposal("p1"));
    agents.proposed(proposal("p2"));
    agents.pending(&Command::DeclineSpecialist(prop("p2")));
    agents.reanchor(5);
    let requests: Vec<(&str, usize)> = agents
        .requests
        .iter()
        .map(|r| (r.id.0.as_str(), r.after))
        .collect();
    assert_eq!(requests, [("c1", 5)]);
    let proposals: Vec<(&str, usize)> = agents
        .proposals
        .iter()
        .map(|p| (p.id.0.as_str(), p.after))
        .collect();
    assert_eq!(proposals, [("p1", 5)]);
}

#[test]
fn a_stopped_worker_undoes_what_waits_on_it() {
    let mut agents = with_request(CapabilityStatus::Unknown);
    agents.proposed(proposal("p1"));
    agents.proposed(proposal("p2"));
    agents.pending(&Command::LoadAgents);
    agents.pending(&Command::RemoveSpecialist("mesh".into()));
    agents.pending(&Command::AcceptSpecialist(prop("p1")));
    agents.pending(&Command::DeclineSpecialist(prop("p2")));
    agents.pending(&Command::AllowWebResearch {
        request: cap("c1"),
        allow: true,
        brave_key: None,
    });
    agents.worker_stopped();
    assert!(!agents.waiting());
    assert_eq!(agents.proposals[0].state, ProposalState::Open);
    assert_eq!(agents.proposals[1].state, ProposalState::Declined);
    assert_eq!(agents.requests[0].sent, None);
}
