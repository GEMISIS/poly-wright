//! A change of what an animated part has ([`AnimationAsk::change`]): the
//! part's maker redraws the pictures it has with the change, rather than
//! make the part again from nothing (a new subject) or edit its sheet as
//! one picture (whose size no picture model keeps).
//!
//! - **What is drawn** is what the part has: its states, each with the
//!   frames it has, no more and no fewer, and no pose planned again. With
//!   `state` (and `frame`), only those.
//! - **The key pose** is redrawn first, from the one the part has, with the
//!   change ([`KeyPose::Draw`]). A part with no key pose has its new one
//!   drawn from its first frame, and its result says so. A change narrowed
//!   to a state or a frame keeps the key pose as it is
//!   ([`KeyPose::Keep`]), as the rest of the part is kept; with none,
//!   each frame is drawn from its own alone.
//! - **Each frame** is redrawn from the frame the part has in its place,
//!   for its pose, size and place, and the key pose, for the change.
//!
//! PolyWright puts the pictures the part has in the run's staging folder
//! before it starts, in its [`OLD`] folder: the run's own pictures are
//! files of the staging folder itself, so none of these is ever taken for
//! one it drew ([`AnimationJob::unstage`]).

use std::collections::BTreeMap;
use std::fmt::Write as _;

use super::{
    AnimationAsk, AnimationJob, AnimationSpec, Index, KEY, KeyPose, OLD, STAGING, StatePlan, listed,
};
use image::RgbaImage;

use crate::kind::KindId;
use crate::kind::animation::files::Animation;

/// The job for the change `ask` of the part `slot` of a `kind` item, as
/// `spec` declares it, from its index `existing`: the states and frames
/// it has, or why it can't be changed.
pub(super) fn plan(
    (kind, slot): (&KindId, &str),
    spec: &AnimationSpec,
    ask: &AnimationAsk,
    existing: Option<&Index>,
) -> Result<AnimationJob, String> {
    if ask.missing {
        return Err(
            "`change` redraws the frames the part has, and `missing` draws the ones it \
             lacks: ask for one or the other"
                .to_owned(),
        );
    }
    let has: Vec<(&str, u32)> = existing
        .into_iter()
        .flat_map(|index| &index.states)
        .filter(|state| !state.frames.is_empty())
        .map(|state| (state.name.as_str(), state.frames.len() as u32))
        .collect();
    if has.is_empty() {
        return Err("the part has no frames to change yet: make it, without `change`".to_owned());
    }
    let asked: Vec<String> = match &ask.state {
        Some(name) => vec![name.clone()],
        None => ask.states.clone(),
    };
    if ask.frame.is_some() && ask.state.is_none() {
        return Err("say which state's frame to change, with its frame".to_owned());
    }
    if let Some(name) = asked
        .iter()
        .find(|name| has.iter().all(|(had, _)| had != name))
    {
        let known: Vec<&str> = has.iter().map(|(name, _)| *name).collect();
        return Err(format!(
            "the part has no frames of {name:?} to change: its states are {}",
            known.join(", ")
        ));
    }
    let mut states = Vec::new();
    for (name, count) in has {
        if !asked.is_empty() && !asked.iter().any(|asked| asked == name) {
            continue;
        }
        let frames = match ask.frame {
            None => (1..=count).collect(),
            Some(frame) if (1..=count).contains(&frame) => vec![frame],
            Some(frame) => {
                return Err(format!(
                    "{name} has frames 1 to {count}, so it has no frame {frame}"
                ));
            }
        };
        states.push(StatePlan {
            name: name.to_owned(),
            frames,
            count,
            poses: Vec::new(),
        });
    }
    let narrowed = !asked.is_empty();
    Ok(AnimationJob {
        kind: kind.clone(),
        slot: slot.to_owned(),
        frame_size: spec.frame_size.clone(),
        key: match narrowed {
            true => KeyPose::Keep,
            false => KeyPose::Draw,
        },
        states,
        ambiguous: false,
        rules: String::new(),
        key_missing: existing.is_none_or(|index| index.key.is_none()),
        redraw: ask.redraw.clone(),
        change: true,
        enlarged: BTreeMap::new(),
        backdrop: String::new(),
    })
}

