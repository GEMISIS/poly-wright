//! Animated parts: a part that holds a set of named animation states.
//!
//! A part declares `animation` when its picture moves, such as a
//! character's sprite: each state (`idle`, `walk`, `jump`, `attack`) is an
//! ordered run of frames played at an fps, all at one frame size. How the
//! frames are kept is the declaration's `storage`: one sprite sheet with a
//! JSON index naming each state's frames, or a folder of frame files. This
//! is the data model and its checks; making and editing the frames is done
//! elsewhere.
//!
//! ```toml
//! [[parts]]
//! name = "sprite"
//! accepts = ["image/*"]
//!
//! [parts.animation]
//! frame_size = "64x64"
//! fps = 8
//! storage = "sheet"
//! states = [{ name = "idle", frames = 4 }, { name = "walk", frames = 6 }]
//! ```

use panel_spec::path::is_node_id;
use serde::{Deserialize, Serialize};

use super::ImageSpec;

/// The most states a part declares.
pub const MAX_STATES: usize = 32;
/// The most frames one state has.
pub const MAX_FRAMES: u32 = 64;
/// The fastest an animation plays, in frames per second.
pub const MAX_FPS: u32 = 60;
/// The fps a declaration has when it names none.
pub const DEFAULT_FPS: u32 = 8;

/// How an animated part's frames are kept.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AnimationStorage {
    /// One sprite sheet picture, and a JSON index saying where each
    /// state's frames are in it.
    #[default]
    Sheet,
    /// A folder of frame pictures, one file per frame, named by state and
    /// number.
    Frames,
}

/// One named state of an animation, such as `walk`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnimationState {
    /// Its name, unique within the part, such as `idle`.
    pub name: String,
    /// How many frames it has, in order.
    pub frames: u32,
    /// Whether it plays over and over; a state such as `attack` plays
    /// once.
    #[serde(default = "looping_by_default", rename = "loop")]
    pub looping: bool,
    /// Its own fps, when it differs from the part's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fps: Option<u32>,
}

fn looping_by_default() -> bool {
    true
}

/// What an animated part holds: its states, their frame size and speed,
/// and how the frames are kept.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnimationSpec {
    /// The size of every frame, `<width>x<height>` in pixels, such as
    /// `64x64`.
    pub frame_size: String,
    /// Frames per second, [`DEFAULT_FPS`] when left out.
    #[serde(default = "default_fps")]
    pub fps: u32,
    /// How the frames are kept.
    #[serde(default)]
    pub storage: AnimationStorage,
    /// The states, in the order they are listed in.
    pub states: Vec<AnimationState>,
}

fn default_fps() -> u32 {
    DEFAULT_FPS
}

impl AnimationSpec {
    /// The frame's width and height; `None` when `frame_size` is not
    /// `<width>x<height>`.
    #[must_use]
    pub fn frame_dimensions(&self) -> Option<(u32, u32)> {
        ImageSpec {
            size: Some(self.frame_size.clone()),
            ..ImageSpec::default()
        }
        .dimensions()
    }

    /// The state named `name`.
    #[must_use]
    pub fn state(&self, name: &str) -> Option<&AnimationState> {
        self.states.iter().find(|state| state.name == name)
    }

    /// The fps `state` plays at.
    #[must_use]
    pub fn fps_of(&self, state: &AnimationState) -> u32 {
        state.fps.unwrap_or(self.fps)
    }

    /// The states `text` names, in the order they are declared: whole
    /// words, any case, a `-` or `_` in a name read as a space (`walk-left`
    /// is named by "walk left"). What an item asks of a part declared for
    /// many items, such as a hero's "idle and hop" of a kind whose
    /// characters also walk; empty when it names none.
    #[must_use]
    pub fn named_in(&self, text: &str) -> Vec<String> {
        let words = |text: &str| -> Vec<String> {
            text.split(|c: char| !c.is_alphanumeric())
                .filter(|word| !word.is_empty())
                .map(str::to_lowercase)
                .collect()
        };
        let said = words(text);
        self.states
            .iter()
            .filter(|state| {
                let name = words(&state.name);
                said.windows(name.len()).any(|run| run == name.as_slice())
            })
            .map(|state| state.name.clone())
            .collect()
    }

    /// How many frames the whole animation has.
    #[must_use]
    pub fn total_frames(&self) -> u32 {
        self.states.iter().map(|state| state.frames).sum()
    }

    /// The declaration in words, such as "idle 4, walk 6 frames, 64x64,
    /// 8 fps, one sprite sheet with an index".
    #[must_use]
    pub fn describe(&self) -> String {
        let states: Vec<String> = self
            .states
            .iter()
            .map(|state| format!("{} {}", state.name, state.frames))
            .collect();
        let kept = match self.storage {
            AnimationStorage::Sheet => "one sprite sheet with a JSON index",
            AnimationStorage::Frames => "a folder of frames",
        };
        format!(
            "{} frames, {}, {} fps, {kept}",
            states.join(", "),
            self.frame_size,
            self.fps
        )
    }

    /// `Err` saying what is wrong with the declaration on the part `slot`,
    /// which takes `accepts`.
    pub(crate) fn check(&self, slot: &str, accepts: &[String]) -> Result<(), String> {
        let wrong = |why: String| Err(format!("its part {slot:?} is animated, but {why}"));
        if self.frame_dimensions().is_none() {
            return wrong(format!(
                "its frame size {:?} is not <width>x<height> in pixels, such as \"64x64\"",
                self.frame_size
            ));
        }
        if !(1..=MAX_FPS).contains(&self.fps) {
            return wrong(format!("its fps {} is not from 1 to {MAX_FPS}", self.fps));
        }
        if self.states.is_empty() {
            return wrong("it names no states, such as idle and walk".to_owned());
        }
        if self.states.len() > MAX_STATES {
            return wrong(format!("it has more than {MAX_STATES} states"));
        }
        let pictures = accepts
            .iter()
            .all(|pattern| pattern.trim().to_ascii_lowercase().starts_with("image/"));
        if !pictures {
            return wrong("it does not take only pictures: accept image/*".to_owned());
        }
        for (at, state) in self.states.iter().enumerate() {
            if !is_node_id(&state.name) {
                return wrong(format!(
                    "the state {:?} needs a name of lowercase letters, digits, \"-\" and \"_\"",
                    state.name
                ));
            }
            if self.states[..at]
                .iter()
                .any(|other| other.name == state.name)
            {
                return wrong(format!("two states are named {:?}", state.name));
            }
            if !(1..=MAX_FRAMES).contains(&state.frames) {
                return wrong(format!(
                    "the state {:?} has {} frames, not 1 to {MAX_FRAMES}",
                    state.name, state.frames
                ));
            }
            if state.fps.is_some_and(|fps| !(1..=MAX_FPS).contains(&fps)) {
                return wrong(format!(
                    "the state {:?} has an fps outside 1 to {MAX_FPS}",
                    state.name
                ));
            }
        }
        Ok(())
    }
}

pub mod files;
pub mod job;

#[cfg(test)]
mod tests;
