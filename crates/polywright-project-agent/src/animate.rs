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
//!   plan["plan (design's text model)"] -->|brief| key_pose["key_pose (image model)"]
//!   key_pose -->|key_pose| keep_key["keep_key: export key.png"]
//!   keep_key --> states["states: fan out, one worker a state"]
//!   states --> load_walk["load_walk: attach key.png + the frame before"]
//!   load_walk -->|reference| draw_walk["draw_walk (image): the next frame"]
//!   draw_walk -->|frames| keep_walk["keep_walk: export walk-n.png"]
//!   keep_walk -->|frames left| load_walk
//!   states --> report
//! ```
//!
//! Each worker goes round its loop once a frame: its load stage attaches
//! the key pose and the latest frame before the next one to `reference`
//! (`context_attach`, by key, so each round replaces the last) and writes
//! the next frame's brief; its image stage draws from those alone; its keep
//! stage exports the frame. Only the plan, the one open step, runs on the
//! design's text model; every other text step is defined in full by its
//! prompt and runs on Spark ([`step_model`]), sees no picture and none of
//! the task's context beyond what it needs, and starts its turn afresh, so
//! a frame costs two small steps and its picture, never a re-read of the
//! whole task. Gates allow a retry for each frame, and a stage
//! cut off at its limit moves on rather than failing the worker, so a short
//! state is reported, never lost. Redrawing one state or one frame keeps
//! the part's key pose, which PolyWright puts in the staging folder before
//! the run starts, with the frame before a frame redrawn alone
//! ([`AnimationJob::seeds`]). What lands is assembled in code
//! ([`crate::outputs`]): the frames cut to size, laid out as the part keeps
//! them, and the index.

use std::path::Path;

use polywright_backend::tools::DispatchArgs;
use polywright_core::files::write_atomic;
use polywright_core::item::{ItemKey, ItemRecord};
use polywright_core::kind::KindCatalog;
use polywright_core::kind::animation::files;
use polywright_core::kind::animation::job::{
    AnimationJob, KEY, KeyPose, PREVIOUS, STAGING, StatePlan,
};
use polywright_core::specialist::ProjectSpecialist;
use serde_json::{Value, json};

use crate::outputs::aimed;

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

