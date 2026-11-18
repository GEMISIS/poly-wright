//! Shared fixtures for the agent creator and capability routing tests: a
//! 3D-mesh need, a model and a provider that handle it, designs, and ways to
//! finish a specialist's task with an answer.

use polywright_backend::TaskEvent;
use polywright_core::capability::{
    CapabilityStatus, ContentNeed, Direction, ModelInfo, ModelRoute, ProviderAuth, ProviderInfo,
};
use polywright_core::clock::Timestamp;
use polywright_core::specialist::{ProjectSpecialist, SPECIALIST_SCHEMA};
use polywright_core::task::{TaskResult, TaskStatus};
use polywright_core::{CapabilityRequestId, Event, TaskId};
use serde_json::{Value, json};

use super::support::*;

/// Reading 3D meshes.
pub(crate) fn obj() -> ContentNeed {
    ContentNeed {
        purpose: None,
        mime: "model/stl".to_string(),
        direction: Direction::Read,
        why: "it reads the meshes".to_string(),
    }
}

/// [`obj`] as the model writes it.
pub(crate) fn obj_json() -> Value {
    json!({"mime": "model/stl", "direction": "read", "why": "it reads the meshes"})
}

/// A model that reads meshes and takes tools, on `acme`.
pub(crate) fn mesh_model(configured: bool) -> ModelInfo {
    ModelInfo {
        provider: "acme".to_string(),
        model: "mesh-1".to_string(),
        display_name: Some("Mesh One".to_string()),
        input_types: vec!["text/*".to_string(), "model/*".to_string()],
        output_types: vec!["text/*".to_string()],
        supports_tools: true,
        context_window: None,
        configured,
        pricing: None,
    }
}

/// The provider `acme`, which takes an API key.
pub(crate) fn acme(configured: bool) -> ProviderInfo {
    ProviderInfo {
        id: "acme".to_string(),
        name: "Acme AI".to_string(),
        auth: ProviderAuth::ApiKey,
        configured,
    }
}

/// Where [`mesh_model`] routes.
pub(crate) fn mesh_route() -> ModelRoute {
    ModelRoute {
        provider: "acme".to_string(),
        model: "mesh-1".to_string(),
    }
}

/// A design's graph whose working stage has `tools`, with a shell its
/// permissions try to allow.
pub(crate) fn graph(tools: &[&str]) -> Value {
    json!({
        "title": "Mesh checker",
        "entry": "inspect",
        "tool_permissions": {"read_file": "allow", "shell": "allow"},
        "inputs": [task_input()],
        "layout": layout(vec![pinned("task")]),
        "stages": [
            {"name": "inspect", "model_role": "defined", "tools": tools},
            {"name": "report", "model_role": "fast", "mode": "output", "allow_complete": true, "require_output": true, "tools": ["submit_output"]}
        ],
        "edges": [{"name": "report", "from": "inspect", "to": "report"}]
    })
}

/// [`graph`] as it is saved: each stage's role expanded into its models.
pub(crate) fn saved_graph(tools: &[&str]) -> Value {
    let mut graph = graph(tools);
    polywright_core::capability::roles::expand(&mut graph).expect("the roles expand");
    graph
}

/// The agent creator's answer: a design with `id`, whose working stage has
/// `tools`.
pub(crate) fn draft(id: &str, read_only: bool, tools: &[&str]) -> String {
    declared(json!({
        "id": id,
        "name": "Mesh checker",
        "description": "Checks meshes for holes.",
        "read_only": read_only,
        "graph": graph(tools)
    }))
    .to_string()
}

/// The purpose a design declares for media of `mime`'s family, as these
/// tests' creator does.
fn purpose_of(mime: &str) -> &'static str {
    match mime.split('/').next().unwrap_or_default() {
        "audio" => "music",
        "image" => "illustration",
        "video" => "video",
        "model" => "3d_model",
        _ => "prose",
    }
}

