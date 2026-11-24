//! Every blueprint installed in Leviath, read as an agent PolyWright can
//! list, show and start by name; and removing one the user saved.
//!
//! Leviath answers a blueprint's stages, edges and inputs as typed fields
//! rather than as its manifest's text, so each is read back into the form
//! PolyWright writes graphs in ([`graph`]): enough to draw how it works and
//! check what a start names. The graph is never sent: an installed agent
//! starts by its name, exactly as installed, so PolyWright never changes
//! its models or providers.
//!
//! What a blueprint asks for and hands back is read in full: each input's
//! type with its detail (a choice's options, the mime types a file input
//! accepts, what a path names, a list's item type, a record's fields),
//! the places its value goes, and the files each output declares. They are
//! written into the graph as Leviath's manifest writes them, where
//! [`polywright_core::graph_inputs`] reads them back typed. A type is read
//! four levels deep (the type, what it holds, what those hold, and a list's
//! item below that), which holds a list of records of lists; anything
//! nested deeper reads as its type's word alone.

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
      inputs {
        name required description
        binds { kind region template stage }
        type {
          ...PolywrightInputType
          ... on ListInputTypeOutput {
            item {
              ...PolywrightInputType
              ... on ListInputTypeOutput { item { ...PolywrightInputType } }
              ... on RecordInputTypeOutput {
                fields {
                  name required description
                  type {
                    ...PolywrightInputType
                    ... on ListInputTypeOutput { item { ...PolywrightInputType } }
                  }
                }
              }
            }
          }
          ... on RecordInputTypeOutput {
            fields {
              name required description
              type {
                ...PolywrightInputType
                ... on ListInputTypeOutput { item { ...PolywrightInputType } }
              }
            }
          }
        }
      }
      output { artifacts { name mimeType required description } }
      stages {
        name mode description availableTools maxIterations
        model { models { model } effort }
        transitions { targetName condition }
        output { artifacts { name mimeType required description } }
      }
    }
  }
}

fragment PolywrightInputType on InputType {
  __typename
  ... on ChoiceInputTypeOutput { options }
  ... on FileInputTypeOutput { accepts }
  ... on PathInputTypeOutput { names: kind mustExist }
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
    /// The shape of its answer, unless a stage narrows it; `None` from an
    /// answer without it, or a blueprint that declares none.
    #[serde(default)]
    pub output: Option<Output>,
    /// Its stages, in order.
    pub stages: Vec<Stage>,
}

/// The shape of an answer, as far as PolyWright reads it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Output {
    /// The files the answer is expected to carry.
    pub artifacts: Vec<DeclaredFile>,
}

/// One file an output declares.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeclaredFile {
    /// The name the run hands it back under.
    pub name: String,
    /// The mime type or pattern it must be.
    pub mime_type: String,
    /// Whether the output is incomplete without it.
    pub required: bool,
    /// What it should contain.
    pub description: Option<String>,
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
    /// Where its value goes; none from an answer without them, and none
    /// for a record's field, which is placed with its record.
    #[serde(default)]
    pub binds: Vec<Slot>,
}

/// A union member, by its name, with the detail its type carries.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Typename {
    /// Such as `TextInputTypeOutput`.
    #[serde(rename = "__typename")]
    pub typename: String,
    /// A choice's options, in order.
    #[serde(default)]
    pub options: Option<Vec<String>>,
    /// The mime types a file input accepts; empty accepts any.
    #[serde(default)]
    pub accepts: Option<Vec<String>>,
    /// What a path input must name: `FILE`, `DIR` or `ANY`.
    #[serde(default)]
    pub names: Option<String>,
    /// Whether a path input's path must exist when the run starts.
    #[serde(default)]
    pub must_exist: Option<bool>,
    /// The type of a list's every item, where the read went that deep.
    #[serde(default)]
    pub item: Option<Box<Typename>>,
    /// A record's fields, where the read went that deep.
    #[serde(default)]
    pub fields: Option<Vec<Input>>,
}

