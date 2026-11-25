//! The graphs a project's setup runs: what the agent creator and the
//! model designer are told, and the model designer's answer.

use super::*;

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
fn no_agent_the_project_does_not_have_is_handed_work() {
    let catalog = catalog();
    // The agent creator hands it no work.
    let creator = prompt_words(stage_named(&catalog.agent_creator.graph, "study"));
    let rule = "An agent `setup` marks \"(not available: ...)\" or \"(not wanted: ...)\" is not \
                in the project: plan no hand-off to or from it.";
    assert!(creator.contains(rule), "{creator}");
}

#[test]
fn the_model_designer_names_a_field_that_sets_a_spec_value_as_the_spec_reads_it() {
    // Live run 9: the designer gave a music kind a `length` field and its
    // part a fixed `seconds`, so the field set nothing.
    let catalog = catalog();
    let design = prompt_words(stage_named(&catalog.model_designer.graph, "design"));
    for rule in [
        // PolyWright gives the field; the value goes in the spec.
        "PolyWright gives a kind a field for every value its parts' specs give, under the name \
         the spec reads it from: the parameter's own name (`seconds`, `width`), or \
         `<part>_<parameter>` when two of the kind's parts take a parameter of that name. Each \
         item starts from the spec's value and may set its own.",
        "put the value in the part's spec; you need not declare the field.",
        // One declared is held to the name, the type and the kind's value.
        "When you do declare one (for its description), use that name, the contract's type for \
         it and no default of its own.",
        "Never another word for it (`length`, `duration`), and never a field for a value the \
         spec doesn't give: such a field sets nothing, and check_model refuses it.",
    ] {
        assert!(design.contains(rule), "{rule}\n{design}");
    }
    // It sits with the part-spec guidance, before the refs.
    let at = |words: &str| design.find(words).expect(words);
    let says = at("PolyWright gives a kind a field");
    assert!(at("- `spec`:") < says && says < at("A ref is"));
    assert!(!design.contains("give the kind that field under that name"));
}

#[test]
fn the_model_s_schema_matches_its_type_and_its_stages_are_held_to_the_check() {
    use polywright_backend::tools::ModelDesigned;
    let designer = &catalog().model_designer;
    let schema = answer_schema(designer);
    let full = json!({
        "verdict": "revise",
        "kinds": [{"id": "hero", "name": "Hero", "parts": [
            {"name": "sprite", "accepts": "image/*", "contract": "image@1",
             "spec": {"width": 32, "height": 32}}]}],
        "findings": [{"kind": "hero", "part": "sprite", "problem": "p", "fix": "f"}]
    });
    check(&schema, &full, "model").expect("a full answer fits");
    let designed: ModelDesigned = serde_json::from_value(full.clone()).expect("it reads");
    assert_eq!(designed.kinds[0].parts[0].contract, "image@1");
    assert_eq!(
        properties(&schema),
        value_keys(&serde_json::to_value(&designed).unwrap())
    );
    // The design stage checks its model; the output's validator checks it
    // again; the edges wait for the model and the findings.
    let graph = &designer.graph;
    let design = stage_named(graph, "design");
    let tools = design["tools"].as_array().unwrap();
    assert!(tools.contains(&json!("items__check_model")));
    assert_eq!(design["max_revisits"], 2);
    let done = stage_named(graph, "done");
    assert_eq!(
        done["output"]["validator_tool"]["tool"],
        "items__check_model"
    );
    let edges = graph["edges"].as_array().unwrap();
    let gate = |name: &str| {
        let edge = edges.iter().find(|edge| edge["name"] == name).unwrap();
        edge["gate"]["require_regions"].clone()
    };
    assert_eq!(gate("review"), json!(["model"]));
    assert_eq!(gate("revise"), json!(["findings"]));
}
