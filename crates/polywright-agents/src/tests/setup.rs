//! The slice planner and the job deriver: read-only graphs whose answers
//! are a slice and a list of jobs.

use polywright_backend::tools::SlicePlanned;
use polywright_core::jobs::JobsDerived;

use super::*;

/// A slice with every field the planner writes set.
fn full_slice() -> Value {
    json!({
        "summary": "One level with a player, a slime and a fireball.",
        "items": [{
            "kind": "enemy",
            "item": "slime",
            "fields": {"hp": 3, "speed": 1.5},
            "links": [{"name": "level", "items": ["level/one"]}],
            "text": {"slot": "notes", "content": "Slow, bouncy."}
        }],
        "media": [{"item": "enemy/slime", "slot": "sprite", "agent": "sprite-artist", "what": "A green slime, idle and hop.", "units": 4}],
        "code": [{"what": "The level scene and its spawn points.", "files": ["level.tscn"]}],
        "wire": "Load the slime's sheet in the enemy scene.",
        "checks": ["godot --headless --quit"],
        "notes": "Music is a single loop."
    })
}

/// Jobs with every field the deriver writes set.
fn full_jobs() -> Value {
    json!({
        "jobs": [{
            "id": "tune-enemy",
            "title": "Tune an enemy",
            "what": "Adjust an enemy's stats and replay the level.",
            "frequency": "per_item",
            "need": "panel",
            "kinds": ["enemy"],
            "files": ["enemies/slime.toml"],
            "agents": ["sprite-artist"],
            "commands": ["godot --headless --quit"]
        }],
        "notes": "Levels change most."
    })
}

/// The keys of the object `value`.
fn value_keys(value: &Value) -> BTreeSet<String> {
    value
        .as_object()
        .expect("an object")
        .keys()
        .cloned()
        .collect()
}

/// The output stage's schema of `definition`.
fn answer_schema(definition: &SpecialistDefinition) -> Value {
    terminal(&definition.graph)["output"]["schema"].clone()
}

#[test]
fn both_only_read_and_answer_in_json_after_an_open_study() {
    let catalog = catalog();
    for (definition, id, first, last) in [
        (&catalog.slice_planner, SLICE_PLANNER_ID, "survey", "slice"),
        (&catalog.job_deriver, JOB_DERIVER_ID, "study", "jobs"),
    ] {
        assert_eq!(definition.id, id);
        assert!(definition.read_only, "{id}");
        assert!(definition.name.is_ascii() && definition.description.is_ascii());
        let graph = &definition.graph;
        assert_eq!(stage_order(graph), [first, last], "{id}");
        for denied in ["write_file", "edit_file", "shell", "bash"] {
            assert_eq!(graph["tool_permissions"][denied], "deny", "{id}: {denied}");
        }
        assert_eq!(terminal(graph)["output"]["format"], "json", "{id}");
        assert_eq!(tools_of(terminal(graph)), ["submit_output"], "{id}");
        assert!(catalog.specialist(id).is_none(), "{id} is not dispatchable");
        let inputs: Vec<&str> = graph["inputs"]
            .as_array()
            .expect("inputs")
            .iter()
            .map(|input| input["name"].as_str().expect("a name"))
            .collect();
        assert_eq!(inputs[0], "task", "{id}");
        assert!(inputs.contains(&"autonomy"), "{id}");
        assert!(inputs.contains(&PROJECT_MAP_INPUT), "{id}");
    }
    let words = prompt_words(designer_stage(&catalog.slice_planner.graph, "survey"));
    for phrase in [
        "cheap",
        "Never media as code or text",
        "never placeholders or",
    ] {
        assert!(words.contains(phrase), "the slice planner says {phrase:?}");
    }
    let words = prompt_words(designer_stage(&catalog.job_deriver.graph, "study"));
    for phrase in [
        "how often",
        "\"panel\"",
        "\"agent\"",
        "Cover every kind and every agent",
    ] {
        assert!(words.contains(phrase), "the job deriver says {phrase:?}");
    }
}

#[test]
fn the_slice_s_schema_matches_its_type() {
    let schema = answer_schema(&catalog().slice_planner);
    let full = full_slice();
    check(&schema, &full, "slice").expect("a full slice fits");
    let planned: SlicePlanned = serde_json::from_value(full.clone()).expect("it reads");
    assert_eq!(serde_json::to_value(&planned).unwrap(), full);
    assert_eq!(
        properties(&schema),
        value_keys(&serde_json::to_value(&planned).unwrap())
    );
    let least = json!({"summary": "x"});
    check(&schema, &least, "slice").expect("only a summary is required");
    assert_eq!(required(&schema), BTreeSet::from(["summary".to_string()]));
    let wrong = json!({"summary": "x", "media": [{"item": "a/b", "agent": "c"}]});
    assert!(check(&schema, &wrong, "slice").is_err(), "media says what");
}

#[test]
fn the_jobs_schema_matches_their_type() {
    let schema = answer_schema(&catalog().job_deriver);
    let full = full_jobs();
    check(&schema, &full, "jobs").expect("full jobs fit");
    let derived: JobsDerived = serde_json::from_value(full.clone()).expect("they read");
    assert_eq!(serde_json::to_value(&derived).unwrap(), full);
    let job = &schema["properties"]["jobs"]["items"];
    assert_eq!(
        properties(job),
        value_keys(&serde_json::to_value(&derived.jobs[0]).unwrap())
    );
    let wrong =
        json!({"jobs": [{"id": "a", "title": "A", "frequency": "hourly", "need": "panel"}]});
    assert!(
        check(&schema, &wrong, "jobs").is_err(),
        "frequencies are closed"
    );
}

#[test]
fn the_panel_planner_plans_from_the_jobs_and_says_which_each_panel_covers() {
    let catalog = catalog();
    let graph = &specialist(&catalog, PANEL_DESIGNER_ID).graph;
    let plan = prompt_words(designer_stage(graph, "plan"));
    assert!(
        plan.contains("When `jobs` lists the project's jobs"),
        "{plan}"
    );
    assert!(plan.contains("bind to the real items"), "{plan}");
    assert!(plan.contains("gaps a review found"), "{plan}");
    // Each brief names its blocks as their tools take them, an item editor
    // per kind, so its builder builds them, not what they say in words.
    for phrase in [
        "its blocks, one line each as its tool takes it",
        "`item_editor kind=<kind> editors=[form] agent=<agent>`, two kinds being two item editors",
        "`agent_status agent=<agent>`",
    ] {
        assert!(plan.contains(phrase), "{phrase:?} in {plan}");
    }
    let summary = prompt_words(designer_stage(graph, "summary"));
    assert!(summary.contains("- jobs: the ids of the jobs"), "{summary}");
    let schema = terminal(graph)["output"]["schema"].clone();
    let brief = &schema["properties"]["panels"]["items"];
    assert!(properties(brief).contains("jobs"));
    let planned: PanelsPlanned = serde_json::from_value(json!({"panels": [
        {"id": "enemies", "title": "Enemies", "brief": "b", "jobs": ["tune-enemy"]}
    ]}))
    .unwrap();
    assert_eq!(planned.panels[0].jobs, ["tune-enemy"]);
}
