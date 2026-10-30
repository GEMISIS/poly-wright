//! An animated part's frames, landed ([`crate::animate`]).
//!
//! The run hands its pictures back in the staging folder of its copy
//! ([`STAGING`]), read straight from the folder (whatever the project's
//! ignore rules say): the key pose and each frame, named by state and
//! number. Only the frames the job planned are taken, and the key pose
//! only when it drew one (a kept key pose stays as it was, never cut
//! again). Each is cut out of its background and scaled to the frame size
//! as the part's picture rules say ([`super::cutout`]), and put in its
//! place: a state drawn whole takes the frame count drawn, keeping its old
//! frame wherever a new one is missing; a frame drawn alone replaces that
//! one; a state none of whose frames came back keeps all it had. A frame
//! neither drawn nor had is no frame: the index lists the frames there are,
//! never a blank in its place, and the state, short of frames, is redrawn
//! for the ones it lacks, once ([`Landed::short`]). A frame that is the
//! same file as an earlier one of its state is no new frame either (a keep
//! step that saved the last picture again). Each
//! missing frame is a note. A planned state with no frame at all (a worker
//! drew another state's frames in its place, or left the state out, and
//! the run said it succeeded) is left out of the index, said so plainly,
//! and redrawn on its own, once ([`Landed::undrawn`], [`crate::redraw`]).
//! The animation is then written as the part
//! keeps it, with its index ([`files::write`]), on the item the dispatch
//! named (or the single handed one of the kind), else a new one, and what
//! was written is held to the part's contract as any file is
//! ([`crate::data_parts::problems_of`]): every state with its frames, the
//! sheet exactly its grid. A redraw that still leaves a state short or
//! missing is refused whole, with the findings: it was the one more
//! chance, and nothing of it is kept. A first landing short of frames is
//! kept only because its redraw is queued on it, and the findings are
//! said with it. The
//! staging folder is removed, so only the part's files land; a task that
//! didn't succeed has it removed too ([`clear`]).

use std::collections::BTreeMap;
use std::collections::btree_map::Entry;
use std::path::Path;

use image::RgbaImage;
use polywright_core::item::{ItemKey, ItemRecord};
use polywright_core::kind::animation::files::{self, Animation};
use polywright_core::kind::animation::job::{AnimationJob, KeyPose, PREVIOUS, STAGING};
use polywright_core::kind::contracts::files::unlinked;
use polywright_core::kind::{AnimationSpec, DEFAULT_LAYOUT_FILE, ImageSpec, Layout};
use polywright_core::task::RunOutput;

use super::{Landing, cutout, item_key, record};

/// The picture rules a frame is made to fit: the frame size, and the
/// part's own background and pixel-art rules (a transparent background
/// when it says none). `None` when the spec's frame size isn't one.
fn frame_rules(spec: &AnimationSpec, own: Option<&ImageSpec>) -> Option<ImageSpec> {
    let (width, height) = spec.frame_dimensions()?;
    Some(ImageSpec {
        width,
        height,
        alpha: own.is_none_or(|own| own.alpha),
        pixel_art: own.is_some_and(|own| own.pixel_art),
    })
}

/// Remove the staging folder of the copy at `dir` (gone already is as
/// good as removed).
pub(super) fn clear(dir: &Path) {
    let _ = std::fs::remove_dir_all(dir.join(STAGING));
}

/// Each file in the staging folder of the copy at `dir`, by name in
/// order, with its bytes.
fn staged(dir: &Path) -> Vec<(String, std::io::Result<Vec<u8>>)> {
    let folder = dir.join(STAGING);
    let entries = std::fs::read_dir(&folder).into_iter().flatten().flatten();
    let mut names: Vec<String> = entries
        .filter_map(|entry| entry.file_name().into_string().ok())
        .collect();
    names.sort();
    names
        .into_iter()
        .map(|name| {
            let bytes = std::fs::read(folder.join(&name));
            (name, bytes)
        })
        .collect()
}

/// What a run drew for a job: its key pose, when it drew one, and each
/// planned frame, by state and number.
#[derive(Default)]
struct Drawn {
    key: Option<RgbaImage>,
    frames: BTreeMap<(String, u32), RgbaImage>,
}

