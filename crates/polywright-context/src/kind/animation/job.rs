//! What making an animated part's frames takes, worked out in code before
//! a model is asked anything: a key pose (the reference every frame keeps
//! to), then each state's frames, each drawn from the key pose and the
//! frame before it, then the index ([`super::files`]).
//!
//! A dispatch asks for all of an animation, some of its states, one state,
//! or one frame of one, or only the frames its states lack, keeping the
//! frames they have ([`AnimationAsk`]); one that names no state remakes
//! the states the part has, or, when it has none yet, every state its kind
//! declares, each with exactly the frames its spec declares: the part's
//! contract holds a state to that count, so a state drawn with fewer is
//! one no view can play. Each frame's pose comes from the state's name when it is a
//! common one (a walk's contact, passing and up poses); a state named
//! otherwise leaves its poses to the planning model, which then runs as
//! open work ([`AnimationJob::ambiguous`]).
//!
//! The run hands its pictures back in a staging folder of its copy of the
//! project ([`STAGING`]): `key.png`, and `<state>-<n>.png` for frame `n`
//! (from 1). A frame redrawn alone is drawn from the frame before it,
//! which PolyWright puts there as `previous.png`, beside the key pose it
//! keeps.
//!
//! A planned state a run hands back no frame of, or fewer frames than
//! planned, is redrawn on its own, once, by PolyWright ([`Redraw`]), for
//! the frames it lacks: a redraw is never redrawn again.
//!
//! A change of what the part has ([`AnimationAsk::change`]) is planned
//! apart ([`change`]): each frame it has is redrawn from itself with the
//! change, and no pose is planned again.

use std::fmt::Write as _;

use serde::{Deserialize, Serialize};

use super::AnimationSpec;
use super::files::{Animation, Index, encode};
use crate::ids::TaskId;
use crate::kind::KindId;

/// The folder of its copy of the project a run hands its pictures back in.
pub const STAGING: &str = ".pw-animation";

/// The key pose's name in [`STAGING`].
pub const KEY: &str = "key.png";

/// The name in [`STAGING`] of the frame a frame redrawn alone is drawn
/// from.
pub const PREVIOUS: &str = "previous.png";

/// The folder in [`STAGING`] a change's pictures as the part has them are
/// put in before the run starts ([`change`]): a run's own pictures are
/// files of [`STAGING`] itself, so none of these is ever read back as a
/// picture the run drew ([`AnimationJob::unstage`]).
pub const OLD: &str = "old";

/// What a dispatch asks of an animated part.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnimationAsk {
    /// Only this state; with no `states` either, the states the part has
    /// when it has frames, every state declared when it has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
    /// Only these states, when there is no `state`: what this item asks
    /// for, such as a hero's idle and hop of a kind that also declares a
    /// walk; when empty, as `state` says.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub states: Vec<String>,
    /// Draw only the frames each state lacks, keeping the frames it has:
    /// a state short of its frames gets the rest, one with none is drawn
    /// whole, and one with them all is left as it is.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub missing: bool,
    /// Only this frame of the state, counting from 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame: Option<u32>,
    /// Change what the part has, as the task asks, rather than make it
    /// again: its key pose is redrawn from the one it has, then each frame
    /// it has from that frame, with the change and nothing else. No state
    /// or frame is added or left out; with `state` (and `frame`), only
    /// those, the rest kept as they are.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub change: bool,
    /// Set by PolyWright alone, never by a dispatch: this asks for a state
    /// another task's run left out, drawn again once.
    #[serde(skip)]
    pub redraw: Option<Redraw>,
}

/// A state another task's run handed back no frame of, drawn again on its
/// own, once. A redraw that hands back none either leaves the state
/// missing: it is never redrawn again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Redraw {
    /// The task whose run left the state out.
    pub of: TaskId,
    /// The states it left out still to redraw after this one, each in a
    /// task of its own, in turn: two redraws at once would both rewrite
    /// the part's sheet and index.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub then: Vec<String>,
}

/// Whether the key pose is drawn, or the part's own is kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KeyPose {
    /// Draw it first.
    Draw,
    /// Keep the one the part has.
    Keep,
}

/// One state's frames to draw.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatePlan {
    /// The state.
    pub name: String,
    /// The frames to draw, counting from 1, in order.
    pub frames: Vec<u32>,
    /// How many frames the state has once drawn.
    pub count: u32,
    /// Each frame's pose, in words; empty when the planning model decides
    /// them.
    pub poses: Vec<String>,
}

