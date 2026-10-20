//! PolyWright's own pages, served at `polywright://builtin/<name>/…`.
//!
//! - `model-viewer`: what a `Model3D` shows. It loads the model named by its
//!   `file` query (`.glb`, `.gltf`, `.obj` or `.stl`) from
//!   `polywright://project/`, with orbit, zoom and pan, Fit, a theme-aware
//!   background and an environment light, and a small toolbar (Reset view,
//!   Wireframe, Background) unless `toolbar=0`. Clicking a part selects it
//!   (`polywright.select`), so the shell can show its details; once a frame
//!   with the model is drawn it says so (`polywright.ready`).
//! - `video-player`: what a `Video` shows. It plays the video named by its
//!   `file` query from `polywright://project/`, with the system's controls
//!   unless `controls=0`, the `poster` image when one is named, and muted
//!   when `muted=1`. Once it knows the video's size it says so
//!   (`polywright.ready`).
//!
//! A native 3D view or player can replace a page later without any panel
//! changing.

/// The model viewer's name.
pub const MODEL_VIEWER: &str = "model-viewer";

/// The video player's name.
pub const VIDEO_PLAYER: &str = "video-player";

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

/// Every built-in page's files.
pub const FILES: &[BuiltinFile] = &[
    BuiltinFile {
        page: MODEL_VIEWER,
        path: "index.html",
        bytes: include_bytes!("../assets/builtin/model-viewer/index.html"),
    },
    BuiltinFile {
        page: MODEL_VIEWER,
        path: "viewer.css",
        bytes: include_bytes!("../assets/builtin/model-viewer/viewer.css"),
    },
    BuiltinFile {
        page: MODEL_VIEWER,
        path: "viewer.js",
        bytes: include_bytes!("../assets/builtin/model-viewer/viewer.js"),
    },
    BuiltinFile {
        page: VIDEO_PLAYER,
        path: "index.html",
        bytes: include_bytes!("../assets/builtin/video-player/index.html"),
    },
    BuiltinFile {
        page: VIDEO_PLAYER,
        path: "player.css",
        bytes: include_bytes!("../assets/builtin/video-player/player.css"),
    },
    BuiltinFile {
        page: VIDEO_PLAYER,
        path: "player.js",
        bytes: include_bytes!("../assets/builtin/video-player/player.js"),
    },
];

/// The file `path` of the built-in page `page`, if there is one.
pub fn get(page: &str, path: &str) -> Option<&'static [u8]> {
    FILES
        .iter()
        .find(|file| file.page == page && file.path == path)
        .map(|file| file.bytes)
}