impl AnimationJob {
    /// Where frame `n` of `state`, as the part has it, is put for a change
    /// to redraw it from.
    #[must_use]
    pub fn had(state: &str, n: u32) -> String {
        format!("{STAGING}/{OLD}/{state}-{n}.png")
    }

    /// Where the key pose a change redraws first is put: the part's own,
    /// else its first frame.
    #[must_use]
    pub fn had_key() -> String {
        format!("{STAGING}/{OLD}/{KEY}")
    }

    /// Whether each frame a change draws keeps to a key pose: one it draws
    /// first, or the part's own, kept; not one narrowed to a state of a
    /// part with no key pose.
    #[must_use]
    pub fn keyed(&self) -> bool {
        self.key == KeyPose::Draw || !self.key_missing
    }

    /// The seeds of a change, from the part's `animation`: the key pose
    /// it redraws (its own, else its first frame) or keeps, and each frame
    /// it redraws, as the part has it ([`AnimationJob::seeds`] enlarges
    /// them).
    pub(super) fn change_seeds<'a>(
        &self,
        animation: &'a Animation,
    ) -> Vec<(String, &'a RgbaImage)> {
        let mut seeds = Vec::new();
        let first = || {
            animation
                .states
                .iter()
                .find_map(|state| state.frames.first())
        };
        match self.key {
            KeyPose::Draw => {
                let from = animation.key.as_ref().or_else(first);
                seeds.extend(from.map(|from| (Self::had_key(), from)));
            }
            KeyPose::Keep => {
                let kept = animation.key.as_ref();
                seeds.extend(kept.map(|key| (format!("{STAGING}/{KEY}"), key)));
            }
        }
        for plan in &self.states {
            let strip = animation
                .states
                .iter()
                .find(|strip| strip.name == plan.name);
            let frames = strip
                .map(|strip| strip.frames.as_slice())
                .unwrap_or_default();
            for n in &plan.frames {
                let had = frames.get(*n as usize - 1);
                seeds.extend(had.map(|frame| (Self::had(&plan.name, *n), frame)));
            }
        }
        seeds
    }

    /// The brief of a change, after its first line `text`: what the key
    /// pose and each frame are redrawn from, and the files to hand back.
    pub(super) fn change_brief(&self, mut text: String) -> String {
        text.push_str(
            "A change of what the part has: redraw each picture below from the one it has, \
             with the change `task` asks for and nothing else.\n",
        );
        let _ = match (self.key, self.key_missing) {
            (KeyPose::Draw, missing) => writeln!(
                text,
                "Key pose: redraw {} at {} first, with the change, then save it as \
                 {STAGING}/{KEY}. Every frame keeps to it.",
                match missing {
                    true => "the part's first frame (it has no key pose)",
                    false => "the one",
                },
                Self::had_key()
            ),
            (KeyPose::Keep, false) => writeln!(
                text,
                "Key pose: keep the one at {STAGING}/{KEY} as it is; every frame keeps to it."
            ),
            (KeyPose::Keep, true) => writeln!(
                text,
                "Key pose: the part has none, so each frame is redrawn from its own alone."
            ),
        };
        for state in &self.states {
            let _ = writeln!(
                text,
                "State {}: frames {} of {}.",
                state.name,
                listed(&state.frames),
                state.count
            );
            for n in &state.frames {
                let _ = writeln!(
                    text,
                    "- frame {n}: as it is at {}, the same pose, size and place, with the \
                     change; save it as {}",
                    Self::had(&state.name, *n),
                    Self::staged(&state.name, *n)
                );
            }
        }
        text.push_str(match (self.key, self.key_missing) {
            (KeyPose::Draw, _) => {
                "Draw each frame from the frame it has and the new key pose, which has the \
                 change, on the same plain background, so the frames still play as they did."
            }
            (KeyPose::Keep, false) => {
                "Draw each frame from the frame it has, in the look of the key pose as the part \
                 has it (its subject, colors and style); the change is what `task` says, and \
                 where the two differ, `task` wins. Keep the same plain background, so the \
                 frames still play as they did."
            }
            (KeyPose::Keep, true) => {
                "Draw each frame from the frame it has alone, on the same plain background, so \
                 the frames still play as they did."
            }
        });
        text.push_str(" Never a sheet or several frames in one picture.");
        text
    }
}

#[cfg(test)]
mod tests;
