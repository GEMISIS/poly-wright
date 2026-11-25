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

use std::path::Path;

use polywright_backend::tools::DispatchArgs;
use polywright_core::files::write_atomic;
use polywright_core::item::{ItemKey, ItemRecord};
use polywright_core::kind::KindCatalog;
use polywright_core::kind::animation::files;
use polywright_core::kind::animation::job::{AnimationJob, KeyPose};
use polywright_core::specialist::ProjectSpecialist;

use crate::spec_first::Unplanned;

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

mod after;
mod change;
mod cost;
mod part;

pub(crate) use cost::redraws;
pub(crate) use part::job;

#[cfg(test)]
mod tests;
