//! Web views, 3D models, pictures and video in a panel, as the gallery
//! draws them: there is no webview here, so a web view, model or video is
//! its placeholder card, and the panel carries its quiet "Web panel" tag.
//! Pictures are drawn natively, from pixels the scene hands the window as
//! the worker would.

use std::sync::Arc;

use polywright_core::Event;
use polywright_core::project_file::{Picture, PictureLoad};

use super::common::{self, Startup};
use super::{Launch, Scene};
use crate::fixtures;
use crate::stage::Stage;

/// The web scenes.
pub fn scenes() -> Vec<Scene> {
    vec![
        Scene::app("components-web", Launch::Project, components_web),
        Scene::app("components-image", Launch::Project, components_image),
        Scene::app("components-video", Launch::Project, components_video),
    ]
}

/// A panel with a document, a 3D model and a web view side by side.
const PARTS: &str = r##"{"components": [
  {"id": "root", "component": "Column", "children": ["intro", "views", "notes"]},
  {"id": "intro", "component": "Text", "variant": "caption",
   "text": "The desk lamp's parts, and the routes it ships on."},
  {"id": "views", "component": "Row", "children": ["model", "routes"]},
  {"id": "model", "component": "Model3D", "file": "models/lamp.glb", "aspect": "4:3"},
  {"id": "routes", "component": "WebView", "src": ".polywright/panels/parts/routes.html",
   "note": "There's no native route map yet, so this panel draws the routes as SVG.",
   "aspect": "4:3", "capabilities": {"files": ["data/routes.json"]}},
  {"id": "notes", "component": "Card", "child": "notes-text"},
  {"id": "notes-text", "component": "Markdown",
   "text": "**Lamp v2.** The arm and the shade are new; the base is the same as v1."}
 ]}"##;

/// Northstar with the Parts panel first, open.
fn components_web(stage: &mut Stage) {
    let mut workspace = fixtures::workspace();
    workspace.views[0] = fixtures::view(
        "parts",
        "Parts",
        "The lamp in 3D, and how it ships.",
        PARTS,
        true,
    );
    common::answer(
        stage,
        Startup {
            workspace,
            ..Startup::default()
        },
    );
    stage.click("Close the Project Agent");
    stage.click("Parts");
}

/// An assets panel: its summary, a row of thumbnails with captions, and the
/// library.
const ASSETS: &str = r##"{"components": [
  {"id": "root", "component": "Column", "children": ["summary", "previews-title", "previews", "hero-title", "hero", "library"]},
  {"id": "summary", "component": "Badge", "text": "48 files, 6 to review", "tone": "accent"},
  {"id": "previews-title", "component": "Text", "text": "Thumbnails", "variant": "h2"},
  {"id": "previews", "component": "Row", "children": ["ep10", "ep11", "ep12", "ep13"]},
  {"id": "ep10", "component": "Image", "src": "thumbnails/ep10.png", "alt": "Episode 10 thumbnail", "caption": "Episode 10", "fit": "cover", "height": 120},
  {"id": "ep11", "component": "Image", "src": "thumbnails/ep11.png", "alt": "Episode 11 thumbnail", "caption": "Episode 11", "fit": "cover", "height": 120},
  {"id": "ep12", "component": "Image", "src": "thumbnails/ep12.png", "alt": "Episode 12 thumbnail", "caption": "Episode 12 · to review", "fit": "cover", "height": 120},
  {"id": "ep13", "component": "Image", "src": "thumbnails/ep13.png", "alt": "Episode 13 thumbnail", "caption": "Episode 13 · not shot yet", "fit": "cover", "height": 120},
  {"id": "hero-title", "component": "Text", "text": "Channel banner", "variant": "h2"},
  {"id": "hero", "component": "Image", "src": "art/banner.png", "alt": "The channel banner", "caption": "art/banner.png · 2560×1440", "fit": "cover", "height": 160},
  {"id": "library", "component": "Table",
   "columns": [{"key": "name", "label": "File"}, {"key": "type", "label": "Kind"}, {"key": "status", "label": "Status"}],
   "rows": [{"name": "ep12-a-roll.mov", "type": "Footage", "status": "To review"},
            {"name": "theme.wav", "type": "Music", "status": "Final"}]}
 ]}"##;

