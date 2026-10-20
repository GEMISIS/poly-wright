//! A2UI's built-in pages, served at `polywright://builtin/<name>/…` until
//! A2UI is retired (pipeui's own are in [`pipeui_web::builtin`]).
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

use pipeui_web::builtin::BuiltinFile;

/// The model viewer's name.
pub const MODEL_VIEWER: &str = "model-viewer";

/// The video player's name.
pub const VIDEO_PLAYER: &str = "video-player";

/// Embeds `assets/legacy/<page>/<path>` as a [`BuiltinFile`].
macro_rules! page_file {
    ($page:literal, $path:literal) => {
        BuiltinFile {
            page: $page,
            path: $path,
            bytes: include_bytes!(concat!("../assets/legacy/", $page, "/", $path)),
        }
    };
}

/// Every legacy built-in page's files.
pub const FILES: &[BuiltinFile] = &[
    page_file!("model-viewer", "index.html"),
    page_file!("model-viewer", "viewer.css"),
    page_file!("model-viewer", "viewer.js"),
    page_file!("video-player", "index.html"),
    page_file!("video-player", "player.css"),
    page_file!("video-player", "player.js"),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_pages_are_built_in() {
        for (page, file) in [(MODEL_VIEWER, "viewer.js"), (VIDEO_PLAYER, "player.js")] {
            let js = pipeui_web::builtin::get(FILES, page, file).expect("bundled");
            assert!(String::from_utf8_lossy(js).contains("window.polywright"));
        }
    }
}
