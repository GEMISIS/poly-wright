//! Every blueprint installed in Leviath, read as an agent PolyWright can
//! list, show and start by name; and removing one the user saved.
//!
//! Leviath answers a blueprint's stages, edges and inputs as typed fields
//! rather than as its manifest's text, so each is read back into the form
//! PolyWright writes graphs in ([`graph`]): enough to draw how it works and
//! check what a start names. The graph is never sent: an installed agent
//! starts by its name, exactly as installed, so PolyWright never changes
//! its models or providers.

use std::time::Duration;

use polywright_backend::{BackendError, BlueprintAgent};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::blueprints::MAX_BLUEPRINT_PAGES;
use crate::gql::{Client, backend_error, decode};

/// One page of every installed blueprint, read as an agent.
pub const AGENTS: &str = "query PolywrightInstalledAgents($after: Cursor) {
  blueprints(first: 100, after: $after) {
    cursor
    results {
      name digest version description entryStageName
      inputs { name required description type { __typename } }
      stages {
        name mode description availableTools maxIterations
        model { models { model } effort }
        transitions { targetName condition }
      }
    }
  }
}";

/// Remove an installed blueprint, pinned to the revision the user saw.
pub const DELETE_BLUEPRINT: &str =
    "mutation PolywrightDeleteBlueprint($request: DeleteBlueprintRequest!) {
  deleteBlueprint(request: $request) { deletedId }
}";

/// An installed blueprint as [`AGENTS`] reads it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Agent {
    /// Its name.
    pub name: String,
    /// Its revision's digest.
    pub digest: String,
    /// Its `[blueprint] version`.
    pub version: String,
    /// Its `[blueprint] description`.
    pub description: String,
    /// The stage it starts in, as written; `None` starts in the first.
    pub entry_stage_name: Option<String>,
    /// The inputs it declares.
    pub inputs: Vec<Input>,
    /// Its stages, in order.
    pub stages: Vec<Stage>,
}

/// One input a blueprint declares.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Input {
    /// Its name.
    pub name: String,
    /// Whether a start must give it.
    pub required: bool,
    /// What it is for.
    pub description: Option<String>,
    /// Its type, by the member of Leviath's `InputType` union.
    #[serde(rename = "type")]
    pub kind: Typename,
}

/// A union member, by its name.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Typename {
    /// Such as `TextInputTypeOutput`.
    #[serde(rename = "__typename")]
    pub typename: String,
}

/// One stage of a blueprint.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Stage {
    /// Its name.
    pub name: String,
    /// How it runs, such as `AUTONOMOUS`.
    pub mode: String,
    /// What it is for.
    pub description: Option<String>,
    /// The tools it is offered.
    pub available_tools: Vec<String>,
    /// Its turn cap.
    pub max_iterations: Option<u64>,
    /// The models it runs on.
    pub model: StageModel,
    /// Where it goes next.
    pub transitions: Vec<Transition>,
}

/// A stage's models.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct StageModel {
    /// Best first.
    pub models: Vec<Route>,
    /// How hard it thinks, when it says.
    pub effort: Option<String>,
}

/// One model a stage names.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Route {
    /// The model's id.
    pub model: String,
}

/// One way on from a stage.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Transition {
    /// The stage it leads to.
    pub target_name: String,
    /// When it is taken, such as `ALWAYS`.
    pub condition: String,
}

/// A page of them.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Page {
    /// Where the next page starts; `None` on the last.
    pub cursor: Option<String>,
    /// The blueprints.
    pub results: Vec<Agent>,
}

/// `{ blueprints }` from [`AGENTS`].
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct AgentsData {
    /// The page.
    pub blueprints: Page,
}

/// `{ deleteBlueprint }` from [`DELETE_BLUEPRINT`].
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeleteData {
    /// What was removed.
    pub delete_blueprint: Deleted,
}

/// The id a removal answers with.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Deleted {
    /// The removed blueprint's id.
    pub deleted_id: String,
}

/// An input's type in a word, such as `text` for `TextInputTypeOutput`.
fn type_word(typename: &str) -> String {
    typename
        .strip_suffix("InputTypeOutput")
        .unwrap_or(typename)
        .to_lowercase()
}

/// `agent`'s graph, in the form PolyWright writes graphs in.
pub fn graph(agent: &Agent) -> Value {
    let mut stages = Vec::new();
    let mut edges = Vec::new();
    for stage in &agent.stages {
        let mut model = Map::new();
        let models: Vec<Value> = stage
            .model
            .models
            .iter()
            .map(|m| json!({ "model": m.model }))
            .collect();
        model.insert("models".into(), json!(models));
        if let Some(effort) = &stage.model.effort {
            model.insert("effort".into(), json!(effort));
        }
        let mut written = Map::new();
        written.insert("name".into(), json!(stage.name));
        written.insert("mode".into(), json!(stage.mode.to_lowercase()));
        written.insert("model".into(), Value::Object(model));
        written.insert("tools".into(), json!(stage.available_tools));
        if let Some(description) = &stage.description {
            written.insert("description".into(), json!(description));
        }
        if let Some(turns) = stage.max_iterations {
            written.insert("max_iterations".into(), json!(turns));
        }
        stages.push(Value::Object(written));
        edges.extend(stage.transitions.iter().map(|edge| {
            json!({
                "from": stage.name,
                "to": edge.target_name,
                "when": edge.condition.to_lowercase(),
            })
        }));
    }
    let inputs: Vec<Value> = agent
        .inputs
        .iter()
        .map(|input| {
            json!({
                "name": input.name,
                "required": input.required,
                "description": input.description.clone().unwrap_or_default(),
                "type": { "kind": type_word(&input.kind.typename) },
            })
        })
        .collect();
    let mut graph = json!({
        "title": agent.name,
        "stages": stages,
        "edges": edges,
        "inputs": inputs,
    });
    if let Some(entry) = &agent.entry_stage_name {
        graph["entry"] = json!(entry);
    }
    graph
}

impl From<Agent> for BlueprintAgent {
    fn from(agent: Agent) -> Self {
        Self {
            graph: graph(&agent),
            name: agent.name,
            digest: agent.digest,
            version: agent.version,
            description: agent.description,
        }
    }
}

/// Every installed blueprint, page by page.
pub async fn list(client: &Client, timeout: Duration) -> Result<Vec<BlueprintAgent>, BackendError> {
    let mut found = Vec::new();
    let mut after: Option<String> = None;
    for _ in 0..MAX_BLUEPRINT_PAGES {
        let page: AgentsData = client
            .request(AGENTS, json!({ "after": after }), timeout)
            .await
            .and_then(decode)
            .map_err(backend_error)?;
        found.extend(page.blueprints.results.into_iter().map(Into::into));
        after = page.blueprints.cursor;
        if after.is_none() {
            break;
        }
    }
    Ok(found)
}

/// Remove `name`, at revision `digest`.
pub async fn delete(
    client: &Client,
    name: &str,
    digest: &str,
    timeout: Duration,
) -> Result<(), BackendError> {
    let variables = json!({ "request": { "blueprint": { "name": name, "digest": digest } } });
    let _: DeleteData = client
        .request(DELETE_BLUEPRINT, variables, timeout)
        .await
        .and_then(decode)
        .map_err(backend_error)?;
    Ok(())
}

#[cfg(test)]
#[path = "blueprint_agents_tests.rs"]
mod tests;
