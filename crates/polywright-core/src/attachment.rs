//! What the user adds to a message before sending it: pictures, clips,
//! sounds, 3D models or any other file, dropped into the composer from the
//! Finder or pasted from the clipboard.
//!
//! The window never reads, hashes or decodes one itself. It hands the
//! worker an [`AttachmentSource`] ([`crate::Command::StageAttachment`]); the
//! worker keeps the bytes in the project's blob cache and answers with a
//! [`StagedAttachment`], Leviath's reference to them, and a picture to show
//! for an image. Sending the message turns each staged attachment into an
//! `attachment` item ([`crate::kind::ATTACHMENT`]) the message names
//! ([`crate::conversation::Attachment`]).

use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;

use leviath_core::mime::BlobRef;
use pipeui_core::path::ProjectPath;
use serde::{Deserialize, Serialize};

/// The largest file one attachment may be, in bytes.
pub const MAX_ATTACHMENT_BYTES: u64 = 200 * 1024 * 1024;

/// Where an attachment's bytes come from.
#[derive(Clone, PartialEq, Eq)]
pub enum AttachmentSource {
    /// A file on this machine, such as one dropped from the Finder.
    File(PathBuf),
    /// A picture pasted from the clipboard, as pixels: four bytes each
    /// (red, green, blue, alpha), row by row. Kept as a PNG.
    Pixels {
        /// Its width, in pixels.
        width: u32,
        /// Its height, in pixels.
        height: u32,
        /// Its pixels.
        rgba: Arc<[u8]>,
    },
    /// Bytes with a name, such as a dropped file the system handed over
    /// without a path.
    Bytes {
        /// The name to show, such as `sketch.png`.
        name: String,
        /// The bytes.
        bytes: Arc<[u8]>,
    },
}

impl fmt::Debug for AttachmentSource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::File(path) => f.debug_tuple("File").field(path).finish(),
            Self::Pixels { width, height, .. } => write!(f, "Pixels({width}x{height})"),
            Self::Bytes { name, bytes } => write!(f, "Bytes({name:?}, {} bytes)", bytes.len()),
        }
    }
}

/// An attachment the worker has kept, ready to send with a message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StagedAttachment {
    /// The name to show, such as the dropped file's.
    pub name: String,
    /// Where its bytes are kept: the blob cache's file for them.
    pub path: ProjectPath,
    /// Leviath's reference to its bytes: their SHA-256, type, size, and
    /// what probes read of them.
    pub blob: BlobRef,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_source_never_prints_its_bytes() {
        let file = AttachmentSource::File(PathBuf::from("/tmp/cat.png"));
        assert_eq!(format!("{file:?}"), "File(\"/tmp/cat.png\")");
        let pixels = AttachmentSource::Pixels {
            width: 2,
            height: 1,
            rgba: Arc::from(&[0u8; 8][..]),
        };
        assert_eq!(format!("{pixels:?}"), "Pixels(2x1)");
        let bytes = AttachmentSource::Bytes {
            name: "a.bin".to_string(),
            bytes: Arc::from(&b"abc"[..]),
        };
        assert_eq!(format!("{bytes:?}"), "Bytes(\"a.bin\", 3 bytes)");
    }
}
