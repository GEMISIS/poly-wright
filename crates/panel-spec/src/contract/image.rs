//! `image@1`: one still picture of an exact size.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::ContractError;

/// The largest side, in pixels, a spec asks for.
pub const MAX_SIDE: u32 = 4096;

/// An `image@1` spec, read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImageSpec {
    /// Its width in pixels.
    pub width: u32,
    /// Its height in pixels.
    pub height: u32,
    /// Whether its background is transparent.
    #[serde(default)]
    pub alpha: bool,
    /// Whether it is pixel art.
    #[serde(default)]
    pub pixel_art: bool,
}

impl ImageSpec {
    /// The spec `spec` (resolved, [`super::resolve`]) holds; `None` when it
    /// is not one.
    pub fn of(spec: &Value) -> Option<Self> {
        serde_json::from_value(spec.clone()).ok()
    }

    /// Its size, width then height.
    pub const fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }
}

/// What is wrong with a picture of `size` held to `want` (width, height):
/// nothing when it is exactly that size.
pub fn check_size(size: (u32, u32), want: (u32, u32)) -> Vec<ContractError> {
    match size == want {
        true => Vec::new(),
        false => vec![
            ContractError::new(
                "",
                format!("a picture of exactly {}x{} pixels", want.0, want.1),
                format!("{}x{} pixels", size.0, size.1),
            )
            .fix("make it again at the spec's size"),
        ],
    }
}
