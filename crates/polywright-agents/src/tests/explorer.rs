//! The project explorer: a read-only graph whose answer is a project map.

use polywright_core::project_map::{
    Area, CandidateKind, CandidatePart, DocNote, DomainFinding, ExistingTool, ProjectMap,
    WorkflowCommand, domains,
};

use super::*;

/// A map with every field the explorer writes set.
fn full_map() -> Value {
    json!({
        "summary": "A short film, cut in Final Cut Pro.",
        "domains": [{"domain": "film", "evidence": ["Short Film.fcpxml"]}],
        "structure": [{"path": "footage", "holds": "The camera originals."}],
        "workflows": [{"stage": "export", "command": "ffmpeg -i cut.mov cut.mp4", "source": "NOTES.md:3"}],
        "docs": [{"path": "notes/shot-list.md", "about": "The shots, in order."}],
        "conventions": ["Clips are named by card and clip: A001_C001."],
        "tools": [{"name": "Final Cut Pro", "kind": "project file", "evidence": "Short Film.fcpxml"}],
        "kinds": [{
            "id": "clip",
            "name": "Clip",
            "description": "One take from the camera.",
            "folder": "footage",
            "discover": "footage/*",
            "parts": [{"slot": "clip", "glob": "{id}.*", "accepts": ["video/*"]}]
        }],
        "questions": ["Which cut is the latest?"]
    })
}

/// The keys `value` serializes to.
fn keys(value: &impl Serialize) -> BTreeSet<String> {
    let value = serde_json::to_value(value).expect("serializes");
    value
        .as_object()
        .expect("an object")
        .keys()
        .cloned()
        .collect()
}

#[test]
fn the_explorer_reads_every_area_and_never_writes() {
    let catalog = catalog();
    let explorer = &catalog.project_explorer;
    assert_eq!(explorer.id, PROJECT_EXPLORER_ID);
    assert!(explorer.read_only);
    let graph = &explorer.graph;
    assert_eq!(graph["entry"], "explore");
    let names: Vec<&str> = stages(graph)
        .iter()
        .map(|stage| stage["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["explore", "map"]);
    let explore = &stages(graph)[0];
    assert_eq!(
        tools_of(explore),
        [
            "read_file",
            "read_files",
            "list_dir",
            "search_files",
            "context_write",
            "context_append",
            "context_read"
        ]
    );
    for denied in ["write_file", "edit_file", "shell", "bash"] {
        assert_eq!(graph["tool_permissions"][denied], "deny", "{denied}");
    }
    for allowed in ["read_file", "read_files", "list_dir", "search_files"] {
        assert_eq!(graph["tool_permissions"][allowed], "allow", "{allowed}");
    }
    let inputs: Vec<&str> = graph["inputs"]
        .as_array()
        .expect("inputs")
        .iter()
        .map(|input| input["name"].as_str().expect("a name"))
        .collect();
    assert_eq!(
        inputs,
        ["task", "prescan", "environment", "project", "autonomy"]
    );
    let prompt = prompt_words(explore);
    for phrase in [
        "Be thorough: this is the audit the rest relies on, not a summary.",
        "Visit every area `task` names",
        "Never assume it is code.",
        "a code-heavy project may have few or none",
        "Never ask the user anything",
    ] {
        assert!(prompt.contains(phrase), "says {phrase:?}");
    }
    let map = &stages(graph)[1];
    assert_eq!(map["mode"], "output");
    assert_eq!(map["output"]["format"], "json");
    assert_eq!(map["output"]["schema"], crate::explorer::project_map());
}

#[test]
fn the_explorer_s_answer_is_a_project_map() {
    let schema = crate::explorer::project_map();
    let full = full_map();
    assert_eq!(check(&schema, &full, "map"), Ok(()));
    let parsed: ProjectMap = serde_json::from_value(full.clone()).expect("a project map");
    assert_eq!(parsed.kinds[0].discover.as_deref(), Some("footage/*"));
    // Every field it writes is one of the map's; PolyWright fills the rest.
    let mut fields = keys(&parsed);
    for own in ["explored", "totals"] {
        assert!(fields.remove(own), "{own}");
    }
    assert_eq!(properties(&schema), fields);
    let items = |name: &str| &schema["properties"][name]["items"];
    assert_eq!(
        properties(items("domains")),
        keys(&DomainFinding::default())
    );
    assert_eq!(
        properties(items("workflows")),
        keys(&WorkflowCommand::default())
    );
    assert_eq!(properties(items("docs")), keys(&DocNote::default()));
    assert_eq!(properties(items("tools")), keys(&ExistingTool::default()));
    let area: BTreeSet<String> = ["path", "holds"].map(String::from).into();
    assert!(properties(items("structure")).is_subset(&keys(&Area::default())));
    assert_eq!(properties(items("structure")), area);
    let mut kind = keys(&CandidateKind::default());
    assert!(kind.remove("count"), "PolyWright counts the items itself");
    assert_eq!(properties(items("kinds")), kind);
    assert_eq!(
        properties(&items("kinds")["properties"]["parts"]["items"]),
        keys(&CandidatePart::default())
    );
    let ids: Vec<&str> = domains::DOMAINS.iter().map(|domain| domain.id).collect();
    assert_eq!(crate::explorer::DOMAIN_IDS.to_vec(), ids);
    let mut extra = full;
    extra["unexpected"] = json!(1);
    assert!(check(&schema, &extra, "map").is_err());
}

#[test]
fn the_planners_take_the_project_map() {
    let catalog = catalog();
    for graph in [
        &specialist(&catalog, PANEL_DESIGNER_ID).graph,
        &catalog.agent_creator.graph,
    ] {
        let region = graph["layout"]["regions"]
            .as_array()
            .expect("regions")
            .iter()
            .find(|region| region["name"] == PROJECT_MAP_INPUT);
        assert_eq!(region.expect("a project_map region")["kind"], "pinned");
    }
    let planner = serde_json::to_string(&specialist(&catalog, PANEL_DESIGNER_ID).graph).unwrap();
    let survey = prompt_words(&stages(&specialist(&catalog, PANEL_DESIGNER_ID).graph)[0]);
    assert!(survey.contains("Read at most two files under `.polywright/` in all"));
    assert!(!planner.contains("\".polywright/project.toml\""));
    for creator in [
        &catalog.project_creator.instructions,
        &catalog.existing_project_creator.instructions,
    ] {
        assert!(creator.contains("- `project_map`: "));
        assert!(
            creator.contains("never suggest source control")
                || creator.contains("Never suggest source control")
        );
    }
    let existing = &catalog.existing_project_creator.instructions;
    assert!(existing.contains("Give a kind whose items are already on disk its `discover`"));
    assert!(!existing.contains("this is a summary, not an audit"));
}