/// The job for `args` on `specialist`, when the task makes an animated
/// part: the first animated slot in `catalog` of the kinds it fills
/// ([`aimed`] at `aim`, the item the dispatch named), planned against
/// `target`'s part there (that item's record) in the project at `root`;
/// its seeds are put in the task's copy at `copy`. A task aimed at a kind
/// with no animated slot has no job, whatever else its agent animates, and
/// so has one that fills a slot of its target (`args.slot`) that isn't
/// animated. A
/// seed that can't be written is left out: the worker then draws from the
/// key pose alone.
pub(crate) fn prepare(
    specialist: &ProjectSpecialist,
    args: &DispatchArgs,
    (catalog, aim, target): (&KindCatalog, Option<&ItemKey>, Option<&ItemRecord>),
    (root, copy): (&Path, &Path),
) -> Result<Option<AnimationJob>, String> {
    let fills = aimed(&specialist.produces, aim.map(|key| &key.kind));
    // A task that fills one slot of its target animates that slot or none.
    let only = args.slot.as_deref().filter(|_| aim.is_some());
    let found = fills.into_iter().find_map(|named| {
        named
            .slots(catalog)
            .into_iter()
            .filter(|slot| only.is_none_or(|only| only == slot.name))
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
    let animation = target.map(|record| files::read(root, record, &slot.name, spec));
    // A key pose its index names but whose file is gone is drawn anew.
    if job.key == KeyPose::Keep && animation.as_ref().is_none_or(|a| a.key.is_none()) {
        job.lost_key();
    }
    for (path, bytes) in animation.map(|a| job.seeds(&a)).unwrap_or_default() {
        let _ = write_atomic(&copy.join(path), &bytes);
    }
    Ok(Some(job))
}

/// A declared text stage's model. An animation graph cannot invent a model
/// choice the blueprint did not make.
fn text_model(design: &Value) -> Option<Value> {
    stages(design)
        .find(|stage| stage.get("output_routing").is_none() && stage.get("model").is_some())
        .map(|stage| stage["model"].clone())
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

/// The model a defined step runs on: Spark at low effort. Each of these
/// steps (save a picture, hand out the states, attach a frame's references
/// and copy its pose into the brief) is small and fully described by its
/// prompt, and the frame loop runs them once a frame, so they never run on
/// the design's planning model; only the plan, the one open step, does.
fn step_model() -> Value {
    json!({"models": [{"model": polywright_agents::MUSE_MODEL}],
           "allow_user_default": false, "effort": "low"})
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
    let text = text_model(design)?;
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
    let images = json!(["image/*"]);
    regions.extend([
        json!({"name": ANIMATION, "kind": "pinned", "budget": "3%", "volatility": "stable"}),
        json!({"name": "brief", "kind": "pinned", "budget": "3%", "volatility": "stable"}),
        json!({"name": "poses", "kind": "pinned", "budget": "3%", "volatility": "stable"}),
        json!({"name": "key_pose", "kind": {"kind": "sliding_window", "max_items": 1},
               "budget": "8%", "accepts": images}),
        // Filled by each worker's load stage (context_attach, by key), so
        // each frame sees the key pose and the latest frame before it.
        json!({"name": "reference", "kind": "pinned", "budget": "8%", "accepts": images}),
        json!({"name": "frames", "kind": {"kind": "sliding_window", "max_items": 1},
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
        "model": text,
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
            "model": step_model(),
            "hide": hidden(&regions, &["conversation"]),
            "reset": ["conversation"],
            "tools": ["context_list", "context_export"],
            "max_iterations": 6,
            "tool_routing": routing(),
            "system_prompt": format!(
                "You work for PolyWright. Find the newest picture in the `key_pose` region \
                 (context_list key_pose gives its name) and save it with context_export as \
                 {STAGING}/{KEY}, as it is. You are done when it is saved."
            ),
        }));
        edges.push(json!({"name": "keep", "from": "key_pose", "to": "keep_key",
            "hint": "The key pose is drawn",
            "gate": {"require_region_updated": "key_pose",
                     "message": "Draw the key pose from the brief."}}));
        edges.push(
            json!({"name": "fan_out", "from": "keep_key", "to": "states",
            "hint": "The key pose is saved"}),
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
            json!({"name": state.name, "stage": stage_name("load", &state.name),
                   "use_for": format!("Drawing the {} state's frames", state.name)})
        })
        .collect();
    stages.push(json!({
        "name": "states",
        "description": "Draw each state's frames, one worker a state",
        "model": step_model(),
        "hide": hidden(&regions, &[ANIMATION, "poses", "conversation"]),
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
    // What a frame is drawn from: the brief for it, the key pose and the
    // frame before it (`reference`), and the design's references.
    let mut sees = vec!["brief", "reference"];
    sees.extend(references.iter().map(String::as_str));
    for state in &job.states {
        let (load, draw, keep, done) = (
            stage_name("load", &state.name),
            stage_name("draw", &state.name),
            stage_name("keep", &state.name),
            stage_name("done", &state.name),
        );
        // Each frame goes round the loop once: the bound on every visit.
        let rounds = state.frames.len() + 1;
        let attempts = state.frames.len().max(3);
        let files = exports(state);
        stages.push(json!({
            "name": load,
            "description": format!("Load the key pose and the frame before the next {} frame", state.name),
            "model": step_model(),
            "hide": hidden(&regions, &["task", "conversation"]),
            "reset": ["conversation"],
            "allow_as_worker": true,
            "tools": ["list_dir", "context_attach", "context_write"],
            "max_iterations": 8,
            "max_revisits": rounds,
            "tool_routing": routing(),
            "system_prompt": format!(
                "You work for PolyWright, drawing the {name} state's frames one at a time. Its \
                 files, in order: {files}. The next frame is the first of them not in \
                 {STAGING} yet (list_dir {STAGING}). With context_attach, put \
                 {STAGING}/{KEY} in the `reference` region under the key \"key\", and the frame \
                 before the next one under the key \"previous\": the file before it in the \
                 list, or, for the first, {STAGING}/{PREVIOUS} when it exists. Then write to \
                 `brief` with context_write what to draw: the next frame's number and its pose \
                 from `task`, the same subject as the key pose, the same size and place on the \
                 same plain background, moved on from the previous frame. You are done when \
                 both are attached and the brief is written.",
                name = state.name
            ),
        }));
        stages.push(json!({
            "name": draw,
            "description": format!("Draw the next {} frame from the key pose and the frame before", state.name),
            "model": image,
            "max_iterations": 3,
            "max_revisits": rounds,
            "prompt_regions": ["brief"],
            "hide": hidden(&regions, &sees),
            "reset": ["conversation"],
            "output_routing": {"image/*": "frames"},
        }));
        stages.push(json!({
            "name": keep,
            "description": format!("Save the {} frame just drawn", state.name),
            "model": step_model(),
            "hide": hidden(&regions, &["conversation"]),
            "reset": ["conversation"],
            "tools": ["list_dir", "context_list", "context_export"],
            "max_iterations": 10,
            "max_revisits": rounds,
            "tool_routing": routing(),
            "system_prompt": format!(
                "You work for PolyWright. The {name} state's files, in order: {files}. Find the \
                 newest picture in the `frames` region (context_list frames gives its name) and \
                 save it with context_export as the first of those files not in {STAGING} yet \
                 (list_dir {STAGING}). While files of the list are still missing, take the edge \
                 back to draw the next one; when every one is saved, or a frame can't be \
                 drawn, take the edge to finish.",
                name = state.name
            ),
        }));
        stages.push(json!({
            "name": done,
            "description": format!("Say which {} frames were saved", state.name),
            "model": step_model(),
            "hide": hidden(&regions, &["conversation"]),
            "reset": ["conversation"],
            "mode": "output",
            "tools": ["list_dir", "submit_output"],
            "max_iterations": 4,
            "allow_complete": true,
            "require_output": true,
            "tool_routing": routing(),
            "output": {"format": "markdown", "instructions": "One line: the files saved, and any missing."},
            "system_prompt": format!(
                "You work for PolyWright. Of the {name} state's files ({files}), say which are \
                 in {STAGING} (list_dir {STAGING}) and which are missing, in one line, with \
                 submit_output.",
                name = state.name
            ),
        }));
        // However the loop ends, the worker says what it saved.
        edges.push(
            json!({"name": format!("{done}_now"), "from": keep, "to": done,
                          "hint": "Every frame is saved, or one can't be drawn"}),
        );
        for from in [&load, &draw, &keep] {
            edges.push(
                json!({"name": format!("{from}_stranded"), "from": from, "to": done,
                              "when": "dead_end"}),
            );
        }
        edges.push(
            json!({"name": format!("{draw}_next"), "from": load, "to": draw,
            "hint": "The key pose and the frame before are loaded",
            "gate": {"require_region_entries": {"region": "reference", "at_least": 1},
                     "message": format!("Attach {STAGING}/{KEY} to reference first."),
                     "max_attempts": 3}}),
        );
        // A load cut off at its limit still draws, from the brief alone.
        edges.push(
            json!({"name": format!("{draw}_anyway"), "from": load, "to": draw,
                          "when": "max_iterations"}),
        );
        edges.push(json!({"name": keep, "from": draw, "to": keep,
            "hint": "The frame is drawn",
            "gate": {"require_region_updated": "frames",
                     "message": "Draw the frame the brief describes.",
                     "max_attempts": attempts}}));
        // A frame the model won't draw is reported, never a failed worker.
        edges.push(
            json!({"name": format!("{keep}_short"), "from": draw, "to": keep,
                          "when": "max_iterations"}),
        );
        edges.push(
            json!({"name": format!("{load}_again"), "from": keep, "to": load,
                          "hint": "Frames of the state are still to draw"}),
        );
    }
    stages.push(json!({
        "name": "report",
        "description": "Report the frames drawn",
        "model": step_model(),
        "hide": hidden(&regions, &["worker_results", "conversation"]),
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
            "context_export": "allow", "context_attach": "allow", "context_list": "allow",
            "write_file": "deny", "edit_file": "deny",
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
