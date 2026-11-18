//! `audio@1` and `video@1`: a sound and a clip, held to the length (and a
//! clip's size) their specs say.
//!
//! A clip model makes the length it makes, whatever the brief says, so a
//! length is held within [`SECONDS_TOLERANCE`] of it ([`band`]) rather
//! than exactly: a spec's `seconds` is "about how long", and a file a
//! tenth off is the same sound to a listener. Whether a sound
//! loops seamlessly is heard, not measured, so it is checked by the agent
//! that made it; [`not_a_loop`] is the one shape that problem has.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{ContractError, Off};

/// How far, as a fraction of a spec's `seconds`, a sound or clip may run
/// off it and still hold to it. A model that takes the length from its
/// prompt does not hit it: one made 83.6 s of a 90 s spec, then 93.6 s when
/// told the exact window. A clip model makes one fixed length whatever it
/// is asked, and that varies from take to take (a 30.4 s clip model made
/// 30.8 s the next time). So a fixed margin can't hold against either,
/// while a proportion scales with the length: 10% admits 81-99 s of a 90 s
/// spec and 27-33 s of a 30 s one, and still refuses a different length
/// (30 s or 60 s for a 90 s spec).
pub const SECONDS_TOLERANCE: f64 = 0.10;

/// The least, in seconds, the tolerance is allowed to shrink to, so a
/// very short sound (10% of 0.2 s is 20 ms) isn't held to
/// milliseconds: a codec rounds a length to its frame (a 26 ms MP3 frame),
/// so about two frames either way is the least that is the same sound.
pub const SECONDS_FLOOR: f64 = 0.05;

/// [`SECONDS_TOLERANCE`] as a percent, read cleanly: `10`, not
/// `10.000000000000002`.
pub fn tolerance_percent() -> String {
    format!("{}", (SECONDS_TOLERANCE * 1000.0).round() / 10.0)
}

/// The lengths, in seconds, a spec of `seconds` admits: the shortest and
/// the longest. The one place the tolerance's arithmetic lives.
pub fn band(seconds: f64) -> (f64, f64) {
    let margin = (seconds * SECONDS_TOLERANCE).max(SECONDS_FLOOR);
    (seconds - margin, seconds + margin)
}

/// Whether a file of `made` seconds holds to a spec of `spec_seconds`.
pub fn within(spec_seconds: f64, made: f64) -> bool {
    let (least, most) = band(spec_seconds);
    (least..=most).contains(&made)
}

/// The tolerance as the contract's own words say it, for a spec's
/// description: what is admitted of `seconds` is [`band`].
pub fn tolerance_words() -> String {
    format!(
        "A made file within {}% of it (at least {} s either way) holds to it.",
        tolerance_percent(),
        SECONDS_FLOOR
    )
}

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
/// to `want`: nothing when it is [`within`] it. The range admitted is one
/// unbroken run of text (a no-break space before its unit), so a line
/// wrapping it never splits it.
fn check_length(what: &str, seconds: f64, want: f64) -> Vec<ContractError> {
    match within(want, seconds) {
        true => Vec::new(),
        false => {
            let (least, most) = band(want);
            vec![
                ContractError::new(
                    "",
                    format!(
                        "a {what} of about {want} s (within {}%, {least:.1}-{most:.1}\u{a0}s)",
                        tolerance_percent()
                    ),
                    format!("one of {seconds:.1} s"),
                )
                .fix("make it again at the spec's length")
                .held_by(&["seconds"])
                .off(match seconds < least {
                    true => Off::Under,
                    false => Off::Over,
                }),
            ]
        }
    }
}

/// What is wrong with a sound that runs `seconds` held to `spec`.
pub(super) fn check_sound(spec: &AudioSpec, seconds: f64) -> Vec<ContractError> {
    spec.seconds
        .map(|want| check_length("sound", seconds, want))
        .unwrap_or_default()
}

/// What is wrong with a clip of `size` that runs `seconds` held to `spec`:
/// its size exactly, its length [`within`] the tolerance.
pub(super) fn check_clip(spec: &VideoSpec, size: (u32, u32), seconds: f64) -> Vec<ContractError> {
    let mut errors = Vec::new();
    if size != spec.size() {
        errors.push(
            ContractError::new(
                "",
                format!("a clip of exactly {}x{} pixels", spec.width, spec.height),
                format!("{}x{} pixels", size.0, size.1),
            )
            .fix("make it again at the spec's size")
            .held_by(&["width", "height"]),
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
    .fix("make it again as a seamless loop")
    .held_by(&["loop"])
}
