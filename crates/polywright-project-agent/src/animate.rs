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
//!   plan["plan (open role)"] -->|brief| key_pose["key_pose (image model)"]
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
//! the open role's models ([`plan_model`]); every other text step is defined in full by
//! its prompt and runs on the defined role's models ([`step_model`]), sees no picture and none
//! of the task's context beyond what it needs, gets none of the store's
//! tools ([`OWN_TOOLS`]), and starts its turn afresh, so a frame costs two
//! small steps and its picture, never a re-read of the whole task. Gates
//! allow a retry for each frame, and a step cut off at its limit, or
//! failed, moves on to the next frame rather than failing the worker, so a
//! short state is reported, never lost. Redrawing one state or one frame keeps
//! the part's key pose, which PolyWright puts in the staging folder before
//! the run starts, with the frame before a frame redrawn alone
//! ([`AnimationJob::seeds`]). Each picture PolyWright stages is a copy
//! enlarged by a whole factor of its own to about a model's size, each pixel a
//! square, and the load step that attaches it has the brief say so
//! ([`enlarged_line`]): a picture model reads next to nothing from a
//! picture a few dozen pixels across. What lands is assembled in code
//! ([`crate::outputs`]): the frames cut to size, laid out as the part keeps
//! them, and the index.
//!
//! A change of what the part has ([`AnimationJob::change`]) plans nothing:
//! its first step attaches the key pose the part has and writes how to
//! redraw it with the change, and each frame's load step attaches the
//! frame the part has in its place, with the new key pose, so each frame
//! keeps its pose and takes the change ([`change`]).

use std::collections::BTreeMap;
use std::fmt::Write as _;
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
use crate::job_graph::{
    Kept, hidden, image_model, kept, permissions, plan_model, routing, step_model, text_model,
};

use crate::spec_first::Unplanned;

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
/// part ([`part::job`]: the part resolved once, as the question before the
/// run counts it), planned against that part as the project at `root`
/// holds it; its seeds are put in the task's copy at `copy`. A task aimed
/// at a kind with no animated slot has no job, whatever else its agent
/// animates, and so has one that fills a slot of its target (`args.slot`)
/// that isn't animated. A remake's seed that can't be written is left out:
/// the worker then draws from the key pose alone. A change's seeds are the
/// pictures it redraws from, so it is refused unless every one is staged
/// ([`change::stage`]). A spec the item hasn't completed is an
/// [`Unplanned::Gap`], which [`crate::spec_first`] may plan, through the
/// same path as a tile sheet's.
pub(crate) fn prepare(
    specialist: &ProjectSpecialist,
    args: &DispatchArgs,
    aimed: (&KindCatalog, Option<&ItemKey>, Option<&ItemRecord>),
    (root, copy): (&Path, &Path),
) -> Result<Option<AnimationJob>, Unplanned> {
    let Some((mut job, part)) = part::job(specialist, args, aimed, root)? else {
        return Ok(None);
    };
    // The background its pictures are drawn on is not the model's to pick.
    job.backdrop = crate::key_color::for_item(root, part.target, &args.task);
    let read = |record| files::read(root, record, &part.slot, &part.spec);
    let animation = part.target.map(read);
    // A key pose its index names but whose file is gone is drawn anew; a
    // change notes the part has none, and draws none from nothing.
    if job.change {
        change::stage(&mut job, &part, animation.as_ref(), copy)?;
        return Ok(Some(job));
    }
    let keyless = animation.as_ref().is_none_or(|a| a.key.is_none());
    if keyless && job.key == KeyPose::Keep {
        job.lost_key();
    }
    // Only a seed really written is said to be enlarged.
    for seed in animation.map(|a| job.seeds(&a)).unwrap_or_default() {
        if write_atomic(&copy.join(&seed.path), &seed.bytes).is_ok() {
            job.staged_seed(&seed);
        }
    }
    Ok(Some(job))
}