/// The pictures staged in the copy at `dir` that `job` planned, fitted to
/// `rules`; what else is there, or failed, is said on `notes`. A frame
/// whose file is the same picture as an earlier frame of its state is no
/// new frame (a keep step that saved the last picture again when no new
/// one was drawn), so it is left out and said.
fn drawn(dir: &Path, job: &AnimationJob, rules: &ImageSpec, notes: &mut Vec<String>) -> Drawn {
    let mut found = Drawn::default();
    let mut staged = staged(dir);
    // Frames in their order, so the first of two alike is the one kept.
    staged.sort_by_key(|(name, _)| {
        let frame = AnimationJob::unstage(&format!("{STAGING}/{name}")).flatten();
        (frame, name.clone())
    });
    let mut seen: BTreeMap<(String, Vec<u8>), String> = BTreeMap::new();
    for (name, read) in staged {
        let path = format!("{STAGING}/{name}");
        let planned = match AnimationJob::unstage(&path) {
            // The key pose it kept, and the frame before one redrawn
            // alone, are what PolyWright put there.
            Some(None) if job.key == KeyPose::Keep => continue,
            None if name == PREVIOUS => continue,
            Some(None) => true,
            Some(Some((state, n))) => job
                .states
                .iter()
                .any(|plan| plan.name == state && (1..=plan.count).contains(&n)),
            None => false,
        };
        if !planned {
            notes.push(format!(
                "{path} was left out: this task drew no such frame."
            ));
            continue;
        }
        if let (Some(Some((state, _))), Ok(bytes)) = (AnimationJob::unstage(&path), &read) {
            match seen.entry((state, bytes.clone())) {
                Entry::Occupied(first) => {
                    notes.push(format!(
                        "{path} is the same picture as {}, so it wasn't kept as a new frame.",
                        first.get()
                    ));
                    continue;
                }
                Entry::Vacant(first) => drop(first.insert(path.clone())),
            }
        }
        let fitted = read
            .map_err(|error| error.to_string())
            .and_then(|bytes| image::load_from_memory(&bytes).map_err(|e| e.to_string()))
            .and_then(|picture| cutout::fit(&picture, rules));
        let picture = match fitted {
            Ok(picture) => picture.to_rgba8(),
            Err(problem) => {
                notes.push(format!("{path} wasn't kept: {problem}"));
                continue;
            }
        };
        match AnimationJob::unstage(&path).flatten() {
            Some(frame) => {
                found.frames.insert(frame, picture);
            }
            None => found.key = Some(picture),
        }
    }
    found
}

/// What landing an animation's frames kept.
#[derive(Debug)]
pub(crate) struct Landed {
    /// What the frames were kept as, in a line.
    pub(crate) line: String,
    /// The item they were kept on.
    pub(crate) key: ItemKey,
    /// The planned states that got no frame at all, which the index leaves
    /// out (or keeps as they were).
    pub(crate) undrawn: Vec<String>,
    /// The planned states that got some frames but fewer than planned, each
    /// with how many it has (`2 of 4 frames`): the index lists the frames
    /// it has, never a blank in place of one it lacks.
    pub(crate) short: Vec<(String, String)>,
}

/// What [`place`] put: how many frames, the planned states that got none,
/// and those that got fewer than planned, with how many they have.
type Placed = (usize, Vec<String>, Vec<(String, String)>);

/// Put what was `drawn` in `animation` as `job` planned it; a note on
/// `notes` for each frame that wasn't.
fn place(
    animation: &mut Animation,
    (job, spec): (&AnimationJob, &AnimationSpec),
    mut drawn: Drawn,
    notes: &mut Vec<String>,
) -> Placed {
    if drawn.key.is_some() {
        animation.key = drawn.key.take();
    } else if job.key == KeyPose::Draw {
        notes.push("The key pose wasn't drawn, so the part keeps the one it had.".to_owned());
    }
    let mut placed = 0;
    let (mut undrawn, mut short) = (Vec::new(), Vec::new());
    for plan in &job.states {
        let new: Vec<u32> = plan
            .frames
            .iter()
            .copied()
            .filter(|n| drawn.frames.contains_key(&(plan.name.clone(), *n)))
            .collect();
        if new.is_empty() {
            notes.push(format!(
                "No {} frame was drawn, so the state keeps the frames it had.",
                plan.name
            ));
            undrawn.push(plan.name.clone());
            continue;
        }
        let strip = animation.strip(&plan.name, spec);
        let had = strip.frames.len();
        // A state drawn whole has the frames it was drawn with; one drawn
        // a frame at a time keeps the rest. A frame that is neither drawn
        // nor had is no frame: the state is that much shorter, never
        // padded with a blank picture.
        let length = match plan.whole() {
            true => plan.count as usize,
            false => had.max(plan.count as usize),
        };
        let mut frames: Vec<Option<RgbaImage>> = strip.frames.drain(..).map(Some).collect();
        frames.resize(length, None);
        let mut lacks = Vec::new();
        for n in &plan.frames {
            let at = *n as usize - 1;
            match drawn.frames.remove(&(plan.name.clone(), *n)) {
                Some(picture) => {
                    frames[at] = Some(picture);
                    placed += 1;
                }
                None if frames[at].is_some() => notes.push(format!(
                    "{} frame {n} wasn't drawn, so it keeps the frame it had.",
                    plan.name
                )),
                None => lacks.push(n.to_string()),
            }
        }
        strip.frames = frames.into_iter().flatten().collect();
        if !lacks.is_empty() {
            let (has, of) = (strip.frames.len(), plan.count);
            notes.push(format!(
                "{} frame {} wasn't drawn, so the state has {has} of its {of} frames.",
                plan.name,
                lacks.join(", ")
            ));
            short.push((plan.name.clone(), format!("{has} of {of} frames")));
        }
    }
    (placed, undrawn, short)
}

