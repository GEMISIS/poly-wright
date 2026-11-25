use serde_json::json;

use super::*;

fn graph() -> Value {
    json!({
        "title": "Coder",
        "entry": "plan",
        "max_child_depth": 2,
        "budget": 0.5,
        "stages": [
            {
                "name": "plan",
                "system_prompt": "Plan it.\nCarefully.",
                "model": {"effort": "low", "models": [{"model": "muse-spark-1.3"}, "gpt-5"]},
                "tools": ["read_file"],
            },
            {"name": "summary", "mode": "output", "allow_complete": true},
        ],
    })
}

#[test]
fn names_are_namespaced_and_spelled_as_leviath_takes_them() {
    assert_eq!(blueprint_name("coder"), "polywright-coder");
    assert_eq!(
        blueprint_name("conflict_resolver"),
        "polywright-conflict-resolver"
    );
    assert_eq!(
        blueprint_name("Agent Creator/2.0"),
        "polywright-agent-creator-2.0"
    );
}

#[test]
fn a_manifest_is_the_same_text_every_time_and_reads_back_as_the_graph() {
    let first = manifest("polywright-coder", "0.4.0", "Codes.\n", &graph()).unwrap();
    // Keys inserted in another order write the same text.
    let mut shuffled = serde_json::Map::new();
    for (key, value) in graph().as_object().unwrap().iter().rev() {
        shuffled.insert(key.clone(), value.clone());
    }
    let again = manifest(
        "polywright-coder",
        "0.4.0",
        "Codes.",
        &Value::Object(shuffled),
    );
    assert_eq!(again.unwrap(), first);
    assert!(first.starts_with(MANIFEST_HEADER), "{first}");
    let read: toml::Table = toml::from_str(&first).unwrap();
    let head = read["blueprint"].as_table().unwrap();
    assert_eq!(head.len(), 3);
    assert_eq!(head["name"].as_str(), Some("polywright-coder"));
    assert_eq!(head["version"].as_str(), Some("0.4.0"));
    assert_eq!(head["description"].as_str(), Some("Codes."));
    let back = serde_json::to_value(&read["graph"]).unwrap();
    assert_eq!(back, graph());
    assert_eq!(digest(&first), digest(&first.clone()));
    assert_eq!(digest(&first).len(), 64);
    // Another version is another manifest, and another digest.
    let newer = manifest("polywright-coder", "0.5.0", "Codes.", &graph()).unwrap();
    assert_ne!(digest(&newer), digest(&first));
}

#[test]
fn a_saved_agent_s_manifest_says_it_was_saved_and_holds_the_same_graph() {
    let saved = saved_manifest("tidy", "2", "Tidies.", &graph()).unwrap();
    assert!(saved.starts_with(SAVED_HEADER), "{saved}");
    let read: toml::Table = toml::from_str(&saved).unwrap();
    assert_eq!(read["blueprint"]["name"].as_str(), Some("tidy"));
    assert_eq!(serde_json::to_value(&read["graph"]).unwrap(), graph());
    assert!(saved_manifest("tidy", "2", "", &serde_json::json!({ "a": null })).is_err());
    assert_eq!(
        read_manifest(&saved),
        Some(("Tidies.".to_string(), graph()))
    );
    assert_eq!(
        read_manifest("[blueprint]\nname = \"x\""),
        Some((String::new(), serde_json::json!({})))
    );
    assert_eq!(read_manifest("not toml ["), None);
}

#[test]
fn a_project_agent_s_blueprint_says_so_and_holds_the_same_graph() {
    let name = "polywright-movie-3fa9c1-frame-checker";
    let (installed, graph_digest) = project_written(name, "1", "Draws.", &graph()).unwrap();
    assert!(is_project_manifest(&installed), "{installed}");
    assert!(!is_project_manifest(
        &manifest(name, "1", "Draws.", &graph()).unwrap()
    ));
    assert_eq!(graph_digest, graph_digest_of());
    let read: toml::Table = toml::from_str(&installed).unwrap();
    assert_eq!(read["blueprint"]["name"].as_str(), Some(name));
    assert_eq!(serde_json::to_value(&read["graph"]).unwrap(), graph());
}

/// The digest of [`graph`] alone.
fn graph_digest_of() -> String {
    graph_digest(&graph()).unwrap()
}

