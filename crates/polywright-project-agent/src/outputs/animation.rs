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
//! never a blank in its place. A frame that is the same file as an earlier
//! one of its state is no new frame either (a keep step that saved the
//! last picture again). Each missing frame is a note. A planned state with
//! no frame at all (a worker drew another state's frames in its place, or
//! left the state out, and the run said it succeeded) is left out of the
//! index, said so plainly. The animation is then written as the part keeps
//! it, with its index ([`files::write`]), on the item the dispatch named
//! (or the single handed one of the kind), else a new one, and what was
//! written is held to the part's contract as any file is
//! ([`crate::data_parts::findings_of`]): every state with its frames, the
//! sheet exactly its grid. What came back is kept whatever the check
//! found, so each repair builds on the last; a part that breaks its
//! contract is a finding its agent is sent to repair ([`crate::mend`]),
//! and reads as being made, never made, until it holds. The staging folder
//! is removed, so only the part's files land; a task that didn't succeed
//! has it removed too ([`clear`]).
//!
//! A change of what the part has lands the same way, so its sheet meets
//! its contract by construction. The pictures PolyWright staged for it to
//! redraw from are in a folder of the staging folder, never read as
//! frames. A frame it didn't redraw keeps the frame it had, and its line
//! names each one ([`changed_line`]): the part never reads as changed whole
//! when it was changed in part.

use std::collections::BTreeMap;
use std::collections::btree_map::Entry;
use std::path::Path;

use image::RgbaImage;
use polywright_core::item::{ItemKey, ItemRecord};
use polywright_core::kind::animation::files::{self, Animation};
use polywright_core::kind::animation::job::{AnimationJob, KeyPose, OLD, PREVIOUS, STAGING};
use polywright_core::kind::contracts::files::unlinked;
use polywright_core::kind::{AnimationSpec, DEFAULT_LAYOUT_FILE, ImageSpec, Layout};
use polywright_core::task::RunOutput;

use panel_spec::contract::ContractError;

use super::{Landing, cutout, item_key, pixels, record, similar};
use crate::mend::{Checked, Finding, Repair};
use crate::sheet_look::{self, Cell};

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
/// order, with its bytes. Its [`OLD`] folder holds what PolyWright put
/// there for a change to redraw from, never a picture the run drew.
fn staged(dir: &Path) -> Vec<(String, std::io::Result<Vec<u8>>)> {
    let folder = dir.join(STAGING);
    let entries = std::fs::read_dir(&folder).into_iter().flatten().flatten();
    let mut names: Vec<String> = entries
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| name != OLD)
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
/// planned frame, by state and number; and what measuring them found
/// ([`pixels`]).
#[derive(Default)]
struct Drawn {
    key: Option<RgbaImage>,
    frames: BTreeMap<(String, u32), RgbaImage>,
    findings: Vec<ContractError>,
}

impl Drawn {
    /// Keep `picture` as `frame`, or as the key pose when it is none.
    fn put(&mut self, frame: Option<(String, u32)>, picture: RgbaImage) {
        match frame {
            Some(frame) => drop(self.frames.insert(frame, picture)),
            None => self.key = Some(picture),
        }
    }
}

/// A staged picture, read: fitted on its own already, or cut out to be
/// seated with the others.
enum Read {
    Fitted(RgbaImage),
    Cut(cutout::CutOut),
}

/// A staged picture cut out of its background: its path, the frame it is
/// (`None` for the key pose), and its subject.
type Staged = (String, Option<(String, u32)>, cutout::CutOut);

/// What a job's pictures are fitted to: the part's picture rules at its
/// frame size, its spec, and the animation it has, whose key pose a run
/// that keeps it drew its frames beside and whose frames those replace.
type Fitting<'a> = (&'a ImageSpec, &'a AnimationSpec, &'a Animation);

