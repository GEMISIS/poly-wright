//! What the worker hands the window for drawing: pictures decoded off the
//! UI thread ([`DecodedImage`]) and the live app views' shared registry
//! ([`PipeSurfaces`]).

use std::fmt;
use std::sync::Arc;

use pipeui_surface::SurfaceRegistry;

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

/// The project window's live app views: each one's frames and fast path,
/// by surface id. The service sends it once, when its panel host starts;
/// the worker runs in the window's process, so the UI and the views'
/// threads share it. Equal only to itself.
#[derive(Clone)]
pub struct PipeSurfaces(pub Arc<SurfaceRegistry>);

impl fmt::Debug for PipeSurfaces {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let open = self.0.surfaces().len();
        write!(f, "PipeSurfaces({open} open)")
    }
}

impl PartialEq for PipeSurfaces {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[cfg(test)]
mod tests;