#[test]
fn a_graph_toml_cannot_hold_is_refused_saying_where() {
    let null = json!({"stages": [{"name": "plan", "seed": null}]});
    assert_eq!(
        manifest("n", "1", "d", &null),
        Err("graph.stages[0].seed: TOML has no null".to_string())
    );
    let huge = json!({"max": u64::MAX});
    assert_eq!(
        manifest("n", "1", "d", &huge),
        Err(format!("graph.max: {} is too large for TOML", u64::MAX))
    );
    assert_eq!(
        manifest("n", "1", "d", &json!(["not", "a", "table"])),
        Err("graph: a graph is a table".to_string())
    );
}

#[test]
fn digests_are_shown_short() {
    let long = "0123456789abcdef0123";
    assert_eq!(short(long), "0123456789ab");
    assert_eq!(short("abc"), "abc");
    assert_eq!(
        by_name_words("polywright-coder", long),
        "installed blueprint polywright-coder@0123456789ab"
    );
    assert_eq!(inline_words("why"), "inline: why");
}

#[test]
fn stages_are_summarized_and_their_changes_said() {
    let old = stage_summaries(&graph());
    assert_eq!(old.len(), 2);
    assert_eq!(old[0].models, ["muse-spark-1.3", "gpt-5"]);
    assert_eq!(old[0].effort.as_deref(), Some("low"));
    assert!(old[1].models.is_empty());
    assert_eq!(old[1].effort, None);
    assert_eq!(stage_summaries(&json!({})), Vec::new());
    assert_eq!(stage_changes(&old, &old), Vec::<String>::new());
    let mut newer = graph();
    newer["stages"][0]["model"] = json!({"effort": "high", "models": []});
    newer["stages"][0]["system_prompt"] = json!("Plan it better.");
    newer["stages"][1]["name"] = json!("report");
    newer["stages"][1]["model"] = json!({"effort": "low"});
    let changes = stage_changes(&old, &stage_summaries(&newer));
    assert_eq!(
        changes,
        [
            "plan: models muse-spark-1.3, gpt-5 → none.",
            "plan: effort low → high.",
            "plan: prompts changed.",
            "New stage: report.",
            "Stage removed: summary.",
        ]
    );
    let back = stage_changes(&stage_summaries(&newer), &old);
    assert!(
        back.contains(&"plan: effort high → low.".to_string()),
        "{back:?}"
    );
    let mut no_effort = graph();
    no_effort["stages"][0]["model"]
        .as_object_mut()
        .unwrap()
        .remove("effort");
    let lines = stage_changes(&old, &stage_summaries(&no_effort));
    assert_eq!(lines, ["plan: effort low → default."]);
}

#[test]
fn a_copy_is_classified_by_its_digests_and_its_graph_alone() {
    use BlueprintState::*;
    let shipped = Digests {
        manifest: "new",
        graph: "g2",
    };
    let recorded = |manifest, graph| Some(Digests { manifest, graph });
    let cases = [
        (None, recorded("a", "g1"), Missing),
        (None, None, Missing),
        (Some("new"), None, Current),
        (Some("new"), recorded("old", "g1"), Current),
        // Only its version changed: the copy installed stays.
        (Some("old"), recorded("old", "g2"), Current),
        (Some("old"), recorded("old", "g1"), Outdated),
        (Some("old"), recorded("old", ""), Outdated),
        (Some("edited"), recorded("old", "g2"), Modified),
        (Some("theirs"), None, Foreign),
    ];
    for (installed, recorded, state) in cases {
        assert_eq!(
            BlueprintState::classify(installed, shipped, recorded),
            state,
            "{installed:?} {recorded:?}"
        );
    }
}

#[test]
fn a_graph_digest_ignores_the_version_and_the_key_order() {
    let digest = graph_digest(&graph()).unwrap();
    let mut shuffled = serde_json::Map::new();
    for (key, value) in graph().as_object().unwrap().iter().rev() {
        shuffled.insert(key.clone(), value.clone());
    }
    assert_eq!(graph_digest(&Value::Object(shuffled)).unwrap(), digest);
    let one = manifest("n", "1.0.0", "d", &graph()).unwrap();
    let two = manifest("n", "2.0.0", "d", &graph()).unwrap();
    assert_ne!(blueprints_digest(&one), blueprints_digest(&two));
    let mut changed = graph();
    changed["entry"] = json!("summary");
    assert_ne!(graph_digest(&changed).unwrap(), digest);
    assert_eq!(
        graph_digest(&json!({"seed": null})),
        Err("graph.seed: TOML has no null".to_string())
    );
    assert_eq!(
        graph_digest(&json!(["not", "a", "table"])),
        Err("graph: a graph is a table".to_string())
    );
    assert_eq!(
        waiting_words("Coder"),
        "Waiting for your answer about the Coder agent"
    );
}

