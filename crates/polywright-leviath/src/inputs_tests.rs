//! Tests for building GraphQL variables.

use std::collections::BTreeMap;
use std::path::PathBuf;

use super::*;

/// Package D's coder graph, as JSON (generated from
/// `crates/polywright-agents/src/graphs/coder.toml`).
const CODER: &str = include_str!("../tests/fixtures/coder-graph.json");

pub fn coder() -> Value {
    serde_json::from_str(CODER).expect("graph")
}

pub fn request(graph: Value) -> TaskRequest {
    TaskRequest {
        task: TaskId("task_1".into()),
        specialist: "coder".into(),
        title: "Add a clear-done button".into(),
        instructions: "Add a button that removes finished todos.".into(),
        constraints: vec![
            "No new dependencies".into(),
            "  ".into(),
            "Keep app.js small".into(),
        ],
        acceptance: vec!["The button removes done items".into()],
        workdir: PathBuf::from("/p/.polywright/worktrees/task_1"),
        graph,
        context: vec![
            ("project".into(), "name = \"todo\"\n".into()),
            ("request".into(), "  Please add it  ".into()),
        ],
        metadata: BTreeMap::from([("polywright.project".to_string(), "todo".to_string())]),
        unattended: true,
    }
}

#[test]
fn the_coder_graph_declares_polywright_s_five_inputs() {
    let names: Vec<String> = declared_inputs(&coder()).into_iter().collect();
    assert_eq!(
        names,
        ["acceptance", "constraints", "project", "request", "task"]
    );
    assert!(declared_inputs(&json!({})).is_empty());
    assert!(declared_inputs(&json!({ "inputs": [{ "type": "x" }] })).is_empty());
}

#[test]
fn each_part_goes_to_its_own_input() {
    let inputs = spawn_inputs(&request(coder()));
    assert_eq!(
        inputs,
        vec![
            json!({ "name": "task", "value": { "text": "Add a clear-done button\n\nAdd a button that removes finished todos." } }),
            json!({ "name": "constraints", "value": { "text": "No new dependencies\nKeep app.js small" } }),
            json!({ "name": "acceptance", "value": { "text": "The button removes done items" } }),
            json!({ "name": "project", "value": { "text": "name = \"todo\"" } }),
            json!({ "name": "request", "value": { "text": "Please add it" } }),
        ]
    );
}

#[test]
fn empty_parts_are_left_out() {
    let mut req = request(coder());
    req.constraints.clear();
    req.acceptance = vec![" ".into()];
    req.context = vec![("project".into(), "  ".into())];
    req.instructions = String::new();
    assert_eq!(
        spawn_inputs(&req),
        vec![json!({ "name": "task", "value": { "text": "Add a clear-done button" } })]
    );
}

#[test]
fn parts_a_graph_does_not_declare_are_folded_into_the_task() {
    let mut req = request(json!({ "inputs": [{ "name": "task" }, { "name": "constraints" }] }));
    req.context.push(("task".into(), "not an input".into()));
    let inputs = spawn_inputs(&req);
    assert_eq!(inputs.len(), 2);
    let task = inputs[0]["value"]["text"].as_str().expect("text");
    assert!(
        task.contains("## acceptance\n\nThe button removes done items"),
        "{task}"
    );
    assert!(task.contains("## project\n\nname = \"todo\""), "{task}");
    assert!(task.contains("## task\n\nnot an input"), "{task}");
    assert_eq!(inputs[1]["name"], "constraints");
}

#[test]
fn a_spawn_request_carries_graph_workdir_launch_and_metadata() {
    let req = request(json!({ "entry": "a", "inputs": [{ "name": "task" }] }));
    let spawn = spawn_request(&req, "w1");
    assert_eq!(spawn["source"], json!({ "graph": req.graph }));
    assert_eq!(spawn["workdir"], "/p/.polywright/worktrees/task_1");
    assert_eq!(spawn["launch"], json!({ "unattended": { "all": true } }));
    assert_eq!(
        spawn["delivery"],
        json!({ "metadata": [
            { "key": "polywright.project", "value": "todo" },
            { "key": "polywright.task", "value": "task_1" },
            { "key": "polywright.window", "value": "w1" },
        ] })
    );
    let mut attended = req.clone();
    attended.unattended = false;
    let spawn = spawn_request(&attended, "w1");
    // Left out, never null: `@oneOf` refuses a null.
    assert_eq!(spawn.get("launch"), None);
    assert!(!spawn.to_string().contains("null"));
}

#[test]
fn the_task_filter_names_the_task_and_widens_on_status() {
    let task = TaskId("task_9".into());
    assert_eq!(
        events_variables(&task),
        json!({
            "filter": {
                "metadata": { "some": { "key": { "eq": "polywright.task" }, "value": { "eq": "task_9" } } },
                "status": { "isNull": false },
            },
            "types": ["RUN_STATUS_CHANGED", "STAGE_TRANSITIONED", "TOOL_CALL_STARTED", "TOOL_CALL_FINISHED", "INTERACTION_OPENED", "RUN_COMPLETED"],
        })
    );
}

#[test]
fn answers_are_one_of_member() {
    let options = vec!["Yes".to_string(), "No".to_string()];
    assert_eq!(
        answer_write(&InteractionAnswer::Approve, &[]),
        Ok(json!({ "approve": { "scope": "ONCE" } }))
    );
    assert_eq!(
        answer_write(&InteractionAnswer::Deny { feedback: None }, &[]),
        Ok(json!({ "deny": {} }))
    );
    assert_eq!(
        answer_write(
            &InteractionAnswer::Deny {
                feedback: Some("use yarn".into())
            },
            &[]
        ),
        Ok(json!({ "deny": { "feedback": "use yarn" } }))
    );
    assert_eq!(
        answer_write(&InteractionAnswer::Choice("No".into()), &options),
        Ok(json!({ "choice": 1 }))
    );
    assert_eq!(
        answer_write(&InteractionAnswer::Choice("Maybe".into()), &options),
        Err("\"Maybe\" is not one of the options (Yes, No)".into())
    );
    assert_eq!(
        answer_write(&InteractionAnswer::Text("blue".into()), &[]),
        Ok(json!({ "text": "blue" }))
    );
}
