//! The pure parts of project specialists: the creator's task, needs in
//! words, and what PolyWright does to a designed graph.

use serde_json::json;

use super::*;

fn need(mime: &str, direction: Direction, why: &str) -> ContentNeed {
    ContentNeed {
        mime: mime.to_string(),
        direction,
        why: why.to_string(),
    }
}

fn route() -> ModelRoute {
    ModelRoute {
        provider: "acme".to_string(),
        model: "mesh-1".to_string(),
    }
}

#[test]
fn the_creator_is_told_the_purpose_whether_it_reads_and_its_needs() {
    let args = CreateSpecialistArgs {
        purpose: "  Check meshes for holes\n".to_string(),
        needs: vec![need("model/obj", Direction::Read, "it reads the meshes")],
        read_only: true,
        consumes: Vec::new(),
        produces: Vec::new(),
    };
    assert_eq!(
        creator_task(&args),
        "Design a specialist for this purpose:\nCheck meshes for holes\n\nIt only reads: yes: it \
         never changes a file or runs a command.\nContent its model must handle: read model/obj \
         (it reads the meshes).\nKinds it consumes: none named.\nKinds it produces: none named."
    );
    let writes = CreateSpecialistArgs {
        needs: Vec::new(),
        read_only: false,
        ..args
    };
    let text = creator_task(&writes);
    assert!(
        text.contains("It only reads: no: it may change files"),
        "{text}"
    );
    assert!(
        text.contains("must handle: nothing beyond text.\n"),
        "{text}"
    );
}

#[test]
fn needs_read_as_words_and_merge_without_repeats() {
    let read = need("model/obj", Direction::Read, " ");
    let write = need("image/png", Direction::Write, "it draws");
    assert_eq!(
        describe_needs(&[read.clone(), write.clone()]),
        "read model/obj, write image/png (it draws)"
    );
    let again = need("model/obj", Direction::Read, "said again");
    let other_way = need("model/obj", Direction::Write, "");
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
fn every_stage_runs_on_muse_unless_a_reason_says_otherwise() {
    let stage = |name: &str, models: serde_json::Value| json!({"name": name, "model": models});
    let muse = json!({"models": [{"model": MUSE}]});
    let graph = json!({"stages": [
        stage("plan", muse.clone()),
        stage("build", json!({"models": [{"model": MUSE}, {"model": "claude-opus-5-5"}]})),
        stage("look", json!({"models": [{"provider": "acme", "model": "mesh-1"}]})),
        stage("odd", json!({"models": [{"provider": 3}]})),
        stage("muse elsewhere", json!({"models": [{"provider": "openrouter", "model": MUSE}]})),
        stage("bare", json!({"models": []})),
        {"name": "unnamed"},
        {"model": muse},
    ]});
    let problems = model_problems(&graph, "");
    assert_eq!(problems.len(), 6, "{problems:#?}");
    assert!(problems[0].starts_with(
        "Its stage \"build\" names claude-opus-5-5, not Meta's Muse Spark (muse-spark-1.3), and \
         the design gives no reason."
    ));
    assert!(problems[1].starts_with("Its stage \"look\" names acme/mesh-1, not"));
    assert!(problems[2].starts_with("Its stage \"odd\" names {\"provider\":3}, not"));
    // Muse pinned to one provider is not the user's route to it.
    assert!(
        problems[3].starts_with("Its stage \"muse elsewhere\" names openrouter/muse-spark-1.3")
    );
    assert_eq!(
        problems[4],
        "Its stage \"bare\" names no model; every stage runs on muse-spark-1.3."
    );
    assert_eq!(
        problems[5],
        "Its stage \"unnamed\" names no model; every stage runs on muse-spark-1.3."
    );
    // A stated reason lets another model through, but never no model.
    let excused = model_problems(&graph, "The user asked for Claude Opus.");
    assert_eq!(excused.len(), 2, "{excused:#?}");
    assert!(
        excused
            .iter()
            .all(|problem| problem.contains("names no model"))
    );
    assert!(model_problems(&json!({"stages": [stage("plan", muse)]}), "").is_empty());
}

#[test]
fn no_stage_lets_the_users_default_stand_in() {
    let mut graph = json!({"stages": [
        {"name": "plan", "model": {"models": [{"model": MUSE}], "allow_user_default": true}},
        {"name": "report", "model": {"models": [{"model": MUSE}]}},
        {"name": "bare"},
        {"name": "odd", "model": "muse-spark-1.3"},
    ]});
    no_stand_in(&mut graph);
    assert_eq!(graph["stages"][0]["model"]["allow_user_default"], false);
    assert_eq!(graph["stages"][1]["model"]["allow_user_default"], false);
    assert_eq!(graph["stages"][2].get("model"), None);
    assert_eq!(graph["stages"][3]["model"], MUSE);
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
    let ran = as_definition(&specialist, None);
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
        needs: Vec::new(),
        model_reason: String::new(),
        route: None,
        graph,
        created_at: Utc::now(),
        consumes: Vec::new(),
        produces: Vec::new(),
    }
}

#[test]
fn a_route_goes_first_in_every_stage_once() {
    let entry = json!({"provider": "acme", "model": "mesh-1"});
    let graph = json!({
        "stages": [
            {"name": "a", "model": {"models": [{"model": "muse-spark-1.3"}, entry]}},
            {"name": "b"},
            {"name": "c", "model": "named-some-other-way"}
        ]
    });
    assert_eq!(
        routed(graph, &route()),
        json!({
            "stages": [
                {"name": "a", "model": {"models": [entry, {"model": "muse-spark-1.3"}]}},
                {"name": "b", "model": {"models": [entry]}},
                {"name": "c", "model": "named-some-other-way"}
            ]
        })
    );
    assert_eq!(
        routed(json!({"entry": "a"}), &route()),
        json!({"entry": "a"})
    );
}

#[test]
fn a_project_specialist_runs_as_a_definition_routed_when_asked() {
    let specialist = specialist_for(json!({"stages": [{"name": "a"}]}));
    let plain = as_definition(&specialist, None);
    assert_eq!(
        (plain.id.as_str(), plain.name.as_str(), plain.read_only),
        ("mesh-checker", "Mesh checker", true)
    );
    assert_eq!(plain.description, "Checks meshes");
    assert_eq!(plain.graph, specialist.graph);
    let routed = as_definition(&specialist, Some(&route()));
    assert_eq!(
        routed.graph["stages"][0]["model"]["models"][0],
        json!({"provider": "acme", "model": "mesh-1"})
    );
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