/// The pictures staged in the copy at `dir` that `job` planned, fitted to
/// `rules`; what else is there, or failed, is said on `notes`. A frame
/// whose file is the same picture as an earlier frame of its state is no
/// new frame (a keep step that saved the last picture again when no new
/// one was drawn), so it is left out and said.
///
/// Pictures cut out of their background are seated together
/// ([`cutout::seat`]): one scale for them all, each on its cell's bottom
/// edge. A frame of a state that plays over and over drawn too large to
/// fit at that scale is a finding its repair redraws; of a state that
/// plays once (an explosion grows), it is only said.
fn drawn(
    dir: &Path,
    job: &AnimationJob,
    (rules, spec, had): Fitting<'_>,
    notes: &mut Vec<String>,
) -> Drawn {
    let mut found = Drawn::default();
    let mut cuts: Vec<Staged> = Vec::new();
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
            .and_then(|picture| match rules.alpha {
                true => cutout::cut(&picture).map(Read::Cut),
                false => cutout::fit(&picture, rules).map(|fit| Read::Fitted(fit.to_rgba8())),
            });
        let frame = AnimationJob::unstage(&path).flatten();
        match fitted {
            Ok(Read::Cut(cut)) => cuts.push((path, frame, cut)),
            Ok(Read::Fitted(picture)) => found.put(frame, picture),
            Err(problem) => notes.push(format!("{path} wasn't kept: {problem}")),
        }
    }
    let plan_of = |state: &str| job.states.iter().position(|plan| plan.name == state);
    // How tall what is drawn in the frame a new one replaces is.
    let was = |(state, n): &(String, u32)| {
        let strip = had.states.iter().find(|strip| strip.name == *state)?;
        let old = strip.frames.get(*n as usize - 1)?;
        cutout::CutOut::of(old, false).map(|old| old.height())
    };
    let members: Vec<cutout::Member<'_>> = cuts
        .iter()
        .map(|(_, frame, cut)| {
            let state = frame.as_ref().and_then(|(state, _)| plan_of(state));
            cutout::Member {
                cut,
                state,
                alone: state.is_some_and(|at| !job.states[at].whole()),
                was: frame.as_ref().and_then(was),
            }
        })
        .collect();
    let kept = had
        .key
        .as_ref()
        .filter(|_| job.key == KeyPose::Keep)
        .and_then(|key| cutout::CutOut::of(key, false));
    let heights = had.states.iter().flat_map(|strip| &strip.frames);
    let heights: Vec<u32> = heights
        .filter_map(|frame| cutout::CutOut::of(frame, false).map(|old| old.height()))
        .collect();
    let seated = cutout::seat(&members, (kept.as_ref(), &heights), rules);
    let looping = |state: &str| spec.state(state).is_none_or(|state| state.looping);
    for ((path, frame, cut), seated) in cuts.iter().zip(seated) {
        if cut.shed {
            notes.push(format!(
                "{path} had a part standing apart from its subject, which was removed."
            ));
        }
        match (seated.over, frame) {
            (Some(over), Some((state, n))) if looping(state) => {
                found.findings.push(pixels::oversized(state, *n, over));
            }
            (Some(over), _) => notes.push(format!(
                "{path} was drawn {over:.1} times too large for its cell at the size the others \
                 keep, so it was scaled down on its own."
            )),
            (None, _) => {}
        }
        found.put(frame.clone(), seated.picture);
    }
    found
}

/// `animation`'s frames as its review is shown them: a row a state, each
/// frame under the pointer a finding about it has.
fn rows(animation: &Animation) -> Vec<Vec<Cell>> {
    let row = |strip: &files::Strip| -> Vec<Cell> {
        let frames = strip.frames.iter().zip(1..);
        frames
            .map(|(frame, n)| Cell {
                pointer: pixels::frame_pointer(&strip.name, n),
                label: format!("{} frame {n}", strip.name),
                picture: frame.clone(),
            })
            .collect()
    };
    animation.states.iter().map(row).collect()
}

/// What landing an animation's frames kept.
#[derive(Debug)]
pub(crate) struct Landed {
    /// What the frames were kept as, in a line.
    pub(crate) line: String,
}

/// Put what was `drawn` in `animation` as `job` planned it; a note on
/// `notes` for each frame that wasn't. How many frames were put.
fn place(
    animation: &mut Animation,
    (job, spec): (&AnimationJob, &AnimationSpec),
    mut drawn: Drawn,
    notes: &mut Vec<String>,
) -> usize {
    if drawn.key.is_some() {
        animation.key = drawn.key.take();
    } else if job.key == KeyPose::Draw {
        notes.push(match job.key_missing {
            true => "The key pose wasn't drawn, so the part still has none.".to_owned(),
            false => "The key pose wasn't drawn, so the part keeps the one it had.".to_owned(),
        });
    }
    let mut placed = 0;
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
        }
    }
    placed
}