impl StatePlan {
    /// Whether it draws the whole state, replacing its frames.
    #[must_use]
    pub fn whole(&self) -> bool {
        self.frames.len() as u32 == self.count
    }
}

/// Making an animated part's frames.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnimationJob {
    /// The kind whose part it is.
    pub kind: KindId,
    /// The part's slot.
    pub slot: String,
    /// Every frame's size.
    pub frame_size: String,
    /// The key pose.
    pub key: KeyPose,
    /// The states to draw, in order.
    pub states: Vec<StatePlan>,
    /// Whether the poses are the planning model's to work out: a state
    /// with a name whose motion isn't a common one.
    pub ambiguous: bool,
    /// What the part's pictures must look like, in words (`pixel art,
    /// transparent background`); empty when it says nothing.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub rules: String,
    /// Whether it redraws part of an animation whose key pose is missing,
    /// so it draws a new one first, which its result says. For a change,
    /// that the part has no key pose: its new one is drawn from its first
    /// frame, or, when the key pose is kept, each frame from its own alone.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub key_missing: bool,
    /// Whether it redraws a state another task left out, once
    /// ([`Redraw`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub redraw: Option<Redraw>,
    /// Whether it changes what the part has ([`AnimationAsk::change`]):
    /// each frame is redrawn from the one the part has in its place.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub change: bool,
}

/// The poses of the common states, in order through their motion.
const POSES: [(&str, &[&str]); 10] = [
    (
        "idle",
        &[
            "standing at rest, weight centered",
            "breathing in, chest and shoulders slightly raised",
            "at rest again",
            "breathing out, shoulders slightly lowered",
        ],
    ),
    (
        "walk",
        &[
            "contact: the front foot touching down, the back foot pushing off",
            "down: weight sinking onto the front leg, knees bent",
            "passing: the back leg swinging past the standing leg",
            "up: rising onto the standing leg, the swinging foot forward",
        ],
    ),
    (
        "run",
        &[
            "push-off: the back leg extended, the body leaning forward",
            "flight: both feet off the ground, legs apart",
            "contact: the front foot landing under the body",
            "passing: the free leg tucked and swinging forward",
        ],
    ),
    (
        "jump",
        &[
            "crouch: knees bent, arms back, ready to spring",
            "launch: legs extended, leaving the ground",
            "peak: tucked at the top of the jump",
            "fall: legs reaching down for the landing",
            "land: knees bent, absorbing the landing",
        ],
    ),
    (
        "fall",
        &[
            "falling, arms up for balance",
            "falling, legs reaching down",
        ],
    ),
    (
        "attack",
        &[
            "wind-up: the weapon or arm drawn back",
            "strike: swinging forward at full reach",
            "follow-through: carried past the target",
            "recover: back to the ready stance",
        ],
    ),
    (
        "hurt",
        &[
            "recoiling from a hit, head snapped back",
            "staggering back off balance",
            "recovering balance",
        ],
    ),
    (
        "die",
        &[
            "struck, losing balance",
            "falling to the ground",
            "on the ground",
            "lying still",
        ],
    ),
    (
        "crouch",
        &["lowering, knees bending", "crouched low, ready"],
    ),
    (
        "cast",
        &[
            "gathering power, hands drawn in",
            "raising the hands, power glowing",
            "releasing the spell forward",
            "lowering the hands",
        ],
    ),
];

/// Frame `n` (from 1) of `count`'s pose in a state named `state`, when its
/// motion is a common one.
#[must_use]
pub fn pose(state: &str, n: u32, count: u32) -> Option<String> {
    let (_, poses) = POSES.iter().find(|(name, _)| *name == state)?;
    let length = poses.len() as u32;
    let at = match count <= length {
        // Fewer frames than poses: the poses evenly through the motion.
        true => (n - 1) * length / count,
        // More frames than poses: the motion again from its start.
        false => (n - 1) % length,
    };
    Some(poses[at as usize].to_owned())
}

