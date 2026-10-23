//! Animated parts: how an agent that makes one draws its frames.
//!
//! When a dispatch's agent produces a kind whose slot is animated, the
//! task gets an [`AnimationJob`] on its plan, worked out in code
//! ([`AnimationJob::plan`]): the key pose, each state's frames and their
//! poses, at the dispatch's budget. Its run follows a graph built here
//! from the agent's own design ([`graph`]), small well-defined steps
//! each, fanned out a state at a time:
//!
//! ```mermaid
//! flowchart LR
//!   plan["plan (Spark; Wonder when poses are open)"] -->|brief| key_pose["key_pose (image)"]
//!   key_pose -->|key_pose| keep_key["keep_key: export key.png"]
//!   keep_key --> states["states: fan out, one worker a state"]
//!   states --> draw_walk["draw_walk (image): key pose + frame before"]
//!   draw_walk -->|n frames| keep_walk["keep_walk: export walk-n.png"]
//!   states --> report
//! ```
//!
//! Each worker's image stage sees the key pose (seeded from the staging
//! folder) and every frame it drew so far, so each frame is drawn from the
//! key pose and the frame before it; a gate asks again until the state has
//! its frames. Redrawing one state or one frame keeps the part's key pose,
//! which PolyWright puts in the staging folder before the run starts, with
//! the frame before a frame redrawn alone ([`AnimationJob::seeds`]). What
//! lands is assembled in code ([`crate::outputs`]): the frames cut to size,
//! laid out as the part keeps them, and the index.

use std::path::Path;

use polywright_backend::tools::DispatchArgs;
use polywright_core::files::write_atomic;
use polywright_core::item::ItemRecord;
use polywright_core::kind::KindCatalog;
use polywright_core::kind::animation::files;
use polywright_core::kind::animation::job::{AnimationJob, KeyPose, PREVIOUS, STAGING, StatePlan};
use polywright_core::specialist::ProjectSpecialist;
use serde_json::{Value, json};

use crate::specialists::MUSE;

/// The input the job is described in.
pub(crate) const ANIMATION: &str = "animation";

/// The regions the graph adds, beside the design's inputs and references.
const OWN_REGIONS: [&str; 8] = [
    ANIMATION,
    "brief",
    "poses",
    "key_pose",
    "reference",
    "frames",
    "worker_results",
    "conversation",
];

/// The job for `args` on `specialist`, when the agent makes an animated
/// part: the produced kind's first animated slot in `catalog`, planned
/// against `target`'s part there (the item its output fills) in the
/// project at `root`; its seeds are put in the task's copy at `copy`. A
/// seed that can't be written is left out: the worker then draws from the
/// key pose alone.
pub(crate) fn prepare(
    specialist: &ProjectSpecialist,
    args: &DispatchArgs,
    (catalog, target): (&KindCatalog, Option<&ItemRecord>),
    (root, copy): (&Path, &Path),
) -> Result<Option<AnimationJob>, String> {
    let found = specialist.produces.iter().find_map(|named| {
        named
            .slots(catalog)
            .into_iter()
            .find_map(|slot| slot.animation.as_ref().map(|spec| (named, slot, spec)))
    });
    let Some((named, slot, spec)) = found else {
        return Ok(None);
    };
    // The target's part, when the target is of the animated kind.
    let target = target.filter(|record| record.kind == named.kind);
    let index = target
        .and_then(|record| files::load_index(root, record, &slot.name))
        .map(|(_, index)| index);
    let ask = args.animation.clone().unwrap_or_default();
    let mut job = AnimationJob::plan((&named.kind, &slot.name), spec, &ask, index.as_ref())?;
    job.rules = slot
        .image
        .as_ref()
        .map(|image| image.describe())
        .unwrap_or_default();
    if let Some(record) = target {
        let animation = files::read(root, record, &slot.name, spec);
        for (path, bytes) in job.seeds(&animation) {
            let _ = write_atomic(&copy.join(path), &bytes);
        }
    }
    Ok(Some(job))
}

/// A Spark stage's model: the design's own for its text stages, else
/// Muse Spark.
fn text_model(design: &Value) -> Value {
    stages(design)
        .find(|stage| stage.get("output_routing").is_none() && stage.get("model").is_some())
        .map_or_else(
            || json!({"models": [{"model": MUSE}], "allow_user_default": false}),
            |stage| stage["model"].clone(),
        )
}

