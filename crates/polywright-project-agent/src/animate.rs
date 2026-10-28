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
//!   states --> load_walk_1["load_walk_1: attach key.png"]
//!   load_walk_1 -->|reference| draw_walk_1["draw_walk_1 (image)"]
//!   draw_walk_1 -->|frames| keep_walk_1["keep_walk_1: export walk-1.png"]
//!   draw_walk_1 -.->|not drawn| load_walk_2
//!   keep_walk_1 --> load_walk_2["load_walk_2: attach key.png + walk-1.png"]
//!   load_walk_2 --> more["... each frame in turn"]
//!   more --> done_walk["done_walk: say what was saved"]
//!   states --> report
//! ```
//!
//! Each frame has its own three steps, one after another, so the run goes
//! through every planned frame in order and no model chooses whether to
//! go round again ([`frame_steps`]): its load step attaches the key pose
//! and the newest frame before it to `reference` (`context_attach`, by
//! key, so each frame replaces the last) and writes the frame's brief; its
//! image step draws from those alone, into a `frames` region emptied as it
//! starts; its keep step exports that picture as the frame's file. A frame
//! the image step doesn't draw skips its keep step, so an old picture is
//! never saved as a new frame. Only the plan, the one open step, runs on
//! the design's text model; every other text step is defined in full by
//! its prompt and runs on Spark ([`step_model`]), sees no picture and none
//! of the task's context beyond what it needs, gets none of the store's
//! tools ([`OWN_TOOLS`]), and starts its turn afresh, so a frame costs two
//! small steps and its picture, never a re-read of the whole task. Gates
//! allow a retry for each frame, and a step cut off at its limit, or
//! failed, moves on to the next frame rather than failing the worker, so a
//! short state is reported, never lost. Redrawing one state or one frame keeps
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

use crate::context_mcp::OWN_TOOLS;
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

/// The stage `lead` of the `at`th frame `state` draws, such as
/// `draw_walk_2`: each frame has its own.
fn frame_stage(lead: &str, state: &StatePlan, at: usize) -> String {
    format!("{}_{}", stage_name(lead, &state.name), state.frames[at])
}