impl AnimationJob {
    /// The job for `ask` on the part `slot` of a `kind` item, as `spec`
    /// declares it; `existing` is the part's index, when it has one. A
    /// change of what it has is planned from that alone ([`change`]).
    pub fn plan(
        (kind, slot): (&KindId, &str),
        spec: &AnimationSpec,
        ask: &AnimationAsk,
        existing: Option<&Index>,
    ) -> Result<Self, String> {
        if ask.change {
            return change::plan((kind, slot), spec, ask, existing);
        }
        let had = |name: &str| {
            existing
                .and_then(|index| index.states.iter().find(|state| state.name == name))
                .map(|state| state.frames.len() as u32)
        };
        let asked: Vec<String> = match &ask.state {
            Some(name) => vec![name.clone()],
            None => ask.states.clone(),
        };
        let unknown = asked
            .iter()
            .find(|name| spec.state(name).is_none() && had(name).is_none());
        if let Some(name) = unknown {
            let known: Vec<&str> = spec.states.iter().map(|s| s.name.as_str()).collect();
            return Err(format!(
                "the animation has no state {name:?}: its states are {}",
                known.join(", ")
            ));
        }
        // A remake of a part that has frames redraws the states it has
        // (live run 7: a frog of idle and hop gained the walk and hit its
        // kind declares for beetles); one with none yet, or one completed
        // ([`AnimationAsk::missing`]), gets every state declared.
        let had_states: Vec<String> = existing
            .filter(|_| !ask.missing)
            .map(|index| {
                index
                    .states
                    .iter()
                    .map(|state| state.name.clone())
                    .collect()
            })
            .unwrap_or_default();
        let names: Vec<String> = match (asked.is_empty(), had_states.is_empty()) {
            (false, _) => asked,
            (true, false) => had_states,
            (true, true) => spec.states.iter().map(|state| state.name.clone()).collect(),
        };
        if ask.frame.is_some() && ask.state.is_none() {
            return Err("say which state's frame to draw again, with its frame".to_owned());
        }
        let mut states = Vec::new();
        for name in names {
            let declared = spec.state(&name).map(|state| state.frames);
            let count = declared.unwrap_or_else(|| had(&name).unwrap_or(1).max(1));
            // Only what the state lacks: the frames past those it has.
            let first = match ask.missing {
                true => had(&name).unwrap_or(0) + 1,
                false => 1,
            };
            if first > count && ask.frame.is_none() {
                continue;
            }
            let frames = match ask.frame {
                None => (first..=count).collect(),
                Some(frame) => {
                    // A frame of the state as it is, which may have more or
                    // fewer frames than it declares.
                    let has = had(&name).unwrap_or(count).max(1);
                    if !(1..=has).contains(&frame) {
                        return Err(format!(
                            "{name} has frames 1 to {has}, so it has no frame {frame}"
                        ));
                    }
                    vec![frame]
                }
            };
            let count = match ask.frame {
                None => count,
                Some(_) => had(&name).unwrap_or(count).max(1),
            };
            let poses = frames
                .iter()
                .map_while(|n| pose(&name, *n, count))
                .collect();
            states.push(StatePlan {
                name,
                frames,
                count,
                poses,
            });
        }
        if states.is_empty() {
            return Err("every state asked for already has all its frames".to_owned());
        }
        // A part drawn in part keeps the key pose its other frames keep to.
        let narrowed = ask.state.is_some() || !ask.states.is_empty() || ask.missing;
        let kept = existing.is_some_and(|index| index.key.is_some());
        let key = match (narrowed, kept) {
            (true, true) => KeyPose::Keep,
            _ => KeyPose::Draw,
        };
        let ambiguous = states.iter().any(|state| state.poses.is_empty());
        Ok(Self {
            kind: kind.clone(),
            slot: slot.to_owned(),
            frame_size: spec.frame_size.clone(),
            key,
            states,
            ambiguous,
            rules: String::new(),
            key_missing: narrowed && !kept,
            redraw: ask.redraw.clone(),
            change: false,
        })
    }

    /// The part's key pose is gone after all (its file is missing): draw a
    /// new one first. A change draws none from nothing: it only notes the
    /// part has none ([`AnimationJob::key_missing`]).
    pub fn lost_key(&mut self) {
        if !self.change {
            self.key = KeyPose::Draw;
        }
        self.key_missing = true;
    }

    /// How many pictures it draws, the key pose included.
    #[must_use]
    pub fn pictures(&self) -> usize {
        let frames: usize = self.states.iter().map(|state| state.frames.len()).sum();
        frames + usize::from(self.key == KeyPose::Draw)
    }

