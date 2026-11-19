//! The pure parts of project specialists: the creator's task, needs in
//! words, and what PolyWright does to a designed graph.

use serde_json::json;

use super::*;
use polywright_core::specialist::SPECIALIST_SCHEMA;

fn need(mime: &str, direction: Direction, why: &str) -> ContentNeed {
    ContentNeed {
        purpose: None,
        mime: mime.to_string(),
        direction,
        why: why.to_string(),
    }
}

#[test]
fn the_creator_is_told_the_purpose_whether_it_reads_and_its_needs() {
    let args = CreateSpecialistArgs {
        purpose: "  Check meshes for holes\n".to_string(),
        needs: vec![need("model/stl", Direction::Read, "it reads the meshes")],
        read_only: true,
        consumes: Vec::new(),
        produces: Vec::new(),
        focus: None,
    };
    assert_eq!(
        creator_task(&args),
        "Design a specialist for this purpose:\nCheck meshes for holes\n\nIt only reads: yes: it \
         never changes a file or runs a command.\nContent its model must handle: read model/stl \
         (it reads the meshes).\nKinds it consumes: none named.\nKinds it produces: none named.\n\
         Its focus: none given; write one in words from the purpose and the project's domain \
         when its work centres on one part of the project."
    );
    let writes = CreateSpecialistArgs {
        needs: Vec::new(),
        read_only: false,
        focus: Some(" the UI, not other parts of the system. ".to_string()),
        ..args
    };
    let text = creator_task(&writes);
    assert!(
        text.contains("It only reads: no: it may change files"),
        "{text}"
    );
    assert!(
        text.ends_with("\nIts focus, in words: the UI, not other parts of the system."),
        "{text}"
    );
    assert!(
        text.contains("must handle: nothing beyond text.\n"),
        "{text}"
    );
}

#[test]
fn needs_read_as_words_and_merge_without_repeats() {
    let read = need("model/stl", Direction::Read, " ");
    let write = need("image/png", Direction::Write, "it draws");
    assert_eq!(
        describe_needs(&[read.clone(), write.clone()]),
        "read model/stl, write image/png (it draws)"
    );
    let mut song = need("audio/*", Direction::Write, "");
    song.purpose = Some("music".to_string());
    assert_eq!(describe_needs(&[song.clone()]), "write audio/* for music");
    let mut listened = need("audio/*", Direction::Read, "it listens");
    listened.purpose = Some("music".to_string());
    assert_eq!(describe_needs(&[listened]), "read audio/* (it listens)");
    // One that says what its media is for completes the same need without.
    let plain = need("audio/*", Direction::Write, "it makes sound");
    let merged_up = merged(&[plain], &[song.clone()]);
    assert_eq!(merged_up[0].purpose.as_deref(), Some("music"));
    assert_eq!(
        merged(&[song.clone()], &[need("audio/*", Direction::Write, "")]),
        vec![song]
    );
    let again = need("model/stl", Direction::Read, "said again");
    let other_way = need("model/stl", Direction::Write, "");
    assert_eq!(
        merged(
            std::slice::from_ref(&read),
            &[again, other_way.clone(), write.clone()]
        ),
        vec![read, other_way, write]
    );
}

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
fn a_shell_is_never_allowed_without_asking() {
    let mut graph = json!({
        "tool_permissions": {"shell": "allow", "bash": "deny", "write_file": "allow"},
        "stages": [
            {"tool_permissions": {"bash": "allow", "shell": "ask"}},
            {"name": "no table"},
            "not a stage"
        ]
    });
    keep_asking(&mut graph);
    assert_eq!(
        graph,
        json!({
            "tool_permissions": {"shell": "ask", "bash": "deny", "write_file": "allow"},
            "stages": [
                {"tool_permissions": {"bash": "ask", "shell": "ask"}},
                {"name": "no table"},
                "not a stage"
            ]
        })
    );
    let mut odd = json!(["not", "a", "graph"]);
    keep_asking(&mut odd);
    assert_eq!(odd, json!(["not", "a", "graph"]));
}

#[test]
fn the_stage_that_hands_back_the_answer_has_no_revisit_budget() {
    let mut graph = json!({"stages": [
        {"name": "plan", "max_revisits": 2},
        {"name": "report", "mode": "output", "max_revisits": 0},
        {"name": "draw", "require_output": true, "max_revisits": 1},
        {"name": "odd", "mode": 7, "max_revisits": 1},
        {"name": "last", "max_revisits": 1},
        {"max_revisits": 1},
        "not a stage",
    ], "edges": [
        {"from": "plan", "to": "report"},
        {"from": "report", "to": "draw"},
        {"from": "draw", "to": "odd"},
        {"from": "odd", "to": "last"},
        {"from": 7},
    ]});
    open_ends(&mut graph);
    assert_eq!(
        graph["stages"],
        json!([
            {"name": "plan", "max_revisits": 2},
            {"name": "report", "mode": "output"},
            {"name": "draw", "require_output": true},
            {"name": "odd", "mode": 7, "max_revisits": 1},
            {"name": "last"},
            {},
            "not a stage",
        ])
    );
}

