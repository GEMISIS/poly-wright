//! The conflict resolver: in the catalog but not dispatchable, a
//! well-formed inline graph that fans out past two files, fenced to the
//! conflicted files, and answering as its types say.

use polywright_backend::tools::{ConflictsResolved, FileResolved, RESOLVE_FILE_STAGE, Resolution};

use super::*;

/// The resolver's stage `name`.
fn resolver_stage<'a>(graph: &'a Value, name: &str) -> &'a Value {
    stages(graph)
        .iter()
        .find(|stage| stage["name"] == name)
        .unwrap_or_else(|| panic!("no stage {name}"))
}

/// A prompt with its line breaks read as spaces.
fn prompt(stage: &Value) -> String {
    let text = stage["system_prompt"].as_str().expect("a prompt");
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[test]
fn the_conflict_resolver_is_in_the_catalog_but_not_dispatchable() {
    let catalog = catalog();
    let resolver = &catalog.conflict_resolver;
    assert_eq!(resolver.id, CONFLICT_RESOLVER_ID);
    assert_eq!(resolver.name, "Conflict resolver");
    assert!(!resolver.read_only, "it writes the merged files");
    assert!(resolver.description.len() > 40, "it describes itself");
    assert_eq!(catalog.specialist(CONFLICT_RESOLVER_ID), None);
    assert_eq!(catalog.specialists.len(), 4, "still the contracted four");
}

#[test]
fn the_conflict_resolver_is_a_well_formed_inline_graph() {
    let catalog = catalog();
    let graph = &catalog.conflict_resolver.graph;
    assert_eq!(graph["title"], "PolyWright conflict resolver");
    let order: Vec<&str> = stages(graph)
        .iter()
        .filter_map(|stage| stage["name"].as_str())
        .collect();
    assert_eq!(
        order,
        [
            "triage",
            "resolve",
            "split",
            RESOLVE_FILE_STAGE,
            "review",
            "resolve_stale",
            "resolve_held",
            "error_recovery",
            "report"
        ]
    );
    assert_eq!(graph["entry"], "triage");
    let names = stage_names(graph);
    let edges = graph["edges"].as_array().expect("edges");
    for edge in edges {
        for end in ["from", "to"] {
            let stage = edge[end].as_str().expect("an edge end");
            assert!(names.contains(stage), "edge {end} {stage}");
        }
    }

    // It ends in one JSON report, against ConflictsResolved's schema.
    let end = terminal(graph);
    assert_eq!(end["name"], "report");
    assert_eq!(end["mode"], "output");
    assert_eq!(tools_of(end), ["submit_output"]);
    assert_eq!(end["output"]["format"], "json");
    assert_eq!(end["output"]["schema"], tools::conflicts_resolved());
    assert!(prompt(end).contains("Submit once, then end your turn without a tool call"));

    // Exactly the five inputs, task and conflicts required, each bound to
    // a region of its own.
    let inputs: Vec<(&str, bool)> = graph["inputs"]
        .as_array()
        .expect("inputs")
        .iter()
        .map(|i| (i["name"].as_str().expect("a name"), i["required"] == true))
        .collect();
    assert_eq!(
        inputs,
        [
            ("task", true),
            ("conflicts", true),
            ("original", false),
            ("project", false),
            ("autonomy", false)
        ]
    );
    let regions: BTreeSet<&str> = graph["layout"]["regions"]
        .as_array()
        .expect("regions")
        .iter()
        .map(|r| r["name"].as_str().expect("a region name"))
        .collect();
    for input in graph["inputs"].as_array().expect("inputs") {
        let region = input["binds"][0]["region"].as_str().expect("bound");
        assert!(regions.contains(region), "{region} exists");
    }
    assert!(regions.contains("conversation"));

    // Every working stage reports when it fails, and every choice falls
    // back forward: the edge listed first is the main path's.
    for name in ["triage", "resolve", "review"] {
        for when in ["error", "dead_end"] {
            assert!(
                edges.iter().any(|e| e["from"] == name && e["when"] == when),
                "{name} has a {when} edge"
            );
        }
    }
    assert!(
        edges
            .iter()
            .any(|e| e["from"] == "split" && e["when"] == "error")
    );
    let at = |name: &str| order.iter().position(|n| *n == name).expect("a stage");
    for from in &order {
        let out: Vec<&Value> = edges.iter().filter(|e| e["from"] == *from).collect();
        if let [first, _, ..] = out.as_slice() {
            assert!(first.get("when").is_none(), "{from}: {first} comes first");
            let to = first["to"].as_str().expect("an edge end");
            assert!(at(to) > at(from), "{from}: the first edge goes forward");
        }
    }

    // Model order and effort are authored in the graph; nothing names a
    // provider, a compaction model or a file, and every name is ASCII.
    for stage in stages(graph) {
        assert_eq!(
            stage["model"],
            expected_stage_model(
                CONFLICT_RESOLVER_ID,
                stage["name"].as_str().expect("a stage name")
            ),
            "{}",
            stage["name"]
        );
        let cap = match &stage["mode"]["fan_out"] {
            Value::Null => &stage["max_iterations"],
            fan_out => &fan_out["max_attempts"],
        };
        assert!(cap.as_u64().is_some(), "{} capped", stage["name"]);
    }
    assert!(graph.get("compaction").is_none());
    let mut routing = graph.clone();
    for stage in routing["stages"].as_array_mut().expect("stages") {
        stage["output"]["schema"].take();
    }
    for object in objects(&routing) {
        assert!(!object.contains_key("provider"), "names a provider");
        assert!(!object.contains_key("file"), "names a file: {object:?}");
    }
    for text in strings(graph) {
        assert!(text.is_ascii(), "ASCII only: {text}");
    }
}

#[test]
fn more_than_two_files_fan_out_one_worker_each() {
    let catalog = catalog();
    let graph = &catalog.conflict_resolver.graph;
    let triage = prompt(resolver_stage(graph, "triage"));
    assert!(triage.contains("With one or two, take the `resolve` edge"));
    assert!(triage.contains("With more than two, take the `split` edge"));

    let fan_out = &resolver_stage(graph, "split")["mode"]["fan_out"];
    let known = BTreeSet::from([
        "stage",
        "workers_available",
        "merge_stage",
        "results_region",
        "max_items",
        "max_workers",
        "on_worker_failure",
        "split_prompt",
        "max_attempts",
    ]);
    assert!(keys(fan_out).is_subset(&known), "{fan_out}");
    assert_eq!(fan_out["stage"], "split");
    assert_eq!(fan_out["merge_stage"], "review");
    assert_eq!(fan_out["on_worker_failure"], "continue");
    assert!(fan_out["max_items"].as_u64().is_some_and(|max| max > 2));
    let regions: BTreeSet<&str> = graph["layout"]["regions"]
        .as_array()
        .expect("regions")
        .iter()
        .filter_map(|region| region["name"].as_str())
        .collect();
    assert!(regions.contains(fan_out["results_region"].as_str().expect("a region")));
    let workers = fan_out["workers_available"].as_array().expect("workers");
    assert_eq!(workers.len(), 1);
    assert_eq!(
        keys(&workers[0]),
        BTreeSet::from(["name", "stage", "use_for"])
    );
    assert_eq!(workers[0]["stage"], RESOLVE_FILE_STAGE);
    let split = fan_out["split_prompt"].as_str().expect("a split prompt");
    for input in ["task", "conflicts", "original", "project"] {
        assert!(split.contains(&format!(r#""{input}": "#)), "{split}");
    }

    // The worker answers with one FileResolved, and ends its own run.
    let worker = resolver_stage(graph, RESOLVE_FILE_STAGE);
    assert_eq!(worker["allow_as_worker"], true);
    assert_eq!(worker["require_output"], true);
    assert_eq!(worker["output"]["format"], "json");
    assert_eq!(worker["output"]["schema"], tools::file_resolved());
    assert!(
        worker["max_iterations"]
            .as_u64()
            .is_some_and(|max| max <= 12)
    );
    let edges = graph["edges"].as_array().expect("edges");
    assert!(!edges.iter().any(|e| e["from"] == RESOLVE_FILE_STAGE));
    assert!(!edges.iter().any(|e| e["to"] == RESOLVE_FILE_STAGE));
    assert!(prompt(worker).contains("Submit once with submit_output"));
}

#[test]
fn the_conflict_resolver_writes_only_the_conflicted_files_and_runs_nothing() {
    let catalog = catalog();
    let graph = &catalog.conflict_resolver.graph;
    let permissions = &graph["tool_permissions"];
    for (tool, policy) in [
        ("write_file", "ask"),
        ("edit_file", "ask"),
        ("shell", "deny"),
        ("bash", "deny"),
        ("install_self_tool", "deny"),
        ("install_global_tool", "deny"),
    ] {
        assert_eq!(permissions[tool], policy, "{tool}");
    }
    for stage in stages(graph) {
        assert!(stage.get("tool_permissions").is_none());
        for tool in tools_of(stage) {
            assert!(!["shell", "bash"].contains(&tool), "{tool}");
            assert!(!tool.starts_with('@'), "{tool}");
        }
    }
    // Only the stages that settle a file may write one, and the review only
    // as the user chooses for a file a worker left unresolved.
    let review = resolver_stage(graph, "review");
    assert!(tools_of(review).contains(&"write_file"));
    assert!(!tools_of(review).contains(&"edit_file"));
    assert!(prompt(review).contains("Write only the files `task` lists"));
    for name in ["triage", "error_recovery", "report"] {
        for tool in tools_of(resolver_stage(graph, name)) {
            assert!(
                !["write_file", "edit_file"].contains(&tool),
                "{name}: {tool}"
            );
        }
    }
    for name in ["resolve", RESOLVE_FILE_STAGE] {
        let stage = resolver_stage(graph, name);
        let tools = tools_of(stage);
        assert!(tools.contains(&"write_file") && tools.contains(&"edit_file"));
        let prompt = prompt(stage);
        for phrase in [
            "Write fence: write only",
            "PolyWright puts back anything else you write",
            "Never run a command",
            "no conflict marker",
            "A binary file can only be",
            "unresolved",
        ] {
            assert!(prompt.contains(phrase), "{name} says {phrase:?}");
        }
    }
    // The resolve stage asks the user rather than leaving a file; a worker
    // never asks, and leaves it for the review to ask.
    assert!(prompt(resolver_stage(graph, "resolve")).contains("only when the user left it open"));
    assert!(
        prompt(resolver_stage(graph, RESOLVE_FILE_STAGE))
            .contains("The review stage will ask the user")
    );
    let review = prompt(resolver_stage(graph, "review"));
    assert!(review.contains("still holds a conflict marker"));
    assert!(review.contains("is unresolved"));
}

#[test]
fn the_conflict_resolver_s_answers_match_their_types() {
    holds::<FileResolved>(
        &output_spec("file", tools::file_resolved()),
        "file",
        json!({"path": "src/App.tsx", "outcome": "merged", "why": "kept both routes",
               "loses": "nothing", "value": {"title": "Both"}}),
    );
    holds::<ConflictsResolved>(
        &output_spec("resolved", tools::conflicts_resolved()),
        "resolved",
        json!({"files": [{"path": "a.js", "outcome": "ours", "why": "the user's edit wins"}]}),
    );
    // What the backend's type writes, the schema accepts.
    let every = ConflictsResolved {
        files: [
            Resolution::Merged,
            Resolution::Ours,
            Resolution::Theirs,
            Resolution::Rebase,
            Resolution::Fork,
            Resolution::Discard,
            Resolution::Unresolved,
        ]
        .into_iter()
        .map(|outcome| FileResolved {
            path: ".polywright/panels/app-preview/preview.html".to_string(),
            outcome,
            why: "both tasks added the page".to_string(),
            loses: outcome.loss().unwrap_or_default().to_string(),
            value: (outcome == Resolution::Merged).then(|| json!({"name": "Mira"})),
        })
        .collect(),
    };
    let value = serde_json::to_value(&every).expect("serializes");
    let schema = tools::conflicts_resolved();
    assert_eq!(check(&schema, &value, "resolved"), Ok(()));
    let outcomes: Vec<Value> = every.files.iter().map(|file| json!(file.outcome)).collect();
    let item = &schema["properties"]["files"]["items"];
    assert_eq!(item["properties"]["outcome"]["enum"], json!(outcomes));
    assert_eq!(json!(tools::RESOLUTIONS), json!(outcomes));
    let bad = json!({"path": "a", "outcome": "both", "why": "b"});
    assert!(check(item, &bad, "file").is_err(), "an unknown outcome");
}

#[test]
fn the_model_conflict_stages_only_recommend_what_loses_the_users_work() {
    let catalog = catalog();
    let graph = &catalog.conflict_resolver.graph;
    for name in ["resolve_stale", "resolve_held"] {
        let stage = resolver_stage(graph, name);
        assert!(
            !tools_of(stage)
                .iter()
                .any(|tool| tool.starts_with("ask_user")),
            "{name}: the card asks the user, not the stage"
        );
        let words = prompt(stage);
        assert!(words.contains("the user decides"), "{name}");
        assert!(words.contains("Don't ask the user yourself"), "{name}");
    }
    let held = prompt(resolver_stage(graph, "resolve_held"));
    assert!(held.contains("Only a merged value is carried out by PolyWright"));
}
