//! A change of what an animated part has ([`AnimationJob::change`]):
//! whether it can run, what PolyWright stages for it, and its steps.
//!
//! - **Whether it runs** is settled before anything is spent
//!   ([`check`], [`not_animated`]): it needs the item whose part it
//!   changes, a part the dispatched agent animates, an index that reads,
//!   and a part that holds to its contract as it stands (the same check
//!   and words the media editor's path uses,
//!   [`crate::media_edit::broken_part`]). Each refusal says its own reason.
//! - **What it redraws from is staged whole** ([`stage`]): every frame it
//!   redraws, and the key pose's source, or nothing runs. A frame drawn
//!   from no picture is a new picture in the old one's place.
//! - **Its steps plan nothing.** When the key pose is redrawn, the run
//!   starts by attaching the one the part has and writing how to redraw
//!   it; cut off at its limit, it ends there, drawing nothing from words.
//!   Each frame's load step empties `reference`, attaches the frame the
//!   part has in its place (with the key pose, as [`Key`] says), and its
//!   gate counts those alone; cut off, the frame is skipped, never drawn
//!   from the frame before or from words. What is attached is what
//!   PolyWright staged ([`AnimationJob::seeds`]), under names a keep step
//!   never saves to.

use std::path::Path;

use polywright_core::files::write_atomic;
use polywright_core::item::ItemKey;
use polywright_core::kind::KindCatalog;
use polywright_core::kind::animation::files::{self, Animation};
use polywright_core::kind::animation::job::{AnimationJob, KEY, KeyPose, STAGING};

use super::part::Part;

/// Why a change was dispatched to `specialist` with no animated part to
/// change: no item named (`aim`), or none of that item's parts the agent
/// makes is animated (`slot`, when the dispatch named one).
pub(crate) fn not_animated(specialist: &str, aim: Option<&ItemKey>, slot: Option<&str>) -> String {
    let Some(aim) = aim else {
        return "A change of what an animated part has names the item whose part it changes: \
                give it in `target` (as kind/id), with its part in `slot`. Nothing ran."
            .to_owned();
    };
    let slot = slot.map_or_else(String::new, |slot| format!(" in `{slot}`"));
    format!(
        "`{specialist}` makes no animated part of `{aim}`{slot}: `change` is for an animated \
         part, whose frames it redraws, so it doesn't apply here. Nothing ran."
    )
}

/// Why the change of `part` (dispatched to `specialist` aimed at `aim`)
/// can't be planned: no item named; the agent's animated part is of
/// another kind than that item; or files whose index can't be read. A
/// part with nothing yet is left to the plan, which says so.
pub(super) fn check(
    part: &Part<'_>,
    (specialist, aim): (&str, Option<&ItemKey>),
) -> Result<(), String> {
    let Some(key) = aim else {
        return Err(not_animated(specialist, aim, None));
    };
    if key.kind != part.kind {
        return Err(not_animated(specialist, aim, None));
    }
    let Some(record) = part.target else {
        return Ok(());
    };
    let slot = part.slot.as_str();
    let has_files = record.parts.iter().any(|held| held.slot == slot);
    if part.index.is_none() && has_files {
        return Err(format!(
            "`{key}`'s `{slot}` has files, but its index can't be read, so PolyWright can't tell \
             which picture is which frame to change it: it has to be made again first, by the \
             agent that makes it. Nothing ran."
        ));
    }
    Ok(())
}

/// Why the change of `part` can't run as the project at `root` holds it,
/// of `catalog`'s kinds: it breaks its contract as it stands, so it would
/// land breaking it still (the media editor's check and words,
/// [`crate::media_edit::broken_part`]).
pub(super) fn holds(part: &Part<'_>, (catalog, root): (&KindCatalog, &Path)) -> Result<(), String> {
    let found = part
        .target
        .and_then(|record| crate::media_edit::broken_part(root, catalog, record, &part.slot));
    match found {
        Some(why) => Err(format!("{why} Nothing ran.")),
        None => Ok(()),
    }
}

/// The picture a staging `path` of a change holds, in words: its key
/// pose, or `walk frame 3`.
fn pictured(path: &str) -> String {
    let name = path.rsplit('/').next().unwrap_or(path);
    let frame = name
        .strip_suffix(".png")
        .and_then(|stem| stem.rsplit_once('-'));
    match (name == KEY, frame) {
        (false, Some((state, n))) => format!("{state} frame {n}"),
        _ => "its key pose".to_owned(),
    }
}

/// The name of `part`'s item.
fn item_of(part: &Part<'_>) -> String {
    let record = part.target.map(|record| record.key().to_string());
    // A change is planned only for an item that has a record.
    record.unwrap_or_default()
}

/// Why `job`, a change of `part`, can't run as the project at `root`
/// holds the part: a frame it redraws, or the first frame its new key pose
/// is drawn from, that the part's files don't hold ([`files::unheld`]),
/// so it would be drawn from no picture. Checked when the job is planned,
/// before anything is asked or spent.
pub(super) fn held(job: &AnimationJob, part: &Part<'_>, root: &Path) -> Result<(), String> {
    let read = |record| files::unheld(root, record, &part.slot, &part.spec);
    let unheld = part.target.map(read).unwrap_or_default();
    let mut lacking = Vec::new();
    // A part with no key pose has its new one drawn from its first frame.
    let first = part
        .index
        .iter()
        .flat_map(|index| &index.states)
        .find(|state| !state.frames.is_empty())
        .map(|state| (state.name.clone(), 1));
    let from_first = job.key == KeyPose::Draw && job.key_missing;
    if let Some(first) = first.filter(|first| from_first && unheld.contains(first)) {
        lacking.push(format!(
            "{} frame 1, which its new key pose is drawn from",
            first.0
        ));
    }
    for plan in &job.states {
        let missing = plan
            .frames
            .iter()
            .filter(|n| unheld.contains(&(plan.name.clone(), **n)));
        lacking.extend(missing.map(|n| format!("{} frame {n}", plan.name)));
    }
    let (item, slot) = (item_of(part), &part.slot);
    if !lacking.is_empty() {
        return Err(format!(
            "`{item}`'s `{slot}` can't be changed as it stands: its files don't hold {}, so \
             there is nothing to redraw from. Nothing ran: have it made again first, or change \
             only the states whose frames it holds, named in `state`.",
            lacking.join(", ")
        ));
    }
    Ok(())
}

/// Stage what `job`, a change of `part`, redraws from, from the part's
/// `animation`, in the task's copy at `copy` (what it needs is held,
/// [`held`]), each the copy a model sees, enlarged by its own factor
/// ([`AnimationJob::seeds`]), which the job records once it is written;
/// or why it can't run: a picture that couldn't be written. The staging
/// folder is then removed, so nothing is left a run could start from.
pub(super) fn stage(
    job: &mut AnimationJob,
    part: &Part<'_>,
    animation: Option<&Animation>,
    copy: &Path,
) -> Result<(), String> {
    let (item, slot) = (item_of(part), &part.slot);
    for seed in animation
        .map(|animation| job.seeds(animation))
        .unwrap_or_default()
    {
        if let Err(error) = write_atomic(&copy.join(&seed.path), &seed.bytes) {
            let _ = std::fs::remove_dir_all(copy.join(STAGING));
            return Err(format!(
                "PolyWright couldn't stage {} for the change of `{item}`'s `{slot}` ({error}), \
                 so nothing ran.",
                pictured(&seed.path)
            ));
        }
        job.staged_seed(&seed);
    }
    Ok(())
}

#[cfg(test)]
mod tests;
