//! Setting a project up, called directly: the graphs it runs, what it
//! says it made, and a proposal held to the models' ceilings.

use polywright_core::ConversationId;
use polywright_core::conversation::ConversationKind;
use polywright_core::store::StateStore;
use serde_json::json;

use super::kinds::{artist, with_story};
use super::support::*;

fn home() -> ConversationId {
    ConversationId("conv_home".to_string())
}

/// `rig`'s service, with its Project Agent conversation open.
fn unit(rig: Rig) -> Unit {
    let unit = rig.unit();
    let fresh = unit.service.fresh(&home(), ConversationKind::ProjectAgent);
    unit.service.state().conversations.insert(home(), fresh);
    unit
}

#[test]
fn setup_graphs_pass_the_pinned_leviath_validator() {
    use leviath_runtime::spec::graph::RunGraph;
    use leviath_runtime::spec::issues::SpecPath;

    let catalog = polywright_agents::catalog();
    let panel_designer = catalog
        .specialist(polywright_agents::PANEL_DESIGNER_ID)
        .expect("the panel designer is registered")
        .clone();
    let coder = catalog
        .specialist(polywright_agents::CODER_ID)
        .expect("the coder is registered")
        .clone();
    for definition in [
        catalog.job_deriver,
        catalog.agent_creator,
        panel_designer,
        coder,
    ] {
        let graph: RunGraph = serde_json::from_value(definition.graph)
            .expect("Leviath reads the declared setup graph");
        let checked = graph.validate(&SpecPath::root().field("graph"));
        assert!(checked.is_ok(), "{}: {checked:?}", definition.id);
    }
}

#[test]
fn setting_up_ends_saying_what_it_made() {
    // Before anything is made, each says none.
    let empty = unit(Rig::new(Vec::new()));
    assert_eq!(
        empty.service.setup_made(),
        ["Agents: none", "Panels: none", "Open requests: none"]
    );
    let rig = Rig::new(Vec::new());
    with_story(&rig);
    rig.store.inner.save_specialist(&artist()).unwrap();
    let board = polywright_core::panel::PanelFile {
        id: "board".to_string(),
        title: "Board".to_string(),
        description: String::new(),
        doc: json!({"pipeui": {}}),
    };
    let committed = polywright_core::panel::PanelStorage::Committed;
    polywright_core::panel::write_panel(&rig.project.root, committed, &board).unwrap();
    let unit = unit(rig);
    unit.service.state().failed_agents.insert(
        "drafter".to_string(),
        ("Drafter".to_string(), "its design failed".to_string()),
    );
    unit.service.state().capabilities.insert(
        polywright_core::CapabilityRequestId("cap_1".to_string()),
        crate::capabilities::Request {
            for_what: "Composer".to_string(),
            needs: vec![polywright_core::capability::ContentNeed {
                mime: "audio/wav".to_string(),
                direction: polywright_core::capability::Direction::Write,
                why: String::new(),
                purpose: Some("music".to_string()),
            }],
            status: polywright_core::capability::CapabilityStatus::Unknown,
            conversation: home(),
            held: None,
            script: None,
            approved: None,
            signing_in: false,
            found: None,
        },
    );
    let made = unit.service.setup_made();
    assert_eq!(made.len(), 4, "{made:?}");
    assert_eq!(made[0], "Agents: Storyboard artist");
    assert_eq!(made[1], "Agents not set up: Drafter (its design failed)");
    assert_eq!(made[2], "Panels: Board");
    assert!(
        made[3].starts_with("Open requests: Composer needs a model that can write audio/wav"),
        "{made:?}"
    );
}

#[test]
fn a_proposal_s_timed_parts_are_held_to_the_models_ceilings() {
    // A track of a minute, with no model measured: the kind's spec is
    // checked against the ceilings the models were seen to make.
    let unit = unit(Rig::new(Vec::new()));
    let args: polywright_backend::tools::ProposeProjectArgs = serde_json::from_value(json!({
        "name": "Slimes", "description": "A game.", "kind": "game", "rationale": "r",
        "kinds": [{"id": "track", "name": "Track",
                   "parts": [{"name": "music", "accepts": "audio/*", "contract": "audio@1",
                              "spec": {"seconds": 60, "loop": true}}],
                   "folder": "music"}]
    }))
    .unwrap();
    let problems = unit.service.proposal_problems(&args);
    assert!(problems.is_empty(), "{problems:?}");
}