/// [`digest`], named apart from the local it would shadow.
fn blueprints_digest(text: &str) -> String {
    super::digest(text)
}

#[test]
fn each_state_says_where_it_stands_and_what_brings_it_up_to_date() {
    use BlueprintState::*;
    let cases = [
        (Missing, "Not installed", Some("Install"), false),
        (Current, "Up to date", None, false),
        (Outdated, "Update available", Some("Update"), true),
        (
            Modified,
            "Changed outside PolyWright",
            Some("Replace"),
            true,
        ),
        (
            Foreign,
            "Not installed by PolyWright",
            Some("Replace"),
            true,
        ),
    ];
    for (state, words, action, overwrites) in cases {
        assert_eq!(state.words(), words);
        assert_eq!(state.action(), action);
        assert_eq!(state.overwrites(), overwrites);
    }
    let row = AgentBlueprint {
        name: "polywright-coder".to_string(),
        agent: "Coder".to_string(),
        state: Modified,
        kept: true,
        installed_version: Some("0.3.0".to_string()),
        installed_digest: Some("d".to_string()),
        changes: Vec::new(),
    };
    assert_eq!(row.status(), "Changed outside PolyWright (kept yours)");
    let current = AgentBlueprint {
        state: Current,
        ..row.clone()
    };
    assert_eq!(current.status(), "Up to date");
    let unkept = AgentBlueprint { kept: false, ..row };
    assert_eq!(unkept.status(), "Changed outside PolyWright");
}

#[test]
fn the_question_says_what_replacing_does_and_what_changed() {
    let id = question_id("polywright-coder");
    assert_eq!(id, "polywright.blueprint.polywright-coder");
    assert!(is_question(&id));
    assert!(!is_question("i1"));
    let changes = vec!["plan: effort low → high.".to_string()];
    assert_eq!(
        question("Coder", BlueprintState::Outdated, &changes),
        "PolyWright has a newer version of the Coder agent. Update the copy installed in \
         Leviath?\n• plan: effort low → high.\nDeny cancels the task."
    );
    for state in [BlueprintState::Modified, BlueprintState::Foreign] {
        assert_eq!(
            question("Coder", state, &[]),
            "The Coder agent in Leviath was changed outside PolyWright. Replace it with \
             PolyWright's version, or keep yours?\nDeny cancels the task."
        );
    }
    let labels = |state, outdated| -> Vec<String> {
        choices(state, outdated)
            .into_iter()
            .map(|choice| format!("{}={}", choice.id, choice.label))
            .collect()
    };
    assert_eq!(
        labels(BlueprintState::Outdated, 1),
        ["replace=Update", "keep=Keep the installed one"]
    );
    assert_eq!(
        labels(BlueprintState::Outdated, 3),
        [
            "replace=Update",
            "replace-all=Update all 3 agents",
            "keep=Keep the installed one"
        ]
    );
    assert_eq!(
        labels(BlueprintState::Modified, 3),
        ["replace=Replace", "keep=Keep mine"]
    );
    assert!(replace_confirm("Coder", BlueprintState::Outdated).contains("newer version"));
    assert!(replace_confirm("Coder", BlueprintState::Foreign).contains("are lost"));
}

/// A blueprint rendered for the machine is replaced without a question
/// only where PolyWright wrote the copy that is there.
#[test]
fn a_rendered_copy_is_updated_silently_only_when_polywright_last_wrote_it() {
    let cases = [
        (BlueprintState::Missing, Upkeep::Install),
        (BlueprintState::Current, Upkeep::Leave),
        (BlueprintState::Outdated, Upkeep::Update),
        (BlueprintState::Modified, Upkeep::Ask),
        (BlueprintState::Foreign, Upkeep::Ask),
    ];
    for (state, upkeep) in cases {
        assert_eq!(state.rendered_upkeep(), upkeep, "{state:?}");
    }
    // The copy PolyWright wrote on a machine whose models have since
    // changed: its manifest is the recorded one, its graph is not the
    // rendered one.
    let rendered = Digests {
        manifest: "m2",
        graph: "g2",
    };
    let recorded = Digests {
        manifest: "m1",
        graph: "g1",
    };
    let state = BlueprintState::classify(Some("m1"), rendered, Some(recorded));
    assert_eq!(state.rendered_upkeep(), Upkeep::Update);
    // The user edited it since: theirs to keep or replace.
    let state = BlueprintState::classify(Some("edited"), rendered, Some(recorded));
    assert_eq!(state.rendered_upkeep(), Upkeep::Ask);
}