/// A video editor panel: the cut, a scrub slider, buttons and the trim.
const CUT: &str = r##"{"components": [
  {"id": "root", "component": "Column", "children": ["video", "scrub", "buttons", "numbers"]},
  {"id": "video", "component": "Video", "file": "footage/ep12-rough.mp4", "height": 300, "trim": true,
   "bind": {"time": "/time", "playing": "/playing", "in": "/in", "out": "/out"}},
  {"id": "scrub", "component": "Slider", "label": "Time", "min": 0, "max": {"path": "/duration"}, "step": 0.1, "value": {"path": "/time"}},
  {"id": "buttons", "component": "Row", "children": ["play", "set-in", "set-out", "jump"]},
  {"id": "play", "component": "Button", "label": "Play / Pause", "primary": true, "action": {"toggle": "/playing"}},
  {"id": "set-in", "component": "Button", "label": "Set in", "action": {"set": {"path": "/in", "from": "/time"}}},
  {"id": "set-out", "component": "Button", "label": "Set out", "action": {"set": {"path": "/out", "from": "/time"}}},
  {"id": "jump", "component": "Button", "label": "Jump to in", "action": {"set": {"path": "/time", "from": "/in"}}},
  {"id": "numbers", "component": "Row", "children": ["in", "out"]},
  {"id": "in", "component": "Badge", "text": "In 0:12.4"},
  {"id": "out", "component": "Badge", "text": "Out 3:41.0", "tone": "accent"}
 ],
 "data": {"time": 74.2, "playing": false, "in": 12.4, "out": 221.0, "duration": 248.0}}"##;

/// A picture `width` by `height`: a soft diagonal from `from` to `to`, with
/// a lighter band across the middle, like a thumbnail's subject.
fn picture(width: u32, height: u32, from: [u8; 3], to: [u8; 3]) -> PictureLoad {
    let mut rgba = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            let t = (x as f32 / width as f32 + y as f32 / height as f32) / 2.0;
            let band = 1.0 - ((y as f32 / height as f32 - 0.55).abs() * 6.0).min(1.0);
            for channel in 0..3 {
                let base = from[channel] as f32 + (to[channel] as f32 - from[channel] as f32) * t;
                rgba.push((base + (255.0 - base) * band * 0.35) as u8);
            }
            rgba.push(255);
        }
    }
    PictureLoad::Ready(Picture {
        width,
        height,
        rgba: Arc::from(rgba),
    })
}

/// A panel `id` called `title` with `document`, first and open.
fn opened(stage: &mut Stage, id: &str, title: &str, description: &str, document: &str) {
    let mut workspace = fixtures::workspace();
    workspace.views[0] = fixtures::view(id, title, description, document, true);
    common::answer(
        stage,
        Startup {
            workspace,
            ..Startup::default()
        },
    );
    stage.click("Close the Project Agent");
    stage.click(title);
}

/// The channel's assets, with their thumbnails.
fn components_image(stage: &mut Stage) {
    opened(
        stage,
        "assets",
        "Assets",
        "The channel's files, at a glance.",
        ASSETS,
    );
    stage.drain_commands();
    let pictures = [
        (
            "thumbnails/ep10.png",
            picture(320, 180, [232, 80, 91], [120, 40, 90]),
        ),
        (
            "thumbnails/ep11.png",
            picture(320, 180, [40, 120, 200], [20, 50, 110]),
        ),
        (
            "thumbnails/ep12.png",
            picture(320, 180, [250, 170, 60], [200, 70, 40]),
        ),
        ("thumbnails/ep13.png", PictureLoad::Missing),
        (
            "art/banner.png",
            picture(640, 360, [60, 160, 120], [30, 70, 90]),
        ),
    ];
    for (path, picture) in pictures {
        stage.emit(Event::PictureLoaded {
            path: path.to_owned(),
            picture,
        });
    }
    stage.settle();
}

/// A rough cut, with its controls: the player is a placeholder here.
fn components_video(stage: &mut Stage) {
    opened(stage, "cut", "Cut", "Trim episode 12's rough cut.", CUT);
    stage.settle();
}
