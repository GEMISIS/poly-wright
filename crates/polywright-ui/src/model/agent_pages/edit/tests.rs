//! Changes to an agent's draft: each edit of its graph, the permissions a
//! tool brings with it, and what changed in words.

use serde_json::json;

use super::*;
use crate::tests::fixtures::video_maker;

fn stage<'a>(graph: &'a Value, name: &str) -> &'a Value {
    graph["stages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|stage| stage["name"] == name)
        .unwrap()
}

#[test]
fn a_stage_s_instructions_models_effort_and_turns_change_in_place() {
    let mut graph = video_maker().graph;
    set_instructions(&mut graph, "brief", "Write a shorter brief.");
    set_models(
        &mut graph,
        "generate",
        &["veo-3".to_string(), "sora-2".to_string()],
    );
    set_effort(&mut graph, "brief", "high");
    set_turns(&mut graph, "brief", Some(12));
    set_turns(&mut graph, "generate", None);
    let brief = stage(&graph, "brief");
    assert_eq!(brief["system_prompt"], "Write a shorter brief.");
    assert_eq!(brief["model"]["effort"], "high");
    assert_eq!(brief["max_iterations"], 12);
    let generate = stage(&graph, "generate");
    assert_eq!(
        generate["model"]["models"],
        json!([{"model": "veo-3"}, {"model": "sora-2"}])
    );
    assert_eq!(generate["model"]["effort"], "low", "the rest stays");
    assert!(generate.get("max_iterations").is_none());
}

#[test]
fn a_stage_without_a_model_table_gets_one() {
    // A stage that isn't a table is passed over.
    let mut graph = json!({"stages": ["odd", {"name": "a"}, {"name": "b", "model": "odd"}]});
    set_models(&mut graph, "a", &["muse-spark-1.3".to_string()]);
    set_effort(&mut graph, "b", "low");
    assert_eq!(
        graph["stages"][1]["model"]["models"][0]["model"],
        "muse-spark-1.3"
    );
    assert_eq!(graph["stages"][2]["model"], json!({"effort": "low"}));
    // One without tools gets a list of them.
    set_tool(&mut graph, "a", "read_file", true);
    assert_eq!(graph["stages"][1]["tools"], json!(["read_file"]));
}

#[test]
fn a_stage_that_is_not_there_changes_nothing() {
    let mut graph = video_maker().graph;
    let before = graph.clone();
    set_instructions(&mut graph, "nope", "x");
    set_models(&mut graph, "nope", &[]);
    set_effort(&mut graph, "nope", "low");
    set_turns(&mut graph, "nope", Some(1));
    set_tool(&mut graph, "nope", "shell", true);
    assert_eq!(graph, before);
    let mut bare = json!(null);
    set_instructions(&mut bare, "brief", "x");
    assert_eq!(bare, json!(null));
    let mut odd = json!({"stages": "odd"});
    set_instructions(&mut odd, "brief", "x");
    assert_eq!(odd, json!({"stages": "odd"}));
}

#[test]
fn a_tool_comes_and_goes_and_a_changing_one_asks_first() {
    let mut graph = video_maker().graph;
    set_tool(&mut graph, "brief", "list_dir", true);
    set_tool(&mut graph, "brief", "write_file", true);
    let tools = &stage(&graph, "brief")["tools"];
    assert_eq!(
        *tools,
        json!([
            "read_file",
            "read_files",
            "context_write",
            "list_dir",
            "write_file"
        ])
    );
    // It was denied: now it asks.
    assert_eq!(graph["tool_permissions"]["write_file"], "ask");
    // Turning it on twice keeps it once.
    set_tool(&mut graph, "brief", "write_file", true);
    assert_eq!(stage(&graph, "brief")["tools"].as_array().unwrap().len(), 5);
    // The last stage to have it lets it go: denied again.
    set_tool(&mut graph, "brief", "write_file", false);
    assert_eq!(graph["tool_permissions"]["write_file"], "deny");
    // A tool it doesn't name in the permissions stays unnamed.
    set_tool(&mut graph, "brief", "edit_file", true);
    assert!(graph["tool_permissions"].get("edit_file").is_none());
    // A reading tool leaves the permissions alone.
    set_tool(&mut graph, "brief", "read_file", false);
    assert_eq!(graph["tool_permissions"]["read_file"], "allow");
}

#[test]
fn a_tool_in_another_stage_keeps_its_permission() {
    let mut graph = video_maker().graph;
    set_tool(&mut graph, "brief", "shell", true);
    set_tool(&mut graph, "generate", "shell", true);
    set_tool(&mut graph, "brief", "shell", false);
    assert_eq!(graph["tool_permissions"]["shell"], "ask");
    // A stage whose tools aren't a list gets one.
    let mut odd = json!({"stages": [{"name": "a", "tools": "odd"}]});
    set_tool(&mut odd, "a", "shell", true);
    assert_eq!(odd["stages"][0]["tools"], json!(["shell"]));
}

#[test]
fn what_changed_reads_in_words() {
    let before = video_maker();
    let mut after = before.clone();
    assert_eq!(changes(&before, &after), Vec::<String>::new());
    assert_eq!(summary(&before, &after), "Changed it");
    after.name = "Reel maker".to_string();
    after.description = "Makes reels.".to_string();
    after.focus = None;
    after.model_reason = "Sora makes video.".to_string();
    set_instructions(&mut after.graph, "brief", "Shorter.");
    set_effort(&mut after.graph, "brief", "high");
    set_turns(&mut after.graph, "brief", Some(5));
    set_models(&mut after.graph, "generate", &["veo-3".to_string()]);
    set_tool(&mut after.graph, "generate", "read_file", true);
    assert_eq!(
        changes(&before, &after),
        [
            "Renamed it",
            "Changed what it does",
            "Changed its focus",
            "Changed why it uses its models",
            "Changed the brief stage's instructions, effort and turn limit",
            "Changed the generate stage's models and tools",
        ]
    );
    assert!(summary(&before, &after).starts_with("Renamed it; Changed what it does; "));
}

#[test]
fn a_change_to_how_stages_connect_is_named() {
    let before = video_maker();
    let mut after = before.clone();
    after.graph["edges"] = json!([]);
    assert_eq!(changes(&before, &after), ["Changed how its stages connect"]);
    let mut renamed = before.clone();
    renamed.graph["stages"][1]["name"] = json!("make");
    assert_eq!(
        changes(&before, &renamed),
        ["Changed how its stages connect"]
    );
    let mut fewer = before.clone();
    fewer.graph["stages"].as_array_mut().unwrap().pop();
    assert_eq!(changes(&before, &fewer), ["Changed how its stages connect"]);
    let mut permissions = before.clone();
    permissions.graph["tool_permissions"]["shell"] = json!("ask");
    assert_eq!(changes(&before, &permissions), Vec::<String>::new());
    let mut null = before.clone();
    null.graph = Value::Null;
    assert_eq!(changes(&before, &null), ["Changed how its stages connect"]);
}

#[test]
fn lists_read_in_words() {
    assert_eq!(and_list(&[]), "");
    assert_eq!(and_list(&["a"]), "a");
    assert_eq!(and_list(&["a", "b", "c"]), "a, b and c");
}