impl crate::service::Service {
    /// Land the frames `landing`'s run staged for `job` on the item they
    /// are for; what was kept, or `None` (with a note on `notes`) when
    /// nothing was.
    pub(super) fn land_animation(
        &self,
        landing: &Landing<'_>,
        job: &AnimationJob,
        notes: &mut Vec<String>,
    ) -> Option<Landed> {
        let dir = &landing.workspace.dir;
        let output = RunOutput {
            name: String::new(),
            path: String::new(),
            mime: String::new(),
            sha256: None,
            size: None,
            part: false,
        };
        let key: ItemKey = item_key(landing, &job.kind, &output, &[]);
        let mut item = match landing.load(&key) {
            Ok(found) => found.unwrap_or_else(|| ItemRecord::new(key.kind.clone(), key.id.clone())),
            Err(error) => {
                clear(dir);
                notes.push(format!("PolyWright couldn't read {key}: {error}"));
                return None;
            }
        };
        // The item's spec: its own states and frame size over the kind's.
        let part = landing
            .catalog
            .part_spec(job.kind.as_str(), &job.slot, &item.fields)
            .and_then(Result::ok);
        let found = landing.catalog.slot(job.kind.as_str(), &job.slot);
        let Some((slot, spec, rules)) = found.zip(part).and_then(|(slot, part)| {
            let spec = part.animation();
            let rules = spec
                .as_ref()
                .and_then(|spec| frame_rules(spec, part.picture_rules().as_ref()));
            spec.zip(rules).map(|(spec, rules)| (slot, spec, rules))
        }) else {
            clear(dir);
            notes.push(format!(
                "{}'s part {} is no longer animated by a complete spec, so its frames weren't \
                 kept.",
                job.kind, job.slot
            ));
            return None;
        };
        let spec = &spec;
        let drawn = drawn(dir, job, &rules, notes);
        clear(dir);
        if drawn.key.is_none() && drawn.frames.is_empty() {
            notes.push(format!(
                "The run handed back no frames for {}'s {} (none in {STAGING}).",
                job.kind, job.slot
            ));
            return None;
        }
        let mut animation = files::read(dir, &item, &slot.name, spec);
        let (placed, undrawn, short) = place(&mut animation, (job, spec), drawn, notes);
        let kind = key.kind.as_str();
        let layout = landing.catalog.get(kind).and_then(|def| def.layout.clone());
        let layout = layout.unwrap_or_else(|| Layout::new(kind, DEFAULT_LAYOUT_FILE));
        let at = (slot.name.as_str(), spec);
        let written = files::write(dir, &mut item, at, &layout, &animation, &landing.registry);
        if let Err(problem) = written {
            notes.push(format!("{key}'s frames weren't kept: {problem}"));
            return None;
        }
        // A sprite links no other item, so its check looks none up.
        let (catalog, only) = (&landing.catalog, Some(slot.name.as_str()));
        let problems = crate::data_parts::problems_of(dir, catalog, &item, only, &unlinked);
        if !problems.is_empty() {
            let findings = problems.join("\n");
            if job.redraw.is_some() {
                notes.push(format!(
                    "{key}'s frames weren't kept: on their one redraw the part still breaks its \
                     contract:\n{findings}"
                ));
                return None;
            }
            notes.push(format!(
                "{key}'s {} doesn't hold to its contract yet:\n{findings}",
                slot.name
            ));
        }
        let planned: usize = job.states.iter().map(|plan| plan.frames.len()).sum();
        let new_key = match job.key_missing {
            true => " It had no key pose, so a new one was drawn first.",
            false => "",
        };
        let left_out = left_out(&undrawn);
        let fewer = fewer(&short);
        record(landing, key.clone(), item, notes).then(|| Landed {
            line: format!(
                "Kept as {key}: {placed} of the {planned} frames planned, with the \
                 index.{new_key}{left_out}{fewer}"
            ),
            key,
            undrawn,
            short,
        })
    }
}

/// What a kept animation's line says of the states that came back `short`
/// of frames: how many each has, and that the rest are drawn on their
/// own, once (a redraw still short is never kept).
fn fewer(short: &[(String, String)]) -> String {
    let has: Vec<String> = short
        .iter()
        .map(|(state, has)| format!("{state} has {has}"))
        .collect();
    match has.is_empty() {
        true => String::new(),
        false => format!(
            " Only what came back is indexed: {}; the frames missing are being drawn on \
             their own, once.",
            has.join(", ")
        ),
    }
}

/// What a kept animation's line says of the states that got no frame
/// (`undrawn`): that the index leaves them out and each is redrawn on its
/// own, once (a redraw that leaves one out is never kept).
fn left_out(undrawn: &[String]) -> String {
    let (one, states) = (undrawn.len() == 1, undrawn.join(", "));
    match undrawn.is_empty() {
        true => String::new(),
        false => format!(
            " No frame of {states} came back, so the index leaves {} out; {} being \
             redrawn on {} own, once.",
            if one { "it" } else { "them" },
            if one { "it is" } else { "each is" },
            if one { "its" } else { "their" },
        ),
    }
}

#[cfg(test)]
mod tests;
