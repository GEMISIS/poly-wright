//! Commands of the agent creator and capability routing, which are refused
//! until they are built.

use polywright_core::capability::ConnectHow;
use polywright_core::{CapabilityRequestId, Command, SpecialistProposalId, Subject};

use super::support::*;
use crate::service::NOT_YET;

#[test]
fn agent_and_capability_commands_are_refused_for_now() {
    let mut h = Rig::new(vec![]).start();
    let proposal = SpecialistProposalId("prop_1".to_string());
    let request = CapabilityRequestId("cap_1".to_string());
    let cases = [
        (Command::LoadAgents, Subject::Settings),
        (
            Command::RemoveSpecialist("mesh".to_string()),
            Subject::Settings,
        ),
        (
            Command::AcceptSpecialist(proposal.clone()),
            Subject::Specialist(proposal.clone()),
        ),
        (
            Command::DeclineSpecialist(proposal.clone()),
            Subject::Specialist(proposal),
        ),
        (
            Command::ConnectProvider {
                request: request.clone(),
                how: ConnectHow::SignIn {
                    provider: "codex".to_string(),
                },
                key: None,
            },
            Subject::Capability(request.clone()),
        ),
        (
            Command::AllowWebResearch {
                request: request.clone(),
                allow: true,
                brave_key: None,
            },
            Subject::Capability(request.clone()),
        ),
        (
            Command::ApproveScript {
                request: request.clone(),
                approve: false,
            },
            Subject::Capability(request.clone()),
        ),
        (
            Command::DismissCapability(request.clone()),
            Subject::Capability(request),
        ),
    ];
    for (command, subject) in cases {
        h.send(command);
        assert_eq!(h.refused(&subject), NOT_YET);
    }
    h.stop();
}