#[test]
fn a_stage_that_makes_files_declares_them_by_family() {
    let artifacts = |mimes: &[&str]| -> Value {
        mimes
            .iter()
            .map(|mime| json!({"name": "it", "mime_type": mime, "required": true}))
            .collect()
    };
    let mut graph = json!({"stages": [
        {"name": "draw", "mode": "output", "output_routing": {"image/*": "frames"},
         "output": {"artifacts": artifacts(&[
             "image/png", "video/mp4", "audio/*", "model/gltf-binary", "text/markdown"
         ])}},
        {"name": "odd", "output_routing": {"image/*": "frames"},
         "output": {"artifacts": [{"name": "untyped"}, {"name": "numbered", "mime_type": 7}]}},
        {"name": "nothing routed", "output_routing": {},
         "output": {"artifacts": artifacts(&["image/png"])}},
        {"name": "writes a chart", "output": {"artifacts": artifacts(&["image/png"])}},
        {"name": "no output", "output_routing": {"video/*": "clips", "audio/*": "loose"}},
    ], "layout": {"regions": [
        {"name": "frames", "accepts": ["image/png", "image/jpeg"]},
        {"name": "clips", "accepts": ["video/mp4", "text/plain", "video/*"]},
        {"name": "loose"},
        {"name": "references", "accepts": ["image/png"]},
    ]}});
    family_artifacts(&mut graph);
    // The regions what they make goes to take the family, and no other.
    assert_eq!(
        graph["layout"]["regions"],
        json!([
            {"name": "frames", "accepts": ["image/*"]},
            {"name": "clips", "accepts": ["video/*", "text/plain"]},
            {"name": "loose"},
            {"name": "references", "accepts": ["image/png"]},
        ])
    );
    let mimes = |stage: usize| -> Vec<Value> {
        graph["stages"][stage]["output"]["artifacts"]
            .as_array()
            .unwrap()
            .iter()
            .map(|artifact| artifact["mime_type"].clone())
            .collect()
    };
    assert_eq!(
        mimes(0),
        ["image/*", "video/*", "audio/*", "model/*", "text/markdown"]
    );
    assert_eq!(mimes(1), [Value::Null, json!(7)]);
    // A stage whose files no model makes declares them as it likes.
    assert_eq!(mimes(2), ["image/png"]);
    assert_eq!(mimes(3), ["image/png"]);
    // A specialist saved before runs held to it.
    let mut specialist = specialist_for(json!({"stages": [
        {"name": "draw", "output_routing": {"image/*": "frames"},
         "output": {"artifacts": artifacts(&["image/png"])}}
    ]}));
    specialist.route = None;
    let ran = as_definition(&specialist);
    assert_eq!(
        ran.graph["stages"][0]["output"]["artifacts"][0]["mime_type"],
        "image/*"
    );
}

/// A read-only project specialist with `graph`.
fn specialist_for(graph: Value) -> ProjectSpecialist {
    ProjectSpecialist {
        schema: SPECIALIST_SCHEMA,
        id: "mesh-checker".to_string(),
        name: "Mesh checker".to_string(),
        description: "Checks meshes".to_string(),
        read_only: true,
        focus: None,
        needs: Vec::new(),
        regions: Vec::new(),
        model_reason: String::new(),
        route: None,
        graph,
        stages: Vec::new(),
        roles: Vec::new(),
        created_at: Timestamp::now(),
        consumes: Vec::new(),
        produces: Vec::new(),
    }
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

#[test]
fn the_creator_hears_what_setting_the_project_up_settled() {
    use polywright_core::conversation::CreatorMode;
    use polywright_core::creation::CreationRecord;
    let unit = crate::tests::support::Rig::new(Vec::new()).unit();
    let mut record = CreationRecord::started(
        CreatorMode::NewProject,
        "Mage Platformer",
        &ConversationId("c".to_string()),
        "p",
    );
    record.workflow = Some("- Compose music: level -> sound, by the agent composer".to_string());
    unit.service.begin_record(record);
    let flow = "How the project's work flows, and which agent does each part:\n\
                - Compose music: level -> sound, by the agent composer";
    assert_eq!(unit.service.setup_digest(), flow);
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
    unit.service.propose(&caller, design.clone(), String::new());
    let events = unit.events();
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, Event::SpecialistProposed { .. })),
        "no second question"
    );
    assert!(unit.service.project_specialist("painter").is_some());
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
    unit.service.propose(&caller, second, String::new());
    let proposal = unit
        .events()
        .into_iter()
        .find_map(|event| match event {
            Event::SpecialistProposed { proposal, .. } => Some(proposal),
            _ => None,
        })
        .expect("the inker is proposed");
    assert!(unit.service.project_specialist("inker").is_none());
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
    unit.rig.store.fail.set("save_specialist");
    let (caller, design) = drawn_by(&home, "painter");
    unit.service.propose(&caller, design, String::new());
    let said = crate::tests::support::notices(&unit.events());
    assert!(
        said.iter()
            .any(|notice| notice.contains("Could not save the new specialist")),
        "{said:?}"
    );
    assert!(unit.service.project_specialist("painter").is_none());
}