/// A stage name for `state`.
fn stage_name(lead: &str, state: &str) -> String {
    format!("{lead}_{}", state.replace('-', "_"))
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

/// What a state's frames are drawn from.
#[derive(Debug, Clone, Copy)]
enum Source {
    /// The key pose and the frame before; `previous` says whether
    /// PolyWright staged the frame before the state's first ([`PREVIOUS`]).
    Remake {
        /// Whether the frame before the first is staged.
        previous: bool,
        /// Whether the key pose is the part's own, kept and staged.
        kept: bool,
    },
    /// The frame the part has in each place, and the key pose as `key`
    /// says.
    Change {
        /// What the key pose beside it is.
        key: change::Key,
    },
}

/// The files PolyWright staged enlarged, each with how many times
/// ([`AnimationJob::enlarged`]).
type Enlarged = BTreeMap<String, u32>;

/// What a frame's load and draw steps are told: their descriptions, the
/// load step's prompt, and what its gate says when nothing is attached.
struct LoadSteps {
    /// The load step's description.
    load: String,
    /// The load step's prompt.
    prompt: String,
    /// What the gate after the load step says.
    gate: String,
    /// The draw step's description.
    draw: String,
    /// For a change, how many pictures the load step attaches to a
    /// `reference` emptied as it starts: the gate counts those alone, and
    /// a load step cut off at its limit skips the frame, never drawing it
    /// from words. `None` for a remake, whose load step keeps what is
    /// there and, cut off, still draws from its brief.
    fresh: Option<u32>,
}

/// That `files` are pictures as they are now, enlarged `by` times, in
/// words.
fn enlarged_words(files: &[&str], by: u32) -> String {
    let (are, pictures) = match files.len() {
        1 => ("is", "the picture as it is"),
        _ => ("are", "the pictures as they are"),
    };
    format!(
        "{} {are} {pictures} now, enlarged {by} times: each square is one pixel of the real \
         picture, so keep the squares' grid.",
        files.join(" and ")
    )
}

/// What a load step is told to say in the brief of `files`, the pictures
/// it attaches, so the picture model reads each as the picture it is, at
/// its own grid: those PolyWright staged enlarged (`enlarged`), together
/// when enlarged as many times. Nothing of a file staged as it is, or one
/// the run drew; nothing at all when none was enlarged.
fn enlarged_line(files: &[String], enlarged: &Enlarged) -> String {
    let mut by_factor: BTreeMap<u32, Vec<&str>> = BTreeMap::new();
    for file in files {
        if let Some(by) = enlarged.get(file) {
            by_factor.entry(*by).or_default().push(file);
        }
    }
    by_factor
        .into_iter()
        .map(|(by, files)| format!(" Say in the brief that {}", enlarged_words(&files, by)))
        .collect()
}

/// The load step of the `at`th frame `state` draws, from the key pose and
/// the frame before it (the newest earlier one saved, else, when
/// `previous`, the one PolyWright staged); `enlarged`, the files
/// PolyWright staged enlarged. The key pose it keeps (`kept`) is attached
/// for every frame, and the staged frame before for the state's first
/// drawn; for a later one, that is only the fallback when no frame before
/// it was saved, so it is said of it only if it is the one attached.
fn remake_load(
    state: &StatePlan,
    at: usize,
    (previous, kept): (bool, bool),
    enlarged: &Enlarged,
) -> LoadSteps {
    let (name, n) = (&state.name, state.frames[at]);
    let (key, staged_before) = (format!("{STAGING}/{KEY}"), format!("{STAGING}/{PREVIOUS}"));
    let mut attached = Vec::new();
    if kept {
        attached.push(key);
    }
    if previous && at == 0 {
        attached.push(staged_before.clone());
    }
    let mut enlarged_said = enlarged_line(&attached, enlarged);
    let fallback = enlarged.get(&staged_before).filter(|_| previous && at > 0);
    if let Some(by) = fallback {
        let words = enlarged_words(&[&staged_before], *by);
        let _ = write!(
            enlarged_said,
            " If the frame before you attach is {staged_before}, say in the brief that {words}"
        );
    }
    let enlarged = enlarged_said;
    let file = AnimationJob::staged(name, n);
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
    LoadSteps {
        load: format!("Load the key pose and the frame before {name} frame {n}"),
        prompt: format!(
            "You work for PolyWright, drawing frame {n} of the {name} state, saved as \
             {file}. With context_attach, put {STAGING}/{KEY} in the `reference` region \
             under the key \"key\". {previous_step} Then write to `brief` with \
             context_write what to draw: frame {n} and its pose from `task`, the same \
             subject as the key pose, seen from the key pose's view and facing its way \
             (as `task` names them, never turned to face the viewer unless the pose \
             says so), in its colors, the same size and place on the same plain \
             background (in the color `task` gives it, when it gives one), moved on from the \
             frame before.{enlarged} You are done when they \
             are attached and the brief is written."
        ),
        gate: format!("Attach {STAGING}/{KEY} to reference first."),
        draw: format!("Draw {name} frame {n} from the key pose and the frame before"),
        fresh: None,
    }
}

/// The steps a state's worker runs and the edges between them: for each
/// frame in turn its load, draw and keep, then the state's done, which
/// says what was saved. Each step has the one way on to the next, so the
/// run goes through every planned frame in order, with no model choosing
/// whether to go round again (live run 6's keep step was asked to "take
/// the edge back", searched for it, ran out of turns, and its worker
/// stopped with half its frames). A frame that isn't drawn moves on to the
/// next; its keep step, which would save the last picture again, is
/// skipped. `source` says what each frame is drawn from; the draw step
/// runs on `image`, shown what `sees` leaves, and the load and keep steps
/// are shown what `load` and `quiet` leave. `enlarged` is what PolyWright
/// staged enlarged, which the load steps say of what they attach.
fn frame_steps(
    state: &StatePlan,
    source: Source,
    (image, sees, load): (&Value, Vec<String>, Vec<String>),
    (quiet, enlarged): (&[String], &Enlarged),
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
        let steps = match source {
            Source::Change { key } => change::frame_load(name, *n, key, enlarged),
            Source::Remake { previous, kept } => remake_load(state, at, (previous, kept), enlarged),
        };
        let (reset, at_least, cut_off) = match steps.fresh {
            Some(count) => (json!(["conversation", "reference"]), count, &next),
            None => (json!(["conversation"]), 1, &draw),
        };
        stages.push(json!({
            "name": loads,
            "description": steps.load,
            "model": step_model(),
            "hide": load,
            "reset": reset,
            "allow_as_worker": at == 0,
            "tools": ["list_dir", "context_attach", "context_write"],
            OWN_TOOLS: true,
            "max_iterations": 8,
            "tool_routing": routing(),
            "system_prompt": steps.prompt,
        }));
        stages.push(json!({
            "name": draw,
            "description": steps.draw,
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
                   "gate": {"require_region_entries": {"region": "reference",
                                                       "at_least": at_least},
                            "message": steps.gate,
                            "max_attempts": 3}}),
            // A remake's load cut off at its limit still draws, from the
            // brief alone; a change's skips the frame.
            json!({"name": format!("{loads}_anyway"), "from": loads, "to": cut_off,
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
    let says = "What to draw: the frame size, the key pose, each state's frames and their \
                poses, and the files they are saved as.";
    let Kept {
        inputs,
        mut regions,
        references,
    } = kept(design, (ANIMATION, says), &OWN_REGIONS);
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
    // A change's key pose is redrawn from the one the part has.
    if job.change {
        keep_key.push("reference");
    }
    keep_key.extend(references.iter().map(String::as_str));
    let draws = job.key == KeyPose::Draw;
    let after_plan = match draws {
        true => "key_pose",
        false => "states",
    };
    let (entry, mut stages, mut edges) = match job.change {
        true => change::first_steps(&regions, draws, &job.enlarged),
        false => plan_steps(text, after_plan, &job.backdrop),
    };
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
    let (shown, split) = match job.change {
        true => change::hand_out(),
        false => (
            vec![ANIMATION, "brief", "poses", "conversation"],
            "Call fan_out once, with one item per state in `animation`: its id and worker the \
             state's name, and its inputs {\"task\": \"<the key pose's view, facing, \
             colors and background color, from brief; then the state's lines from animation, and its poses from \
             poses: each frame's pose and the file it is saved as>\"}.",
        ),
    };
    stages.push(json!({
        "name": "states",
        "description": "Draw each state's frames, one worker a state",
        "model": step_model(),
        "hide": hidden(&regions, &shown),
        "mode": {"fan_out": {
            "stage": "states",
            "workers_available": workers,
            "split_prompt": split,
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
    // frame before it, or for a change the frame it has (`reference`), and
    // the design's references.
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
        let source = match job.change {
            true => Source::Change {
                key: change::Key::of(job),
            },
            false => Source::Remake {
                previous: seeded == Some(at),
                kept: job.key == KeyPose::Keep,
            },
        };
        let shown = (quiet.as_slice(), &job.enlarged);
        let (more, joins) = frame_steps(state, source, drawn_from, shown);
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
    if entry != "states" {
        edges.push(
            json!({"name": "report_error", "from": entry, "to": "report",
                          "when": "error"}),
        );
    }
    Some(json!({
        "title": design["title"],
        "description": design["description"],
        "entry": entry,
        "tool_permissions": permissions(),
        "inputs": inputs,
        "layout": {"total_budget_tokens": 0, "regions": regions},
        "stages": stages,
        "edges": edges,
    }))
}

/// The plan step a remake starts with, on `text`'s models (the open
/// role's, [`plan_model`]), and its edges on to `after_plan`: the entry,
/// its stages and its edges.
fn plan_steps(
    text: Value,
    after_plan: &str,
    backdrop: &str,
) -> (&'static str, Vec<Value>, Vec<Value>) {
    // The key color the background is drawn in, when one was chosen.
    let behind = match backdrop.is_empty() {
        true => "a plain flat background".to_owned(),
        false => format!(
            "a plain flat {backdrop} background (say that color and its code in the brief: no \
             part of the subject uses it, and nothing is drawn around the subject, no outline, \
             glow, halo or shadow)"
        ),
    };
    let stages = vec![json!({
        "name": "plan",
        "description": "Plan the key pose and every frame's pose",
        "model": plan_model(text),
        "tools": ["read_file", "read_files", "list_dir", "context_write"],
        "max_iterations": 12,
        "max_revisits": 2,
        "tool_routing": routing(),
        "system_prompt": format!("You work for PolyWright, planning an animated part's frames. \
            `animation` says what to draw: the frame size, the key pose, each state's \
            frames, their poses and the files they are saved as. `task` and `items` say \
            what the subject is, and the regions of pictures show how it must look. Write \
            to `brief` with context_write the prompt for the key pose: the subject whole, \
            centered, in a neutral pose, seen from the view the project shows it in and \
            facing one way, both named in words (a side view, facing right), on {behind}, \
            in the project's style, naming what must stay the same in \
            every frame (that view and facing, shape, colors, size). For each state whose \
            frames `animation` gives no pose, decide the poses through its motion, each \
            from that same view and facing, and write them to `poses`, one line per \
            frame. Never ask the user. You are done when `brief` is written."),
    })];
    let edges = vec![
        json!({"name": "draw", "from": "plan", "to": after_plan,
               "hint": "The brief and the poses are written",
               "gate": {"require_region_updated": "brief",
                        "message": "Write the brief (context_write to brief) first."}}),
        // A plan cut off at its limit still hands on the brief PolyWright
        // seeded in `animation`.
        json!({"name": "draw_anyway", "from": "plan", "to": after_plan,
               "when": "max_iterations"}),
    ];
    ("plan", stages, edges)
}

mod after;
mod change;
mod cost;
mod part;

pub(crate) use cost::redraws;
pub(crate) use part::job;

#[cfg(test)]
mod tests;