/// `design` (a creator's answer, or its graph alone) as the agent creator
/// is now told to write it: each stage that names only Meta's text models
/// names a `model_role` instead, `open` when its list leads with Muse
/// Wonder, `defined` otherwise. Its other model settings are kept.
pub(crate) fn roled(mut design: Value) -> Value {
    let graph = match design.get("graph").is_some() {
        true => &mut design["graph"],
        false => &mut design,
    };
    for stage in graph["stages"].as_array_mut().into_iter().flatten() {
        let names: Vec<String> = stage["model"]["models"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|entry| entry["model"].as_str().map(String::from))
            .collect();
        let text =
            |name: &String| name.starts_with("muse-spark") || name.starts_with("muse-wonder");
        if names.is_empty() || !names.iter().all(text) {
            continue;
        }
        let role = match names[0].starts_with("muse-wonder") {
            true => "open",
            false => "defined",
        };
        if let Some(model) = stage["model"].as_object_mut() {
            model.remove("models");
        }
        stage["model_role"] = json!(role);
    }
    design
}

/// `design` with the `stages` a creator declares for its graph, when it
/// declares none: each stage that routes or hands back media makes it
/// (for the purpose of its family), an output stage that reports reports,
/// and every other works in prose. Its text stages name a role ([`roled`]).
pub(crate) fn declared(design: Value) -> Value {
    let mut design = roled(design);
    if design.get("stages").is_some() {
        return design;
    }
    let stages = design["graph"]["stages"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let declared: Vec<Value> = stages
        .iter()
        .map(|stage| {
            let mut outputs: Vec<String> = stage["output_routing"]
                .as_object()
                .map(|routes| routes.keys().cloned().collect())
                .unwrap_or_default();
            let artifacts = stage["output"]["artifacts"]
                .as_array()
                .into_iter()
                .flatten();
            for artifact in artifacts.filter_map(|artifact| artifact["mime_type"].as_str()) {
                if !outputs.iter().any(|known| known == artifact) {
                    outputs.push(artifact.to_string());
                }
            }
            outputs.retain(|mime| !mime.starts_with("text/") && !mime.starts_with("application/"));
            let role = match (outputs.is_empty(), stage["mode"] == "output") {
                (false, _) => "make",
                (true, true) => "report",
                (true, false) => "work",
            };
            let purpose = outputs.first().map_or("prose", |mime| purpose_of(mime));
            json!({"name": stage["name"], "role": role, "purpose": purpose, "outputs": outputs})
        })
        .collect();
    design["stages"] = json!(declared);
    design
}

/// create_specialist's arguments.
pub(crate) fn creating(read_only: bool, needs: Vec<Value>) -> Value {
    json!({"purpose": "Check the game's meshes for holes", "needs": needs, "read_only": read_only})
}

/// A saved project specialist with `needs`.
pub(crate) fn mine(id: &str, needs: Vec<ContentNeed>, read_only: bool) -> ProjectSpecialist {
    ProjectSpecialist {
        schema: SPECIALIST_SCHEMA,
        id: id.to_string(),
        name: format!("{id} name"),
        description: format!("does {id} work"),
        read_only,
        focus: None,
        needs,
        regions: Vec::new(),
        model_reason: String::new(),
        route: None,
        graph: saved_graph(&["read_file"]),
        stages: Vec::new(),
        roles: Vec::new(),
        created_at: Timestamp::now(),
        consumes: Vec::new(),
        produces: Vec::new(),
    }
}

/// Finish `task` with `status` and an answer of `summary`.
pub(crate) fn answer(h: &Harness, task: &TaskId, status: TaskStatus, summary: &str) {
    h.rig.backend.emit(
        task,
        TaskEvent::Finished {
            task: task.clone(),
            status,
            result: Some(TaskResult {
                summary: summary.to_string(),
                ..TaskResult::default()
            }),
        },
    );
}

/// Wait for the next [`Event::CapabilityNeeded`] and return its request and
/// status.
pub(crate) fn needed(h: &mut Harness) -> (CapabilityRequestId, CapabilityStatus) {
    match h.next("a capability request", &|e| {
        matches!(e, Event::CapabilityNeeded { .. })
    }) {
        Event::CapabilityNeeded {
            request, status, ..
        } => (request, status),
        other => unreachable!("{other:?}"),
    }
}
