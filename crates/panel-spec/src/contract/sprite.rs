//! `sprite_animation@1`: a picture that moves, kept as a JSON index and
//! the pictures it names.
//!
//! The spec says every frame's size (`frame_size`, `<width>x<height>`),
//! its speed (`fps`), which way it faces (`facing`) and its states (each a
//! name, a frame count, maybe its own fps, and whether it loops). The
//! index is the one shape every reader takes:
//!
//! ```json
//! {"frame_size": "32x32", "fps": 8, "storage": "sheet", "sheet": "hero-sprite.png",
//!  "key": "hero-sprite-key.png",
//!  "states": [{"name": "idle", "loop": true, "frames": [{"x": 0, "y": 0}, {"x": 32, "y": 0}]}]}
//! ```
//!
//! With `storage: sheet` the sheet has one row per state, in the spec's
//! order, its frames left to right: state `s`'s frame `f` is at
//! `(f * width, s * height)`. With `storage: frames` each frame names its
//! own `file` beside the index.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{ContractError, NAME_PATTERN};

/// The most states a sprite has.
pub const MAX_STATES: u32 = 32;
/// The most frames one state has.
pub const MAX_FRAMES: u32 = 64;
/// The fastest it plays, in frames per second.
pub const MAX_FPS: u32 = 60;
/// The fps when the spec says none.
pub const DEFAULT_FPS: u32 = 8;
/// The pattern a frame size matches: `<width>x<height>`.
pub const SIZE_PATTERN: &str = "^[1-9][0-9]{0,3}x[1-9][0-9]{0,3}$";

/// Which way a sprite faces as drawn.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Facing {
    /// To the right; code flips it to face left.
    #[default]
    Right,
    /// To the left.
    Left,
    /// Towards the viewer.
    Front,
    /// No way in particular (an effect, a pickup).
    None,
}

/// One state of a sprite's spec.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StateSpec {
    /// Its name, such as `idle`.
    pub name: String,
    /// How many frames it has.
    pub frames: u32,
    /// Its own fps, when it differs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fps: Option<u32>,
    /// Whether it plays over and over.
    #[serde(default = "yes", rename = "loop")]
    pub looping: bool,
}

fn yes() -> bool {
    true
}

/// A `sprite_animation@1` spec, read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpriteSpec {
    /// Every frame's size, `<width>x<height>`.
    pub frame_size: String,
    /// The fps of a state with none of its own.
    #[serde(default = "default_fps")]
    pub fps: u32,
    /// Which way it faces.
    #[serde(default)]
    pub facing: Facing,
    /// Whether its frames stand on a transparent background.
    #[serde(default = "yes")]
    pub alpha: bool,
    /// Whether it is pixel art.
    #[serde(default)]
    pub pixel_art: bool,
    /// `sheet` or `frames`.
    #[serde(default = "sheet")]
    pub storage: String,
    /// Its states, in order.
    pub states: Vec<StateSpec>,
}

fn default_fps() -> u32 {
    DEFAULT_FPS
}

fn sheet() -> String {
    "sheet".to_owned()
}

/// The spec's properties.
pub(super) fn spec_properties() -> Value {
    json!({
        "frame_size": {"type": "string", "pattern": SIZE_PATTERN,
                       "x-pattern-hint": "Use a width and height in pixels, like 32x32.",
                       "description": "Every frame's size, <width>x<height> in pixels, such as 32x32."},
        "fps": {"type": "integer", "minimum": 1, "maximum": MAX_FPS, "default": DEFAULT_FPS,
                "description": "Frames per second of a state with none of its own."},
        "facing": {"enum": ["right", "left", "front", "none"], "default": "right",
                   "description": "Which way it faces as drawn."},
        "alpha": {"type": "boolean", "default": true,
                  "description": "Whether its frames stand on a transparent background."},
        "pixel_art": {"type": "boolean", "default": false,
                      "description": "Whether it is pixel art, scaled with hard edges."},
        "storage": {"enum": ["sheet", "frames"], "default": "sheet",
                    "description": "sheet: one picture, a row per state; frames: a file per frame."},
        "states": {
            "type": "array", "minItems": 1, "maxItems": MAX_STATES,
            "description": "Its states, in sheet row order.",
            "items": {
                "type": "object",
                "required": ["name", "frames"],
                "additionalProperties": false,
                "properties": {
                    "name": {"type": "string", "pattern": NAME_PATTERN},
                    "frames": {"type": "integer", "minimum": 1, "maximum": MAX_FRAMES},
                    "fps": {"type": "integer", "minimum": 1, "maximum": MAX_FPS,
                            crate::schema::INHERITS_MARK: "fps",
                            "description": "Its own frames per second; the sprite's when left empty."},
                    "loop": {"type": "boolean", "default": true},
                },
            },
        },
    })
}

/// The index's schema.
pub(super) fn index_schema() -> Value {
    json!({
        "type": "object",
        "required": ["frame_size", "fps", "states"],
        "properties": {
            "frame_size": {"type": "string", "pattern": SIZE_PATTERN},
            "fps": {"type": "integer", "minimum": 1, "maximum": MAX_FPS},
            "storage": {"enum": ["sheet", "frames"]},
            "sheet": {"type": "string"},
            "key": {"type": "string"},
            "states": {
                "type": "array",
                "items": {
                    "type": "object",
                    "required": ["name", "frames"],
                    "properties": {
                        "name": {"type": "string"},
                        "fps": {"type": "integer", "minimum": 1, "maximum": MAX_FPS},
                        "loop": {"type": "boolean"},
                        "frames": {"type": "array", "items": {
                            "type": "object",
                            "anyOf": [{"required": ["x", "y"]}, {"required": ["file"]}],
                            "properties": {
                                "x": {"type": "integer", "minimum": 0},
                                "y": {"type": "integer", "minimum": 0},
                                "file": {"type": "string"},
                            },
                        }},
                    },
                },
            },
        },
    })
}