/// What `job` planned that the run didn't draw (`drawn`), in words: its
/// key pose, when it was to redraw one the part has, then each frame, as
/// `walk frame 3`.
fn not_redrawn(job: &AnimationJob, drawn: &Drawn) -> Vec<String> {
    let mut missing = Vec::new();
    if job.key == KeyPose::Draw && drawn.key.is_none() && !job.key_missing {
        missing.push("its key pose".to_owned());
    }
    for plan in &job.states {
        let lacks = plan
            .frames
            .iter()
            .filter(|n| !drawn.frames.contains_key(&(plan.name.clone(), **n)));
        missing.extend(lacks.map(|n| format!("{} frame {n}", plan.name)));
    }
    missing
}

/// What a change of `key`'s `slot` kept, in a line: how many of the frames
/// `job` planned were redrawn (`placed`), and those that weren't
/// (`unchanged`), kept as they were, so the part never reads as changed
/// whole when it is changed in part; of a part that had no key pose,
/// whether the run drew one (`key_drawn`). `repairing` says when it breaks
/// its contract.
fn changed_line(
    (key, slot): (&ItemKey, &str),
    (job, (placed, key_drawn), unchanged): (&AnimationJob, (usize, bool), &[String]),
    repairing: &str,
) -> String {
    let planned: usize = job.states.iter().map(|plan| plan.frames.len()).sum();
    let new_key = match (job.key, job.key_missing, key_drawn) {
        (KeyPose::Draw, true, true) => {
            " It had no key pose, so its new one was drawn from its first frame."
        }
        (KeyPose::Draw, true, false) => {
            " It had no key pose, and none was drawn: it still has none."
        }
        _ => "",
    };
    let kept = match unchanged.is_empty() {
        true => String::new(),
        false => format!(" Not redrawn, so as they were: {}.", unchanged.join(", ")),
    };
    format!(
        "Changed {key}'s {slot}: {placed} of the {planned} frames redrawn with the change, with \
         the index.{new_key}{kept}{repairing}"
    )
}

