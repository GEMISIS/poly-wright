//! What the graphs PolyWright builds for a drawing job share: an animated
//! part's frames ([`crate::animate`]) and a part's still pieces
//! ([`crate::pieces`]). Each is built from the agent's own design, which
//! it keeps the inputs, the references (the regions that take pictures)
//! and the models of, and replaces the rest of with small, well-defined
//! steps of its own.

use polywright_core::capability::roles::{self, Role};
use polywright_core::task::ItemPlan;
use serde_json::{Value, json};

/// The graph a task on `plan` runs instead of the agent's `design`, when
/// it draws a job: an animated part's frames, whose poses may be the
/// plan's to work out ([`crate::animate::graph`]), or a part's still
/// pieces, a file a piece, with none of the design's picture stages
/// ([`crate::pieces::graph`]). `None` when it draws none, or the design
/// can't be built from, or is a hooked-up agent's blueprint, which runs
/// as it is installed: a set block hands its job to workers of its own
/// ([`crate::run::sets`]).
pub(crate) fn for_plan(design: &Value, plan: Option<&ItemPlan>) -> Option<Value> {
    let plan = plan.filter(|_| design.get(crate::run::HOOKED_KEY).is_none())?;
    let frames = plan.animation.as_ref();
    let pieces = plan.pieces.as_ref();
    frames
        .and_then(|job| crate::animate::graph(design, job))
        .or_else(|| pieces.and_then(|job| crate::pieces::graph(design, job)))
}

/// A declared text stage's model. A job's graph cannot invent a model
/// choice the blueprint did not make.
pub(crate) fn text_model(design: &Value) -> Option<Value> {
    stages(design)
        .find(|stage| stage.get("output_routing").is_none() && stage.get("model").is_some())
        .map(|stage| stage["model"].clone())
}

/// The model the design draws pictures on: its stage that routes them.
pub(crate) fn image_model(design: &Value) -> Option<Value> {
    stages(design)
        .find(|stage| {
            stage["output_routing"]
                .as_object()
                .is_some_and(|routes| routes.keys().any(|mime| mime.starts_with("image/")))
        })
        .map(|stage| stage["model"].clone())
}

fn stages(design: &Value) -> impl Iterator<Item = &Value> {
    design["stages"].as_array().into_iter().flatten()
}

/// Every region but those `keep` names: what a stage that sees only those
/// hides.
pub(crate) fn hidden(regions: &[Value], keep: &[&str]) -> Vec<String> {
    regions
        .iter()
        .filter_map(|region| region["name"].as_str())
        .filter(|name| !keep.contains(name))
        .map(str::to_owned)
        .collect()
}

/// The model a defined step runs on: the defined role's list at low effort.
/// A job's steps (save a picture, hand out the work, say what was saved) are
/// small and fully described by their prompts, and run once a frame or a
/// piece, so they never run on the planning model; only the plan, the one
/// open step, does ([`plan_model`]).
pub(crate) fn step_model() -> Value {
    json!({"models": roles::table().entries(Role::Defined),
           "allow_user_default": false, "effort": "low"})
}

/// The model the plan step runs on: the design's text model as declared (a
/// project specialist's own choice, or the user's), and only when it lists
/// no models the open role's list, with the rest of what it declares (its
/// effort) kept.
pub(crate) fn plan_model(text: Value) -> Value {
    let declared = text["models"]
        .as_array()
        .is_some_and(|list| !list.is_empty());
    let mut model = text;
    if !declared {
        model["models"] = Value::Array(roles::table().entries(Role::Open));
    }
    model
}

/// The routing every stage that calls tools has.
pub(crate) fn routing() -> Value {
    json!({"default_region": "conversation", "keep_results": true, "tool_regions": {}})
}

/// What a job's graph allows: reading, and the context tools that attach
/// and save pictures; never writing a file or running a command.
pub(crate) fn permissions() -> Value {
    json!({
        "read_file": "allow", "read_files": "allow", "list_dir": "allow",
        "context_export": "allow", "context_attach": "allow", "context_list": "allow",
        "write_file": "deny", "edit_file": "deny",
        "shell": "deny", "bash": "deny", "install_self_tool": "deny",
        "install_global_tool": "deny",
    })
}

/// What a job's graph keeps of the agent's design.
pub(crate) struct Kept {
    /// The design's inputs, less the job's own, then the job's input.
    pub(crate) inputs: Vec<Value>,
    /// The regions its inputs bind and those that take pictures (its
    /// references, such as a character's sheet), less any of `own`.
    pub(crate) regions: Vec<Value>,
    /// The names of the references.
    pub(crate) references: Vec<String>,
}

/// What a job's graph keeps of `design`, with its own input `input` (a
/// name and what it says) bound to a region of that name, and none of
/// the regions `own` names, which the job's graph adds itself.
pub(crate) fn kept(design: &Value, (input, says): (&str, &str), own: &[&str]) -> Kept {
    let mut inputs: Vec<Value> = design["inputs"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|declared| declared["name"] != input)
        .cloned()
        .collect();
    let bound: Vec<String> = inputs
        .iter()
        .filter_map(|declared| declared["name"].as_str().map(str::to_owned))
        .collect();
    inputs.push(json!({
        "name": input,
        "type": {"kind": "text", "multiline": true},
        "description": says,
        "binds": [{"region": input}],
    }));
    let design_regions = design["layout"]["regions"].as_array().into_iter().flatten();
    // The design's inputs and the regions that take pictures stay; the
    // rest is the design's own working space, which the job replaces.
    let regions: Vec<Value> = design_regions
        .filter(|region| {
            let name = region["name"].as_str().unwrap_or_default();
            !own.contains(&name)
                && (bound.iter().any(|input| input == name) || region.get("accepts").is_some())
        })
        .cloned()
        .collect();
    let references = regions
        .iter()
        .filter(|region| region.get("accepts").is_some())
        .filter_map(|region| region["name"].as_str().map(str::to_owned))
        .collect();
    Kept {
        inputs,
        regions,
        references,
    }
}
