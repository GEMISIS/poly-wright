//! The built-in pages, served at `<scheme>://builtin/<name>/…`: what the
//! catalog's web elements show. Each is driven only through its ports
//! (`window.pipeui`), never through controls of its own.
//!
//! - [`VIDEO`]: a video surface with no controls. Accepts `src` (video
//!   bytes or a file reference), `play`, `pause`, `seek`, `rate` and
//!   `muted`; emits `time` (4 times a second while playing, and on a
//!   seek), `state`, `duration` and `click`. Query: `fit`, `loop`,
//!   `autoplay`, `muted`.
//! - [`AUDIO`]: an audio player (mp3, wav, flac, ogg, aac, m4a, webm).
//!   Accepts `src`, `play`, `pause`, `seek`, `volume`, `muted` and `loop`;
//!   emits `time`, `state`, `duration`, `level` (a WebAudio analyser's
//!   output level, with `meter=1`) and `click`. Query: `meter`,
//!   `autoplay`.
//! - [`MODEL3D`]: a 3D viewer (glb, gltf, obj, stl) with orbit, zoom and
//!   pan. Accepts `src` and `select` (a part's name to highlight); emits
//!   `select` (`hit: {"name": …}`) and `click`. Query: `toolbar`,
//!   `details`.
//!
//! A host can serve its own pages instead or as well
//! ([`crate::Server::with_builtins`]).

/// The video surface's name.
pub const VIDEO: &str = "video";

/// The audio player's name.
pub const AUDIO: &str = "audio";

/// The 3D viewer's name.
pub const MODEL3D: &str = "model3d";

/// One built-in page's file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BuiltinFile {
    /// The page it belongs to.
    pub page: &'static str,
    /// Its path in the page's folder.
    pub path: &'static str,
    /// Its bytes.
    pub bytes: &'static [u8],
}

/// Embeds `assets/builtin/<page>/<path>` as a [`BuiltinFile`].
macro_rules! page_file {
    ($page:literal, $path:literal) => {
        BuiltinFile {
            page: $page,
            path: $path,
            bytes: include_bytes!(concat!("../assets/builtin/", $page, "/", $path)),
        }
    };
}

/// Every built-in page's files.
pub const FILES: &[BuiltinFile] = &[
    page_file!("video", "index.html"),
    page_file!("video", "player.css"),
    page_file!("video", "player.js"),
    page_file!("audio", "index.html"),
    page_file!("audio", "audio.css"),
    page_file!("audio", "audio.js"),
    page_file!("model3d", "index.html"),
    page_file!("model3d", "viewer.css"),
    page_file!("model3d", "viewer.js"),
];

/// The file `path` of the page `page` among `files`, if there is one.
pub fn get(files: &[BuiltinFile], page: &str, path: &str) -> Option<&'static [u8]> {
    files
        .iter()
        .find(|file| file.page == page && file.path == path)
        .map(|file| file.bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_page_has_its_files() {
        for page in [VIDEO, AUDIO, MODEL3D] {
            assert!(get(FILES, page, "index.html").is_some(), "{page}");
        }
        assert_eq!(get(FILES, VIDEO, "nope.js"), None);
        let player = String::from_utf8_lossy(get(FILES, VIDEO, "player.js").expect("js"));
        assert!(player.contains("pipeui.on(\"src\""), "{player}");
        assert!(!player.contains("controls = true"));
    }
}