/// The steps a state's worker runs and the edges between them: for each
/// frame in turn its load, draw and keep, then the state's done, which
/// says what was saved. Each step has the one way on to the next, so the
/// run goes through every planned frame in order, with no model choosing
/// whether to go round again (live run 6's keep step was asked to "take
/// the edge back", searched for it, ran out of turns, and its worker
/// stopped with half its frames). A frame that isn't drawn moves on to the
/// next; its keep step, which would save the last picture again, is
/// skipped. `previous` says whether PolyWright staged the frame before
/// the state's first ([`PREVIOUS`]); the draw step runs on `image`, shown
/// what `sees` leaves, and the load and keep steps are shown what `load`
/// and `quiet` leave.
fn frame_steps(
    state: &StatePlan,
    previous: bool,
    (image, sees, load): (&Value, Vec<String>, Vec<String>),
    quiet: &[String],
) -> (Vec<Value>, Vec<Value>) {
    let (mut stages, mut edges) = (Vec::new(), Vec::new());
    let name = &state.name;
    let done = stage_name("done", name);
    let files = exports(state);
    for (at, n) in state.frames.iter().enumerate() {
        let (loads, draw, keep) = (
            frame_stage("load", state, at),
            frame_stage("draw", state, at),
            frame_stage("keep", state, at),
        );
        let next = match at + 1 < state.frames.len() {
            true => frame_stage("load", state, at + 1),
            false => done.clone(),
        };
        let file = AnimationJob::staged(name, *n);
        // The frame before: the newest earlier one saved.
        let mut before: Vec<String> = state.frames[..at]
            .iter()
            .rev()
            .map(|n| AnimationJob::staged(name, *n))
            .collect();
        if previous {
            before.push(format!("{STAGING}/{PREVIOUS}"));
        }
        let previous_step = match before.is_empty() {
            true => "It is the state's first frame: attach the key pose alone.".to_owned(),
            false => format!(
                "Under the key \"previous\", attach the frame before it: the first of {} that \
                 is in {STAGING} (list_dir {STAGING}), or none when none is.",
                before.join(", ")
            ),
        };
        stages.push(json!({
            "name": loads,
            "description": format!("Load the key pose and the frame before {name} frame {n}"),
            "model": step_model(),
            "hide": load,
            "reset": ["conversation"],
            "allow_as_worker": at == 0,
            "tools": ["list_dir", "context_attach", "context_write"],
            OWN_TOOLS: true,
            "max_iterations": 8,
            "tool_routing": routing(),
            "system_prompt": format!(
                "You work for PolyWright, drawing frame {n} of the {name} state, saved as \
                 {file}. With context_attach, put {STAGING}/{KEY} in the `reference` region \
                 under the key \"key\". {previous_step} Then write to `brief` with \
                 context_write what to draw: frame {n} and its pose from `task`, the same \
                 subject as the key pose, the same size and place on the same plain \
                 background, moved on from the frame before. You are done when they are \
                 attached and the brief is written."
            ),
        }));
        stages.push(json!({
            "name": draw,
            "description": format!("Draw {name} frame {n} from the key pose and the frame before"),
            "model": image,
            "max_iterations": 3,
            "prompt_regions": ["brief"],
            "hide": sees,
            // Emptied as it starts, so whatever is in `frames` after was
            // drawn for this frame, never the last frame's picture.
            "reset": ["conversation", "frames"],
            "output_routing": {"image/*": "frames"},
        }));
        stages.push(json!({
            "name": keep,
            "description": format!("Save {name} frame {n}"),
            "model": step_model(),
            "hide": quiet,
            "reset": ["conversation"],
            "tools": ["context_list", "context_export"],
            OWN_TOOLS: true,
            "max_iterations": 4,
            "tool_routing": routing(),
            "system_prompt": format!(
                "You work for PolyWright. Find the picture in the `frames` region \
                 (context_list frames gives its name) and save it with context_export as \
                 {file}, as it is. When `frames` holds no picture, save nothing. You are done \
                 when it is saved, or there is none to save."
            ),
        }));
        edges.extend([
            json!({"name": format!("{loads}_draw"), "from": loads, "to": draw,
                   "gate": {"require_region_entries": {"region": "reference", "at_least": 1},
                            "message": format!("Attach {STAGING}/{KEY} to reference first."),
                            "max_attempts": 3}}),
            // A load cut off at its limit still draws, from the brief alone.
            json!({"name": format!("{loads}_anyway"), "from": loads, "to": draw,
                   "when": "max_iterations"}),
            // A retry for the frame before the gate gives up.
            json!({"name": format!("{draw}_keep"), "from": draw, "to": keep,
                   "gate": {"require_region_updated": "frames",
                            "message": "Draw the frame the brief describes.",
                            "max_attempts": 3}}),
            // A frame the model won't draw is skipped, never saved from an
            // old picture, and the next frame still gets its turn.
            json!({"name": format!("{draw}_skip"), "from": draw, "to": next,
                   "when": "max_iterations"}),
            json!({"name": format!("{keep}_next"), "from": keep, "to": next}),
        ]);
        for from in [&loads, &draw, &keep] {
            edges.extend([
                json!({"name": format!("{from}_error"), "from": from, "to": next,
                       "when": "error"}),
                json!({"name": format!("{from}_stranded"), "from": from, "to": done,
                       "when": "dead_end"}),
            ]);
        }
    }
    stages.push(json!({
        "name": done,
        "description": format!("Say which {name} frames were saved"),
        "model": step_model(),
        "hide": quiet,
        "reset": ["conversation"],
        "mode": "output",
        "tools": ["list_dir", "submit_output"],
        OWN_TOOLS: true,
        "max_iterations": 4,
        "allow_complete": true,
        "require_output": true,
        "tool_routing": routing(),
        "output": {"format": "markdown", "instructions": "One line: the files saved, and any missing."},
        "system_prompt": format!(
            "You work for PolyWright. Of the {name} state's files ({files}), say which are \
             in {STAGING} (list_dir {STAGING}) and which are missing, in one line, with \
             submit_output."
        ),
    }));
    (stages, edges)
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
            OWN_TOOLS: true,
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
            json!({"name": state.name, "stage": frame_stage("load", state, 0),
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
    // The frame before a frame redrawn alone is staged for the first state
    // drawn in part ([`AnimationJob::seeds`]).
    let seeded = job.states.iter().position(|state| !state.whole());
    for (at, state) in job.states.iter().enumerate() {
        let drawn_from = (
            &image,
            hidden(&regions, &sees),
            hidden(&regions, &["task", "conversation"]),
        );
        let quiet = hidden(&regions, &["conversation"]);
        let (more, joins) = frame_steps(state, seeded == Some(at), drawn_from, &quiet);
        stages.extend(more);
        edges.extend(joins);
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