    /// The staging file frame `n` of `state` is handed back as.
    #[must_use]
    pub fn staged(state: &str, n: u32) -> String {
        format!("{STAGING}/{state}-{n}.png")
    }

    /// What a staging file's `path` holds: the key pose (`None`), or frame
    /// `n` of a state; `None` for anything else, a file in a folder of it
    /// among them ([`OLD`]).
    #[must_use]
    pub fn unstage(path: &str) -> Option<Option<(String, u32)>> {
        let name = path.strip_prefix(STAGING)?.strip_prefix('/')?;
        if name.contains('/') {
            return None;
        }
        if name == KEY {
            return Some(None);
        }
        let (state, n) = name.strip_suffix(".png")?.rsplit_once('-')?;
        let n = n.parse().ok().filter(|n| *n > 0)?;
        Some(Some((state.to_owned(), n)))
    }

    /// The files to put in the run's staging folder before it starts,
    /// from the part's `animation`: the key pose it keeps, and, for a frame
    /// redrawn alone, the frame before it (the state's last, before its
    /// first). For a change, what it has instead ([`change`]).
    #[must_use]
    pub fn seeds(&self, animation: &Animation) -> Vec<(String, Vec<u8>)> {
        if self.change {
            return self.change_seeds(animation);
        }
        let mut seeds = Vec::new();
        if self.key == KeyPose::Keep
            && let Some(key) = &animation.key
        {
            seeds.push((format!("{STAGING}/{KEY}"), encode(key)));
        }
        let single = self.states.iter().find(|state| !state.whole());
        let before = single.and_then(|plan| {
            let frames = &animation
                .states
                .iter()
                .find(|s| s.name == plan.name)?
                .frames;
            // The frame before the first drawn: the state's last before
            // its first, and never the frame drawn itself.
            let (length, first) = (frames.len(), plan.frames[0] as usize);
            let before = (first + length).saturating_sub(2).checked_rem(length)?;
            (before + 1 != first).then(|| &frames[before])
        });
        if let Some(frame) = before {
            seeds.push((format!("{STAGING}/{PREVIOUS}"), encode(frame)));
        }
        seeds
    }

    /// The brief's first line: the part, and every frame's size and rules.
    fn head(&self) -> String {
        let rules = &self.rules;
        format!(
            "Animated part {} of a {} item: every frame is {} pixels{}.\n",
            self.slot,
            self.kind,
            self.frame_size,
            match rules.is_empty() {
                true => String::new(),
                false => format!(", kept as {rules}"),
            }
        )
    }

    /// What the run is told about the job: what to draw, each frame's
    /// pose, and the files to hand back. A change says what each picture
    /// is redrawn from instead ([`change`]).
    #[must_use]
    pub fn brief(&self) -> String {
        let mut text = self.head();
        if self.change {
            return self.change_brief(text);
        }
        let _ = match self.key {
            KeyPose::Draw => writeln!(
                text,
                "Key pose: {}draw it first, the subject whole in a neutral pose, then save it \
                 as {STAGING}/{KEY}. Every frame keeps to it.",
                match self.key_missing {
                    true => "the part has none, so ",
                    false => "",
                }
            ),
            KeyPose::Keep => writeln!(
                text,
                "Key pose: keep the one at {STAGING}/{KEY}; every frame keeps to it."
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
            for (n, at) in state.frames.iter().zip(0..) {
                let pose = state
                    .poses
                    .get(at)
                    .map_or("your pose for this point of the motion", String::as_str);
                let _ = writeln!(
                    text,
                    "- frame {n}: {pose}; save it as {}",
                    Self::staged(&state.name, *n)
                );
            }
            if !state.whole() {
                let _ = writeln!(
                    text,
                    "  Redraw it alone, from the key pose and {STAGING}/{PREVIOUS} (the frame \
                     before it), so it fits between its neighbours."
                );
            }
        }
        text.push_str(
            "Draw each frame from the key pose and the frame before it, on the same plain \
             background, the subject the same size and place, so the frames play as one \
             motion. Never a sheet or several frames in one picture.",
        );
        text
    }
}

/// `frames` in words: `1-4`, or `2`.
pub(super) fn listed(frames: &[u32]) -> String {
    let first = frames.first().copied().unwrap_or_default();
    let last = frames.last().copied().unwrap_or_default();
    match first == last {
        true => first.to_string(),
        false => format!("{first}-{last}"),
    }
}

pub mod change;

#[cfg(test)]
mod tests;
