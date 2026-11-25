//! The pure parts of project specialists: the creator's task, needs in
//! words, and what PolyWright does to a designed graph.

use serde_json::json;

use super::*;

#[test]
fn a_graph_changes_things_through_a_writer_a_shell_or_a_tool_group() {
    let with = |tools: Value| json!({"stages": [{"tools": ["read_file"]}, {"tools": tools}]});
    for tool in CHANGING_TOOLS {
        assert!(changes_things(&with(json!([tool]))), "{tool}");
    }
    assert!(changes_things(&with(json!(["@files"]))));
    assert!(!changes_things(&with(json!(["read_file", "list_dir"]))));
    assert!(!changes_things(&json!({"stages": [{"name": "x"}]})));
    assert!(!changes_things(&json!({"entry": "x"})));
}

#[test]
fn a_users_decision_is_recorded_as_theirs() {
    let conversation = ConversationId("conv_1".to_string());
    let record = user_decision(
        Some(&conversation),
        "Add it".to_string(),
        "Yes".to_string(),
        (Door::TwoWay, DecisionCategory::Code, Impact::Low),
        DecisionStatus::Accepted,
        None,
    );
    assert_eq!(record.conversation, Some(conversation));
    assert_eq!(record.decided_by, DecidedBy::User);
    assert_eq!(
        (record.summary.as_str(), record.choice.as_str()),
        ("Add it", "Yes")
    );
    assert_eq!(record.revert, None);
}

/// The text of the panel `id`, as `unit`'s project keeps it.
fn panel_text(unit: &crate::tests::support::Unit, id: &str) -> String {
    use polywright_core::panel::{PanelStorage, panel_path};
    let path = panel_path(&unit.rig.project.root, PanelStorage::Committed, id);
    std::fs::read_to_string(path).unwrap()
}

/// A design the agent creator handed back for the agent `id`, one of a
/// structure's, which draws shots' frames: who asked, and the design.
fn drawn_by(home: &ConversationId, id: &str) -> (crate::tasks::Caller, ProjectSpecialist) {
    let agent: polywright_backend::tools::ProposedAgent =
        serde_json::from_value(json!({"id": id, "name": "Painter", "purpose": "p", "why": "w"}))
            .unwrap();
    let caller = crate::tasks::Caller {
        conversation: home.clone(),
        call: "s".to_string(),
        after: crate::tasks::After::Starting(Box::new(agent)),
    };
    let design = ProjectSpecialist {
        id: id.to_string(),
        name: "Painter".to_string(),
        ..crate::tests::kinds::artist()
    };
    (caller, design)
}

#[test]
fn an_agent_accepted_with_a_structure_is_saved_with_no_second_question_and_its_button_shows() {
    use crate::tests::support::Rig;
    use panel_spec::arrange::{Area, Arrangement};
    use polywright_core::panel_versions::ChangedBy;
    // At the default settings an agent that changes things is proposed to
    // the user; one they accepted with its structure is theirs already.
    let rig = Rig::new(Vec::new());
    crate::tests::kinds::with_story(&rig);
    let unit = rig.unit();
    let home = unit.service.open_conversation();
    let shots = Arrangement {
        id: "shots".to_owned(),
        title: "Shots".to_owned(),
        description: None,
        layout: "columns".to_owned(),
        areas: vec![Area::list("shot"), Area::item("shot")],
    };
    unit.service
        .save_arrangement(&shots, ChangedBy::Agent, "made")
        .unwrap();
    assert!(!panel_text(&unit, "shots").contains("painter"));
    unit.events();

    unit.service
        .state()
        .accepted_agents
        .insert("painter".to_string());
    let (caller, design) = drawn_by(&home, "painter");
    assert!(
        !design.read_only,
        "it changes things, so autonomy would ask"
    );
    crate::tests::support::propose(&unit.service, &caller, design.clone(), String::new());
    let events = unit.events();
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, Event::SpecialistProposed { .. })),
        "no second question"
    );
    assert!(unit.service.hooked("painter").is_some());
    let why: Vec<String> = events
        .iter()
        .filter_map(|event| match event {
            Event::DecisionRecorded(record) => Some(record.rationale.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(why, [ACCEPTED_WITH_STRUCTURE]);
    // The panel that shows the kind it makes was compiled again: its
    // button is there, though no kind changed.
    assert!(
        panel_text(&unit, "shots").contains("painter"),
        "{}",
        panel_text(&unit, "shots")
    );

    // The acceptance is for that one design: the next agent, which no
    // structure brought, is asked about as the settings say.
    assert!(unit.service.state().accepted_agents.is_empty());
    let (caller, second) = drawn_by(&home, "inker");
    crate::tests::support::propose(&unit.service, &caller, second, String::new());
    let proposal = unit
        .events()
        .into_iter()
        .find_map(|event| match event {
            Event::SpecialistProposed { proposal, .. } => Some(proposal),
            _ => None,
        })
        .expect("the inker is proposed");
    assert!(unit.service.hooked("inker").is_none());
    assert!(!panel_text(&unit, "shots").contains("inker"));
    // Accepted, its button shows too; removed, it is gone again.
    unit.service.accept_specialist(&proposal);
    unit.events();
    assert!(panel_text(&unit, "shots").contains("inker"));
    unit.service.remove("inker");
    unit.events();
    let panel = panel_text(&unit, "shots");
    assert!(
        !panel.contains("inker") && panel.contains("painter"),
        "{panel}"
    );
}

#[test]
fn an_agent_accepted_with_a_structure_that_cannot_be_saved_says_so() {
    use crate::tests::support::Rig;
    let unit = Rig::new(Vec::new()).unit();
    let home = unit.service.open_conversation();
    unit.service
        .state()
        .accepted_agents
        .insert("painter".to_string());
    unit.rig.store.fail.set("save_hookup");
    let (caller, design) = drawn_by(&home, "painter");
    crate::tests::support::propose(&unit.service, &caller, design, String::new());
    let said = crate::tests::support::notices(&unit.events());
    assert!(
        said.iter()
            .any(|notice| notice.contains("Could not save the new specialist")),
        "{said:?}"
    );
    assert!(unit.service.hooked("painter").is_none());
}

#[test]
fn agents_that_can_t_be_read_are_none_with_a_warning_and_no_needs_read_as_text() {
    let unit = crate::tests::support::Rig::new(Vec::new()).unit();
    unit.rig.store.fail.set("load_specialists");
    assert!(unit.service.project_specialists().is_empty());
    let warned = unit.events().into_iter().any(|event| {
        matches!(event, polywright_core::Event::Notice { text, .. }
            if text.starts_with("Could not read this project's specialists"))
    });
    assert!(warned);
    assert_eq!(describe_needs(&[]), "nothing beyond text");
}
