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

use panel_spec::contract::sprite::{self, SpriteSpec};
use serde::{Deserialize, Serialize};
use serde_json::Value;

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
    /// Frames per second, the contract's default
    /// ([`sprite::DEFAULT_FPS`]) when left out.
    #[serde(default = "default_fps")]
    pub fps: u32,
    /// How the frames are kept.
    #[serde(default)]
    pub storage: AnimationStorage,
    /// The states, in the order they are listed in.
    pub states: Vec<AnimationState>,
}

fn default_fps() -> u32 {
    sprite::DEFAULT_FPS
}

impl AnimationSpec {
    /// The animation the resolved `sprite_animation@1` spec `spec`
    /// ([`panel_spec::contract::resolve`]) declares; `None` when it is not
    /// one.
    #[must_use]
    pub fn of(spec: &Value) -> Option<Self> {
        SpriteSpec::of(spec).map(|sprite| Self::from_sprite(&sprite))
    }

    /// `sprite`, as the frames' jobs and files take it.
    #[must_use]
    pub fn from_sprite(sprite: &SpriteSpec) -> Self {
        Self {
            frame_size: sprite.frame_size.clone(),
            fps: sprite.fps,
            storage: match sprite.storage.as_str() {
                "frames" => AnimationStorage::Frames,
                _ => AnimationStorage::Sheet,
            },
            states: sprite
                .states
                .iter()
                .map(|state| AnimationState {
                    name: state.name.clone(),
                    frames: state.frames,
                    looping: state.looping,
                    fps: state.fps,
                })
                .collect(),
        }
    }

    /// The frame's width and height; `None` when `frame_size` is not
    /// `<width>x<height>`.
    #[must_use]
    pub fn frame_dimensions(&self) -> Option<(u32, u32)> {
        sprite::dimensions(&self.frame_size)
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
}

pub mod files;
pub mod job;

#[cfg(test)]
mod tests;