impl crate::service::Service {
    /// Land the frames `landing`'s run staged for `job` on the item they
    /// are for; what was kept, or `None` (with a note on `notes`) when
    /// nothing was. The part is in `checked`: holding to its contract, or
    /// breaking it, with what the check found.
    pub(super) fn land_animation(
        &self,
        landing: &Landing<'_>,
        job: &AnimationJob,
        notes: &mut Vec<String>,
        checked: &mut Checked,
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
        let mut animation = files::read(dir, &item, &slot.name, spec);
        let mut drawn = drawn(dir, job, (&rules, spec, &animation), notes);
        clear(dir);
        if drawn.key.is_none() && drawn.frames.is_empty() {
            notes.push(format!(
                "The run handed back no frames for {}'s {} (none in {STAGING}).",
                job.kind, job.slot
            ));
            return None;
        }
        let mut measured = std::mem::take(&mut drawn.findings);
        let redrawn: Vec<String> = drawn
            .frames
            .keys()
            .map(|(state, n)| pixels::frame_pointer(state, *n))
            .collect();
        // A change keeps what the run didn't redraw as it was, and says so.
        let (unchanged, key_drawn) = (not_redrawn(job, &drawn), drawn.key.is_some());
        let placed = place(&mut animation, (job, spec), drawn, notes);
        // A state that plays over and over reads as motion only when each
        // frame moves on from the one before: a new frame that is that one
        // again is found, and its repair draws it again.
        for strip in animation.states.iter().filter(|strip| strip.looping) {
            let again = similar::repeats(&strip.frames).into_iter();
            let new = again.filter(|n| redrawn.contains(&pixels::frame_pointer(&strip.name, *n)));
            measured.extend(new.map(|n| pixels::still(&strip.name, n)));
        }
        // The sheet has a row per state in the spec's order, whatever
        // order the states were drawn in (a repair draws the ones a run
        // left out after the rest); a state the spec doesn't list keeps
        // its place after them.
        let order = |name: &str| spec.states.iter().position(|state| state.name == name);
        animation
            .states
            .sort_by_key(|strip| order(&strip.name).unwrap_or(usize::MAX));
        let kind = key.kind.as_str();
        let layout = landing.catalog.get(kind).and_then(|def| def.layout.clone());
        let layout = layout.unwrap_or_else(|| Layout::new(kind, DEFAULT_LAYOUT_FILE));
        let at = (slot.name.as_str(), spec);
        let written = files::write(dir, &mut item, at, &layout, &animation, &landing.registry);
        if let Err(problem) = written {
            notes.push(format!("{key}'s frames weren't kept: {problem}"));
            return None;
        }
        // A sprite links no other item, so its check looks none up. What
        // was written is kept whatever the check found: the repair builds
        // on it, and the part reads as being made until it holds.
        let (catalog, only) = (&landing.catalog, Some(slot.name.as_str()));
        let found = crate::data_parts::findings_of(dir, catalog, &item, only, &unlinked);
        let mut errors: Vec<_> = found.into_iter().flat_map(|(_, errors)| errors).collect();
        errors.extend(measured);
        // A repair that didn't draw again a frame the last attempt was
        // found wrong in leaves it as it was: still a finding.
        let ledger = self.repairs().get(&key, &slot.name);
        let ledger = ledger.filter(|_| landing.plan.repairing.is_some());
        let last = ledger.as_ref().map(Repair::last_diffs).unwrap_or_default();
        errors.extend(pixels::carried(&last, &|pointer| {
            redrawn.iter().any(|drawn| drawn == pointer)
        }));
        // Measuring found something wrong, or this is the repair of what a
        // review found: the frames are reviewed by eye, all of them side by
        // side, and what the review finds is found too
        // ([`crate::sheet_look`]).
        let wrong = errors
            .iter()
            .any(|error| pixels::of_picture(&error.pointer));
        if wrong || ledger.as_ref().is_some_and(sheet_look::owed) {
            let what = format!(
                "The frames of {key}'s {}, an animated sprite: each row is one state, its \
                 frames in the order they play.",
                slot.name
            );
            let asked = (what.as_str(), landing.plan.prompt.as_str());
            match self.review_sheet(&landing.record.id, &rows(&animation), asked) {
                Ok(found) => errors.extend(found),
                Err(why) => notes.push(format!(
                    "{key}'s {} frames weren't reviewed by eye: {why}.",
                    slot.name
                )),
            }
        }
        let redo = errors
            .iter()
            .any(|error| pixels::frame_at(&error.pointer).is_some());
        let repairing = match errors.is_empty() {
            true => {
                checked.sound.push((key.clone(), slot.name.clone()));
                ""
            }
            false => {
                let said = crate::data_parts::said(&format!("{key}'s {}", slot.name), &errors);
                notes.push(format!(
                    "{key}'s {} doesn't hold to its contract yet:\n{said}",
                    slot.name
                ));
                let index = item
                    .parts
                    .iter()
                    .find(|part| part.slot == slot.name && part.blob.mime_type.kind() != "image");
                checked.findings.push(Finding {
                    item: key.clone(),
                    slot: slot.name.clone(),
                    errors,
                    file: None,
                    sha256: index.map(|part| part.blob.sha256.clone()),
                });
                // After a change, a repair that would make the whole part
                // again never starts ([`crate::animate`]).
                let index = files::load_index(dir, &item, &slot.name).map(|(_, index)| index);
                let part = (&key, slot.name.as_str());
                self.repairing_words(landing.record, part, (spec, index.as_ref()), redo)
            }
        };
        let planned: usize = job.states.iter().map(|plan| plan.frames.len()).sum();
        let line = match job.change {
            true => changed_line(
                (&key, &slot.name),
                (job, (placed, key_drawn), &unchanged),
                repairing,
            ),
            false => {
                let new_key = match job.key_missing {
                    true => " It had no key pose, so a new one was drawn first.",
                    false => "",
                };
                format!(
                    "Kept as {key}: {placed} of the {planned} frames planned, with the \
                     index.{new_key}{repairing}"
                )
            }
        };
        record(landing, key.clone(), item, notes).then_some(Landed { line })
    }
}

#[cfg(test)]
mod tests;
