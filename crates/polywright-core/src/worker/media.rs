//! What the worker hands the window for drawing: pictures decoded off the
//! UI thread ([`DecodedImage`]), a sound's or video's length and loudness
//! ([`TrackInfo`]), what the file page asks of a picture, sound or video
//! ([`FileAsk`], [`FileMedia`]), and the project's live previews
//! ([`PreviewSurfaces`]).

use std::fmt;
use std::path::PathBuf;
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

/// A sound's or video's file, read on the worker.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TrackInfo {
    /// How long it runs, when its file says.
    pub duration_ms: Option<u64>,
    /// Its loudness in equal spans, each 0 to 1; empty when it couldn't be
    /// read (a video, or a sound this build can't decode).
    pub peaks: Vec<f32>,
    /// The file whose sound was read, where it is on disk, when it has
    /// sound PolyWright can play: what Play plays. The window never plays
    /// a path it made up, only the one the worker read.
    pub sound: Option<PathBuf>,
}

impl TrackInfo {
    /// The loudness in `buckets` equal spans, each the loudest of the
    /// peaks it covers; `None` when there are none.
    pub fn peaks_in(&self, buckets: usize) -> Option<Vec<f32>> {
        let have = self.peaks.len();
        if have == 0 || buckets == 0 {
            return None;
        }
        let out = (0..buckets)
            .map(|at| {
                let from = (at * have / buckets).min(have - 1);
                let to = ((at + 1) * have / buckets).clamp(from + 1, have);
                self.peaks[from..to].iter().copied().fold(0.0, f32::max)
            })
            .collect();
        Some(out)
    }
}

/// What the file page asks of a picture, sound or video file it shows
/// ([`crate::Command::LoadFileMedia`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FileAsk {
    /// The picture, decoded.
    Picture,
    /// The sound's or video's length and loudness.
    Track,
    /// The video's still frame this far in, in milliseconds.
    Frame(u64),
}

/// Why a video's frames can't be shown on a computer whose build reads
/// none: the file itself may be fine.
pub const VIDEO_NOT_HERE: &str =
    "PolyWright can't show video on this computer yet. The file itself may be fine.";

/// What reading a media file for the file page gave: pixels for a picture
/// or a frame, or a sound's or video's timeline.
#[derive(Debug, Clone, PartialEq)]
pub enum FileMedia {
    /// A picture, or a video's frame.
    Image(DecodedImage),
    /// A sound's or video's length and loudness.
    Track(TrackInfo),
}

/// The project's live previews: each running app's frames, by surface id.
/// The worker sends it once, when the first preview opens; it runs in the
/// window's process, so the UI and the previews' threads share it. Equal
/// only to itself.
#[derive(Clone)]
pub struct PreviewSurfaces(pub Arc<SurfaceRegistry>);

impl fmt::Debug for PreviewSurfaces {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let open = self.0.surfaces().len();
        write!(f, "PreviewSurfaces({open} open)")
    }
}

impl PartialEq for PreviewSurfaces {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn peaks_are_taken_in_as_many_spans_as_asked() {
        let track = TrackInfo {
            duration_ms: Some(1_000),
            peaks: vec![0.1, 0.5, 0.2, 0.9],
            sound: None,
        };
        assert_eq!(track.peaks_in(2), Some(vec![0.5, 0.9]));
        let more = track.peaks_in(8).unwrap();
        assert_eq!(more.len(), 8);
        assert_eq!(more[7], 0.9);
        assert_eq!(track.peaks_in(0), None);
        assert_eq!(TrackInfo::default().peaks_in(4), None);
    }

    #[test]
    fn surfaces_are_equal_only_to_themselves() {
        let registry = Arc::new(SurfaceRegistry::new(Arc::new(|| {})));
        let one = PreviewSurfaces(Arc::clone(&registry));
        assert_eq!(one, one.clone());
        let other = PreviewSurfaces(Arc::new(SurfaceRegistry::new(Arc::new(|| {}))));
        assert_ne!(one, other);
        assert_eq!(format!("{one:?}"), "PreviewSurfaces(0 open)");
        // Their wakes do nothing here.
        registry.wake();
        other.0.wake();
    }
}
