//! `audio@1` and `video@1`: a sound and a clip, held to the length (and a
//! clip's size) their specs say.
//!
//! A clip model makes the length it makes, whatever the brief says, so a
//! length is held within [`SECONDS_TOLERANCE`] rather than exactly: a
//! spec's `seconds` is "about how long", and a file a few hundred
//! milliseconds off is the same sound to a listener. Whether a sound
//! loops seamlessly is heard, not measured, so it is checked by the agent
//! that made it; [`not_a_loop`] is the one shape that problem has.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::ContractError;

/// How far, in seconds, a sound or clip may run off its spec's `seconds`
/// and still hold to it. A codec rounds a length to its frame (a 26 ms
/// MP3 frame, a 21 ms AAC one) and an encoder pads it by about a tenth of
/// a second, so a 60 s request answered with 60.4 s is the sound asked
/// for; 61 s is a different length, so the tolerance stays under a
/// second.
pub const SECONDS_TOLERANCE: f64 = 0.5;

/// An `audio@1` spec, read.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct AudioSpec {
    /// About how long it lasts, when the spec says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seconds: Option<f64>,
    /// Whether it loops seamlessly.
    #[serde(default, rename = "loop")]
    pub looping: bool,
}

impl AudioSpec {
    /// The spec `spec` (resolved, [`super::resolve`]) holds; `None` when it
    /// is not one.
    pub fn of(spec: &Value) -> Option<Self> {
        serde_json::from_value(spec.clone()).ok()
    }
}

/// A `video@1` spec, read.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct VideoSpec {
    /// Its width in pixels.
    pub width: u32,
    /// Its height in pixels.
    pub height: u32,
    /// About how long it lasts, when the spec says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seconds: Option<f64>,
}

impl VideoSpec {
    /// The spec `spec` (resolved) holds; `None` when it is not one.
    pub fn of(spec: &Value) -> Option<Self> {
        serde_json::from_value(spec.clone()).ok()
    }

    /// Its size, width then height.
    pub const fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }
}

/// What is wrong with a `what` (a sound, a clip) that runs `seconds` held
/// to `want`: nothing when it is within [`SECONDS_TOLERANCE`].
fn check_length(what: &str, seconds: f64, want: f64) -> Vec<ContractError> {
    match (seconds - want).abs() <= SECONDS_TOLERANCE {
        true => Vec::new(),
        false => vec![
            ContractError::new(
                "",
                format!("a {what} of about {want} s (within {SECONDS_TOLERANCE} s)"),
                format!("one of {seconds:.1} s"),
            )
            .fix("make it again at the spec's length, or change the spec's seconds"),
        ],
    }
}

/// What is wrong with a sound that runs `seconds` held to `spec`.
pub(super) fn check_sound(spec: &AudioSpec, seconds: f64) -> Vec<ContractError> {
    spec.seconds
        .map(|want| check_length("sound", seconds, want))
        .unwrap_or_default()
}

/// What is wrong with a clip of `size` that runs `seconds` held to `spec`:
/// its size exactly, its length within [`SECONDS_TOLERANCE`].
pub(super) fn check_clip(spec: &VideoSpec, size: (u32, u32), seconds: f64) -> Vec<ContractError> {
    let mut errors = Vec::new();
    if size != spec.size() {
        errors.push(
            ContractError::new(
                "",
                format!("a clip of exactly {}x{} pixels", spec.width, spec.height),
                format!("{}x{} pixels", size.0, size.1),
            )
            .fix("make it again at the spec's size"),
        );
    }
    if let Some(want) = spec.seconds {
        errors.extend(check_length("clip", seconds, want));
    }
    errors
}

/// The problem with a sound whose spec says it loops and that doesn't: the
/// agent that made it hears whether its end meets its start, and says so
/// in this shape.
pub fn not_a_loop() -> ContractError {
    ContractError::new(
        "",
        "a sound that loops seamlessly, as its spec says",
        "one whose end doesn't meet its start",
    )
    .fix("make it again as a seamless loop, or set the spec's loop to false")
}