/// The rules no schema says: each state named once.
pub(super) fn check_spec(spec: &Value) -> Vec<ContractError> {
    let names: Vec<&str> = spec["states"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|state| state["name"].as_str())
        .collect();
    names
        .iter()
        .enumerate()
        .filter(|(at, name)| names[..*at].contains(name))
        .map(|(at, name)| {
            ContractError::new(
                &format!("/states/{at}/name"),
                "a name no other state has",
                format!("{name:?} again"),
            )
            .fix("give each state its own name")
        })
        .collect()
}

/// `<width>x<height>` as numbers.
pub fn dimensions(size: &str) -> Option<(u32, u32)> {
    let (width, height) = size.split_once(['x', 'X'])?;
    let side = |text: &str| text.trim().parse::<u32>().ok().filter(|side| *side > 0);
    Some((side(width)?, side(height)?))
}

impl SpriteSpec {
    /// The spec `spec` (resolved) holds; `None` when it is not one.
    pub fn of(spec: &Value) -> Option<Self> {
        serde_json::from_value::<Self>(spec.clone())
            .ok()
            .filter(|sprite| sprite.frame().is_some())
    }

    /// The frame's width and height.
    pub fn frame(&self) -> Option<(u32, u32)> {
        dimensions(&self.frame_size)
    }

    /// The sheet's size: the longest state's frames across, a row per state.
    pub fn sheet_size(&self) -> Option<(u32, u32)> {
        let (width, height) = self.frame()?;
        let most = self.states.iter().map(|state| state.frames).max()?;
        let rows = u32::try_from(self.states.len()).unwrap_or(u32::MAX);
        Some((most * width, rows * height))
    }
}

/// What is wrong with a sheet picture of `size` held to `spec`: nothing
/// when it is exactly the sheet's grid, a row per state, the longest
/// state's frames across.
pub(super) fn check_sheet(size: (u32, u32), spec: &SpriteSpec) -> Vec<ContractError> {
    let want = spec.sheet_size().unwrap_or((1, 1));
    match size == want {
        true => Vec::new(),
        false => vec![
            ContractError::new(
                "",
                format!(
                    "a sheet of exactly {}x{} pixels: {} states of {} frames, each {}",
                    want.0,
                    want.1,
                    spec.states.len(),
                    spec.states.iter().map(|s| s.frames).max().unwrap_or(0),
                    spec.frame_size
                ),
                format!("{}x{} pixels", size.0, size.1),
            )
            .fix("make the sprite again: a row per state, its frames left to right")
            .held_by(&["frame_size", "states"]),
        ],
    }
}

/// What is wrong with the index `doc` of a sprite held to `spec`, whose
/// sheet is `sheet` pixels when it has one: the schema, the frame size,
/// its states (the spec's, by name and frame count, in order), and every
/// frame inside the sheet.
pub(super) fn check_index(
    doc: &Value,
    spec: &SpriteSpec,
    sheet: Option<(u32, u32)>,
) -> Vec<ContractError> {
    let schema = index_schema();
    let mut errors = super::from_schema(crate::schema::validate(&schema, doc), doc);
    if !errors.is_empty() {
        return errors;
    }
    if doc["frame_size"].as_str() != Some(spec.frame_size.as_str()) {
        errors.push(
            ContractError::new(
                "/frame_size",
                format!("the spec's frame size {}", spec.frame_size),
                crate::pointer::describe(&doc["frame_size"]),
            )
            .fix("make the sprite again at the spec's frame size")
            .held_by(&["frame_size"]),
        );
    }
    let states = doc["states"].as_array().map_or(&[][..], Vec::as_slice);
    let names: Vec<&str> = states.iter().filter_map(|s| s["name"].as_str()).collect();
    let want: Vec<&str> = spec.states.iter().map(|s| s.name.as_str()).collect();
    if names != want {
        errors.push(
            ContractError::new(
                "/states",
                format!("the states {}", want.join(", ")),
                names.join(", "),
            )
            .fix("make the sprite's states as its spec lists them")
            .held_by(&["states"]),
        );
    }
    let (fw, fh) = spec.frame().unwrap_or((1, 1));
    for (at, state) in states.iter().enumerate() {
        let frames = state["frames"].as_array().map_or(&[][..], Vec::as_slice);
        if let Some(declared) = spec
            .states
            .iter()
            .find(|s| Some(s.name.as_str()) == state["name"].as_str())
            && frames.len() != declared.frames as usize
        {
            errors.push(
                ContractError::new(
                    &format!("/states/{at}/frames"),
                    format!("{} frames", declared.frames),
                    format!("{} frames", frames.len()),
                )
                .held_by(&["states"]),
            );
        }
        let Some((width, height)) = sheet else {
            continue;
        };
        for (n, frame) in frames.iter().enumerate() {
            let (Some(x), Some(y)) = (frame["x"].as_u64(), frame["y"].as_u64()) else {
                continue;
            };
            let fits =
                x + u64::from(fw) <= u64::from(width) && y + u64::from(fh) <= u64::from(height);
            if !fits {
                errors.push(ContractError::new(
                    &format!("/states/{at}/frames/{n}"),
                    format!("a {fw}x{fh} frame inside the {width}x{height} sheet"),
                    format!("one at {x},{y}"),
                ));
            }
        }
    }
    errors
}
