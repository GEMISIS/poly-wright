use serde_json::json;

use super::*;

fn sent(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs
        .iter()
        .map(|(name, text)| (name.to_string(), text.to_string()))
        .collect()
}

#[test]
fn what_a_task_sends_is_declared_with_a_region_of_its_own() {
    let mut graph = json!({
        "inputs": [{"name": "task"}, {"name": "project"}],
        "layout": {"regions": [{"name": "task"}, {"name": "project"}]},
    });
    declare_context(
        &mut graph,
        &sent(&[
            ("project", "p"),
            ("items", "character/mira"),
            ("autonomy", " "),
            ("task", "never"),
            ("odd", "x"),
        ]),
    );
    let names: Vec<&str> = graph["inputs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|input| input["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["task", "project", "items", "odd"]);
    let items = &graph["layout"]["regions"][2];
    assert_eq!(items["name"], "items");
    assert_eq!(items["budget"], "3%");
    assert_eq!(graph["inputs"][2]["binds"], json!([{"region": "items"}]));
    assert_eq!(graph["layout"]["regions"][3]["budget"], "2%");
    assert_eq!(
        graph["inputs"][3]["description"],
        "Context PolyWright gives this agent."
    );
}

#[test]
fn a_region_that_exists_is_bound_not_added_again() {
    let mut graph = json!({"layout": {"regions": [{"name": "panel"}]}});
    declare_context(&mut graph, &sent(&[("panel", "Levels")]));
    assert_eq!(graph["layout"]["regions"].as_array().unwrap().len(), 1);
    assert_eq!(graph["inputs"][0]["name"], "panel");
}

#[test]
fn a_graph_without_a_layout_is_left_for_the_launch_to_refuse() {
    let mut graph = json!({"inputs": []});
    declare_context(&mut graph, &sent(&[("items", "x")]));
    assert_eq!(graph, json!({"inputs": []}));
}