/// One place an input's value goes.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Slot {
    /// What the value sets, such as `REGION` or `STAGE_MODEL`.
    pub kind: String,
    /// The region a `REGION` slot fills.
    pub region: Option<String>,
    /// The text a `REGION` slot seeds, when it is not the value alone.
    pub template: Option<String>,
    /// The stage a stage slot sets.
    pub stage: Option<String>,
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
    /// The shape of its answer, over the blueprint's; `None` from an
    /// answer without it, or a stage that declares none.
    #[serde(default)]
    pub output: Option<Output>,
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

/// `kind` as a manifest writes a type: a table with its word under `kind`
/// and, for the types that carry some, their detail (`options`, `accepts`,
/// `names` and `must_exist`, `item`, `fields`).
fn written_type(kind: &Typename) -> Value {
    let mut written = Map::new();
    written.insert("kind".into(), json!(type_word(&kind.typename)));
    if let Some(options) = &kind.options {
        written.insert("options".into(), json!(options));
    }
    if let Some(accepts) = &kind.accepts {
        written.insert("accepts".into(), json!(accepts));
    }
    if let Some(names) = &kind.names {
        written.insert("names".into(), json!(names.to_lowercase()));
    }
    if let Some(must_exist) = kind.must_exist {
        written.insert("must_exist".into(), json!(must_exist));
    }
    if let Some(item) = &kind.item {
        written.insert("item".into(), written_type(item));
    }
    if let Some(fields) = &kind.fields {
        let fields: Vec<Value> = fields.iter().map(written_input).collect();
        written.insert("fields".into(), json!(fields));
    }
    Value::Object(written)
}

/// `slot` as a manifest writes a bind: a table naming the region (and its
/// template) or the stage setting it fills, or the bare word of a slot
/// that names neither, such as `output_format`.
fn written_bind(slot: &Slot) -> Value {
    let word = slot.kind.to_lowercase();
    match (&slot.region, &slot.stage) {
        (Some(region), _) => {
            let mut bind = Map::new();
            bind.insert("region".into(), json!(region));
            if let Some(template) = &slot.template {
                bind.insert("template".into(), json!(template));
            }
            Value::Object(bind)
        }
        (None, Some(stage)) => json!({ word: stage }),
        (None, None) => json!(word),
    }
}

/// `input` as a manifest declares it. Its `binds` are written only when
/// it has some.
fn written_input(input: &Input) -> Value {
    let mut written = json!({
        "name": input.name,
        "required": input.required,
        "description": input.description.clone().unwrap_or_default(),
        "type": written_type(&input.kind),
    });
    if !input.binds.is_empty() {
        let binds: Vec<Value> = input.binds.iter().map(written_bind).collect();
        written["binds"] = json!(binds);
    }
    written
}

/// `output` as a manifest writes it, the files it declares alone; `None`
/// when it declares none.
fn written_output(output: Option<&Output>) -> Option<Value> {
    let artifacts = &output?.artifacts;
    let files: Vec<Value> = artifacts
        .iter()
        .map(|file| {
            let mut written = json!({
                "name": file.name,
                "mime_type": file.mime_type,
                "required": file.required,
            });
            if let Some(description) = &file.description {
                written["description"] = json!(description);
            }
            written
        })
        .collect();
    (!files.is_empty()).then(|| json!({ "artifacts": files }))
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
        if let Some(output) = written_output(stage.output.as_ref()) {
            written.insert("output".into(), output);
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
    let inputs: Vec<Value> = agent.inputs.iter().map(written_input).collect();
    let mut graph = json!({
        "title": agent.name,
        "stages": stages,
        "edges": edges,
        "inputs": inputs,
    });
    if let Some(entry) = &agent.entry_stage_name {
        graph["entry"] = json!(entry);
    }
    if let Some(output) = written_output(agent.output.as_ref()) {
        graph["output"] = output;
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
