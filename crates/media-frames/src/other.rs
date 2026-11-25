//! Every platform without a backend yet: nothing decodes.

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};

use crate::{Frame, FrameError, Joined, VideoInfo};

/// See [`crate::probe`].
pub(crate) fn probe(_path: &Path) -> Result<VideoInfo, FrameError> {
    Err(FrameError::Unsupported)
}

/// See [`crate::frame_at`].
pub(crate) fn frame_at(
    _path: &Path,
    _at_ms: u64,
    _max_size: Option<(u32, u32)>,
) -> Result<Frame, FrameError> {
    Err(FrameError::Unsupported)
}

/// See [`crate::page_count`].
pub(crate) fn page_count(_path: &Path) -> Result<u32, FrameError> {
    Err(FrameError::Unsupported)
}

/// See [`crate::page_at`].
pub(crate) fn page_at(
    _path: &Path,
    _index: u32,
    _max_size: Option<(u32, u32)>,
) -> Result<Frame, FrameError> {
    Err(FrameError::Unsupported)
}

/// See [`crate::join`].
pub(crate) fn join(
    _segments: &[PathBuf],
    _out: &Path,
    _most_ms: Option<u64>,
) -> Result<Joined, FrameError> {
    Err(FrameError::Unsupported)
}