/// The model the design draws pictures on: its stage that routes them.
fn image_model(design: &Value) -> Option<Value> {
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

/// A stage name for `state`.
fn stage_name(lead: &str, state: &str) -> String {
    format!("{lead}_{}", state.replace('-', "_"))
}

/// Every region but the brief, the references and the images a stage
/// draws from: what an image stage must not see.
fn hidden(regions: &[Value], keep: &[&str]) -> Vec<String> {
    regions
        .iter()
        .filter_map(|region| region["name"].as_str())
        .filter(|name| !keep.contains(name))
        .map(str::to_owned)
        .collect()
}

/// The routing every stage that calls tools has.
fn routing() -> Value {
    json!({"default_region": "conversation", "keep_results": true, "tool_regions": {}})
}

/// The frames a state's worker exports, in words.
fn exports(state: &StatePlan) -> String {
    let names: Vec<String> = state
        .frames
        .iter()
        .map(|n| AnimationJob::staged(&state.name, *n))
        .collect();
    names.join(", ")
}

/// The graph `job`'s run follows, from the agent's `design`: its inputs,
/// its references (the regions that take pictures) and its models, in the
/// shape the module docs draw. `None` when the design draws no pictures.
pub(crate) fn graph(design: &Value, job: &AnimationJob) -> Option<Value> {
    let image = image_model(design)?;
    let spark = text_model(design);
    let mut inputs: Vec<Value> = design["inputs"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|input| input["name"] != ANIMATION)
        .cloned()
        .collect();
    let bound: Vec<String> = inputs
        .iter()
        .filter_map(|input| input["name"].as_str().map(str::to_owned))
        .collect();
    inputs.push(json!({
        "name": ANIMATION,
        "type": {"kind": "text", "multiline": true},
        "description": "What to draw: the frame size, the key pose, each state's frames \
                        and their poses, and the files they are saved as.",
        "binds": [{"region": ANIMATION}],
    }));
    let design_regions = design["layout"]["regions"].as_array().into_iter().flatten();
    // The design's inputs and the regions that take pictures (its
    // references, such as a character's sheet) stay; the rest is the
    // design's own working space, which this graph replaces.
    let mut regions: Vec<Value> = design_regions
        .filter(|region| {
            let name = region["name"].as_str().unwrap_or_default();
            !OWN_REGIONS.contains(&name)
                && (bound.iter().any(|input| input == name) || region.get("accepts").is_some())
        })
        .cloned()
        .collect();
    let references: Vec<String> = regions
        .iter()
        .filter(|region| region.get("accepts").is_some())
        .filter_map(|region| region["name"].as_str().map(str::to_owned))
        .collect();
    let most = job.states.iter().map(|s| s.frames.len()).max().unwrap_or(1);
    let images = json!(["image/*"]);
    regions.extend([
        json!({"name": ANIMATION, "kind": "pinned", "budget": "3%", "volatility": "stable"}),
        json!({"name": "brief", "kind": "pinned", "budget": "3%", "volatility": "stable"}),
        json!({"name": "poses", "kind": "pinned", "budget": "3%", "volatility": "stable"}),
        json!({"name": "key_pose", "kind": {"kind": "sliding_window", "max_items": 1},
               "budget": "8%", "accepts": images}),
        json!({"name": "reference", "kind": "pinned", "budget": "8%", "accepts": images,
               "seed": {"files": [format!("{STAGING}/key.png"), format!("{STAGING}/{PREVIOUS}")]}}),
        json!({"name": "frames", "kind": {"kind": "sliding_window", "max_items": most},
               "budget": "15%", "accepts": images}),
        json!({"name": "worker_results", "kind": "pinned", "budget": "4%"}),
        json!({"name": "conversation", "kind": {"kind": "sliding_window", "max_items": 20},
               "budget": "6%"}),
    ]);
    let mut keep_key: Vec<&str> = vec!["brief"];
    keep_key.extend(references.iter().map(String::as_str));
    let draws = job.key == KeyPose::Draw;
    let after_plan = match draws {
        true => "key_pose",
        false => "states",
    };
    let mut stages = vec![json!({
        "name": "plan",
        "description": "Plan the key pose and every frame's pose",
        "clarity": "by_task",
        "model": spark,
        "tools": ["read_file", "read_files", "list_dir", "context_write"],
        "max_iterations": 12,
        "max_revisits": 2,
        "tool_routing": routing(),
        "system_prompt": "You work for PolyWright, planning an animated part's frames. \
            `animation` says what to draw: the frame size, the key pose, each state's \
            frames, their poses and the files they are saved as. `task` and `items` say \
            what the subject is, and the regions of pictures show how it must look. Write \
            to `brief` with context_write the prompt for the key pose: the subject whole, \
            centered, in a neutral pose, on a plain flat background, in the project's \
            style, naming what must stay the same in every frame (shape, colors, size). \
            For each state whose frames `animation` gives no pose, decide the poses through \
            its motion and write them to `poses`, one line per frame. Never ask the user. \
            You are done when `brief` is written.",
    })];
    let mut edges = vec![
        json!({"name": "draw", "from": "plan", "to": after_plan,
               "hint": "The brief and the poses are written",
               "gate": {"require_region_updated": "brief",
                        "message": "Write the brief (context_write to brief) first."}}),
        // A plan cut off at its limit still hands on the brief PolyWright
        // seeded in `animation`.
        json!({"name": "draw_anyway", "from": "plan", "to": after_plan,
               "when": "max_iterations"}),
    ];
    if draws {
        stages.push(json!({
            "name": "key_pose",
            "description": "Draw the key pose every frame keeps to",
            "clarity": "defined",
            "model": image,
            "max_iterations": 3,
            "prompt_regions": ["brief"],
            "hide": hidden(&regions, &keep_key),
            "reset": ["conversation"],
            "output_routing": {"image/*": "key_pose"},
        }));
        stages.push(json!({
            "name": "keep_key",
            "description": "Save the key pose for the frames",
            "clarity": "defined",
            "model": spark,
            "tools": ["context_export"],
            "max_iterations": 4,
            "tool_routing": routing(),
            "system_prompt": format!(
                "You work for PolyWright. Export the newest picture in the `key_pose` region \
                 to {STAGING}/key.png with context_export, as it is. You are done when it is \
                 saved."
            ),
        }));
        edges.push(json!({"name": "keep", "from": "key_pose", "to": "keep_key",
            "hint": "The key pose is drawn",
            "gate": {"require_region_updated": "key_pose",
                     "message": "Draw the key pose from the brief."}}));
        edges.push(
            json!({"name": "fan_out", "from": "keep_key", "to": "states",
            "hint": "The key pose is saved",
            "gate": {"require_modifications": true, "tools": ["context_export"],
                     "message": format!("Export the key pose to {STAGING}/key.png.")}}),
        );
        edges.push(
            json!({"name": "report_error", "from": "key_pose", "to": "report",
                          "when": "error"}),
        );
    }
    let workers: Vec<Value> = job
        .states
        .iter()
        .map(|state| {
            json!({"name": state.name, "stage": stage_name("draw", &state.name),
                   "use_for": format!("Drawing the {} state's frames", state.name)})
        })
        .collect();
    stages.push(json!({
        "name": "states",
        "description": "Draw each state's frames, one worker a state",
        "clarity": "defined",
        "model": spark,
        "mode": {"fan_out": {
            "stage": "states",
            "workers_available": workers,
            "split_prompt": "Call fan_out once, with one item per state in `animation`: its \
                id and worker the state's name, and its inputs {\"task\": \"<the state's \
                lines from animation, and its poses from poses: each frame's pose and the file \
                it is saved as>\"}.",
            "merge_stage": "report",
            "results_region": "worker_results",
            "max_items": job.states.len(),
            "on_worker_failure": "continue",
        }},
        "tool_routing": routing(),
        "system_prompt": "You work for PolyWright, handing each state of an animation to \
            the worker that draws it.",
    }));
    edges.push(json!({"name": "merge", "from": "states", "to": "report",
                      "hint": "Every state is drawn"}));
    let keep_frames = ["task", "reference", "frames"];
    for state in &job.states {
        let draw = stage_name("draw", &state.name);
        let keep = stage_name("keep", &state.name);
        stages.push(json!({
            "name": draw,
            "description": format!("Draw the {} frames, each from the key pose and the frame before", state.name),
            "clarity": "defined",
            "model": image,
            "allow_as_worker": true,
            "max_iterations": state.frames.len() + 2,
            "prompt_regions": ["task"],
            "hide": hidden(&regions, &keep_frames),
            "output_routing": {"image/*": "frames"},
        }));
        stages.push(json!({
            "name": keep,
            "description": format!("Save the {} frames", state.name),
            "clarity": "defined",
            "model": spark,
            "mode": "output",
            "tools": ["context_export", "submit_output"],
            "max_iterations": state.frames.len() + 3,
            "allow_complete": true,
            "require_output": true,
            "tool_routing": routing(),
            "output": {"format": "markdown", "instructions": "One line: the files saved."},
            "system_prompt": format!(
                "You work for PolyWright. Export each picture in `frames`, oldest first, with \
                 context_export, as {}. Then submit one line naming the files.",
                exports(state)
            ),
        }));
        edges.push(json!({"name": keep, "from": draw, "to": keep,
            "hint": "Every frame of the state is drawn",
            "gate": {"require_region_entries": {"region": "frames", "at_least": state.frames.len()},
                     "message": "Draw the next frame, after those already drawn: from the key \
                                 pose and the frame before it, its pose as the task says."}}));
    }
    stages.push(json!({
        "name": "report",
        "description": "Report the frames drawn",
        "clarity": "defined",
        "model": spark,
        "mode": "output",
        "tools": ["submit_output"],
        "max_iterations": 4,
        "allow_complete": true,
        "require_output": true,
        "output": {"format": "markdown", "instructions": "At most about 150 words: the key \
            pose, each state's frames saved, and any state that failed and why."},
        "system_prompt": "You work for PolyWright. Report from `worker_results` which frames \
            each state's worker saved, and any that failed. Call submit_output once.",
    }));
    edges.push(json!({"name": "report_error", "from": "plan", "to": "report", "when": "error"}));
    Some(json!({
        "title": design["title"],
        "description": design["description"],
        "entry": "plan",
        "tool_permissions": {
            "read_file": "allow", "read_files": "allow", "list_dir": "allow",
            "context_export": "allow", "write_file": "deny", "edit_file": "deny",
            "shell": "deny", "bash": "deny", "install_self_tool": "deny",
            "install_global_tool": "deny",
        },
        "inputs": inputs,
        "layout": {"total_budget_tokens": 0, "regions": regions},
        "stages": stages,
        "edges": edges,
    }))
}

#[cfg(test)]
mod tests;
