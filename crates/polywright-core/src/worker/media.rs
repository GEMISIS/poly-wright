//! What the worker hands the window for drawing: pictures decoded off the
//! UI thread ([`DecodedImage`]).

use std::sync::Arc;

/// An image decoded to RGBA on the worker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodedImage {
    /// Its width in pixels.
    pub width: u32,
    /// Its height in pixels.
    pub height: u32,
    /// Its pixels, four bytes each, row by row.
    pub rgba: Arc<[u8]>,
}

