//! The `animation` editor as a panel shows it: a toolbar of tools,
//! colors, history and Save over an animated slime of three states (idle,
//! walk, jump) cut from one sheet, with its key pose; and a new, blank
//! animation. The slime is drawn here, by code, as test pixels.

use std::sync::Arc;

use eframe::egui::{Color32, ColorImage, Ui};
use pipeui_egui::pipeui_core::host::{AssetReader, PortError};
use serde_json::{Value, json};

use super::editors::{Document, event, run_document};
use super::{Kind, Scene};

/// The animation scenes.
pub fn scenes() -> Vec<Scene> {
    vec![
        Scene {
            name: "editor-animation",
            kind: Kind::Ui(slime),
        },
        Scene {
            name: "editor-animation-blank",
            kind: Kind::Ui(blank),
        },
    ]
}

/// A panel with no assets of its own.
struct NoAssets;

impl AssetReader for NoAssets {
    fn read(&self, _: &str, _: &str) -> Result<Option<Arc<[u8]>>, PortError> {
        Ok(None)
    }
}

/// A frame's side, in pixels.
const SIDE: usize = 32;

/// One pose of the slime: its half-width and half-height, how far it is
/// off the ground, which way it looks, and whether it squints.
#[derive(Clone, Copy)]
struct Pose {
    rx: f32,
    ry: f32,
    lift: f32,
    look: i32,
    happy: bool,
}

const fn pose(rx: f32, ry: f32, lift: f32, look: i32) -> Pose {
    Pose {
        rx,
        ry,
        lift,
        look,
        happy: false,
    }
}

/// The states and their poses, a frame each.
const STATES: [(&str, &[Pose]); 3] = [
    (
        "idle",
        &[
            pose(11.0, 9.0, 0.0, 0),
            pose(11.6, 8.4, 0.0, 0),
            pose(11.0, 9.0, 0.0, 0),
            pose(10.4, 9.6, 0.0, 0),
        ],
    ),
    (
        "walk",
        &[
            pose(13.0, 7.6, 0.0, 1),
            pose(10.0, 10.6, 1.0, 1),
            pose(10.6, 10.0, 4.0, 1),
            pose(12.4, 8.2, 0.0, 1),
        ],
    ),
    (
        "jump",
        &[
            pose(13.6, 7.0, 0.0, 0),
            pose(9.0, 12.0, 4.0, 0),
            pose(11.0, 9.6, 10.0, 0),
        ],
    ),
];

/// Draw the slime in `pose` into a `SIDE` square.
fn draw(pose: Pose) -> Vec<Color32> {
    let outline = Color32::from_rgb(0x1d, 0x3b, 0x2a);
    let body = Color32::from_rgb(0x5d, 0xc2, 0x6b);
    let shade = Color32::from_rgb(0x3d, 0x95, 0x4d);
    let shine = Color32::from_rgb(0xd8, 0xf6, 0xd6);
    let eye = Color32::from_rgb(0x16, 0x1b, 0x22);
    let mut pixels = vec![Color32::TRANSPARENT; SIDE * SIDE];
    let ground = 29.0;
    let (cx, cy) = (15.5, ground - pose.lift - pose.ry);
    // The shadow on the ground, smaller the higher it jumps.
    let shadow = (9.0 - pose.lift * 0.5).max(4.0);
    for x in 0..SIDE {
        let dx = (x as f32 + 0.5 - cx) / shadow;
        if dx.abs() <= 1.0 {
            pixels[(ground as usize + 1) * SIDE + x] = Color32::from_black_alpha(70);
        }
    }
    let inside = |x: i32, y: i32| {
        let (dx, dy) = (
            (x as f32 + 0.5 - cx) / pose.rx,
            (y as f32 + 0.5 - cy) / pose.ry,
        );
        // A flat bottom: the blob sits on the ground.
        dx * dx + dy * dy <= 1.0 && (y as f32) < ground - pose.lift
    };
    for y in 0..SIDE as i32 {
        for x in 0..SIDE as i32 {
            if !inside(x, y) {
                continue;
            }
            let edge = [(1, 0), (-1, 0), (0, 1), (0, -1)]
                .iter()
                .any(|(dx, dy)| !inside(x + dx, y + dy));
            let low = y as f32 > cy + pose.ry * 0.35;
            pixels[y as usize * SIDE + x as usize] = match (edge, low) {
                (true, _) => outline,
                (false, true) => shade,
                (false, false) => body,
            };
        }
    }
    // A shine at the top left.
    let (sx, sy) = (
        (cx - pose.rx * 0.45) as usize,
        (cy - pose.ry * 0.5) as usize,
    );
    for (x, y) in [(sx, sy), (sx + 1, sy), (sx, sy + 1)] {
        pixels[y * SIDE + x] = shine;
    }
    // Eyes, looking the way it goes.
    let eyes_y = (cy - pose.ry * 0.1) as usize;
    for side in [-1, 1] {
        let x = (cx + side as f32 * pose.rx * 0.38) as i32 + pose.look;
        let x = x as usize;
        match pose.happy {
            true => {
                pixels[eyes_y * SIDE + x - 1] = eye;
                pixels[(eyes_y - 1) * SIDE + x] = eye;
                pixels[eyes_y * SIDE + x + 1] = eye;
            }
            false => {
                for y in eyes_y - 1..=eyes_y + 1 {
                    pixels[y * SIDE + x] = eye;
                }
                pixels[(eyes_y - 1) * SIDE + x] = Color32::WHITE;
            }
        }
    }
    pixels
}

/// The sheet: a row per state, a column per frame.
fn sheet() -> ColorImage {
    let columns = STATES
        .iter()
        .map(|(_, poses)| poses.len())
        .max()
        .unwrap_or(1);
    let width = SIDE * columns;
    let mut pixels = vec![Color32::TRANSPARENT; width * SIDE * STATES.len()];
    for (row, (_, poses)) in STATES.iter().enumerate() {
        for (column, pose) in poses.iter().enumerate() {
            for (at, color) in draw(*pose).into_iter().enumerate() {
                let (x, y) = (column * SIDE + at % SIDE, row * SIDE + at / SIDE);
                pixels[y * width + x] = color;
            }
        }
    }
    ColorImage::new([width, SIDE * STATES.len()], pixels)
}

/// The key pose: the slime pleased with itself.
fn key() -> ColorImage {
    let happy = Pose {
        rx: 12.0,
        ry: 10.0,
        lift: 0.0,
        look: 0,
        happy: true,
    };
    ColorImage::new([SIDE, SIDE], draw(happy))
}

/// The document naming each frame's cell of the sheet.
fn document() -> Value {
    let states: Vec<Value> = STATES
        .iter()
        .enumerate()
        .map(|(row, (name, poses))| {
            let frames: Vec<Value> = (0..poses.len())
                .map(|column| json!({"x": column * SIDE, "y": row * SIDE}))
                .collect();
            let fps = if *name == "jump" { 6 } else { 8 };
            json!({"name": name, "fps": fps, "loop": *name != "jump", "frames": frames})
        })
        .collect();
    json!({"frame_size": "32x32", "fps": 8, "sheet": "art/slime.png",
           "key": "art/slime-key.png", "states": states})
}

/// The panel: the toolbar over the animation, its document read from
/// `art/slime.anim.json` when `file`.
fn panel(file: bool) -> Value {
    let mut pipes = vec![
        json!({"from": "tool.value", "to": "slime.tool"}),
        json!({"from": "colors.value", "to": "slime.color"}),
        json!({"from": "slime.color", "to": "colors.value"}),
        json!({"from": "onion.value", "to": "slime.onion"}),
        json!({"from": "undo.click", "to": "slime.undo"}),
        json!({"from": "redo.click", "to": "slime.redo"}),
        json!({"from": "save.click", "to": "slime.save"}),
        json!({"from": "slime.can_undo", "to": "undo.enabled"}),
        json!({"from": "slime.can_redo", "to": "redo.enabled"}),
    ];
    let mut sources = json!({});
    if file {
        pipes.push(json!({"from": "doc.value", "to": "slime.value"}));
        sources = json!({"doc": {"kind": "file", "path": "art/slime.anim.json",
                                  "mime": "application/json"}});
    }
    json!({
        "pipeui": 1, "id": "slime-animation", "title": "Slime",
        "ui": {"kind": "column", "children": [
            {"kind": "row", "children": [
                {"kind": "segmented", "id": "tool", "label": "Tool", "options": [
                    {"value": "pencil", "label": "Pencil", "key": "B"},
                    {"value": "eraser", "label": "Eraser", "key": "E"},
                    {"value": "fill", "label": "Fill", "key": "G"},
                    {"value": "line", "label": "Line", "key": "L"},
                    {"value": "picker", "label": "Picker", "key": "I"},
                    {"value": "select", "label": "Select", "key": "M"}
                ]},
                {"kind": "button", "id": "undo", "label": "Undo", "disabled": true},
                {"kind": "button", "id": "redo", "label": "Redo", "disabled": true},
                {"kind": "button", "id": "save", "label": "Save", "style": "primary"},
                {"kind": "badge", "id": "saved", "text": "Saved", "level": "ok"}
            ]},
            {"kind": "row", "children": [
                {"kind": "swatches", "id": "colors", "label": "Colors",
                 "items": ["#1d3b2a", "#5dc26b", "#3d954d", "#d8f6d6", "#161b22", "#f0c83c", "#d94a4a"]},
                {"kind": "toggle", "id": "onion", "label": "Onion skin"}
            ]},
            {"kind": "animation", "id": "slime", "label": "Slime", "frame_size": "32x32",
             "states": ["idle", "walk"], "height": 1000}
        ]},
        "sources": sources,
        "pipes": pipes
    })
}

fn slime(ui: &mut Ui) {
    let doc = serde_json::to_vec(&document()).expect("a document");
    let pick = json!([{"op": "state_select", "state": "walk"}, {"op": "frame_select", "frame": 1}]);
    let shown = Document {
        name: "animation",
        doc: &panel(true),
        assets: &NoAssets,
    };
    let pictures = vec![("art/slime.png", sheet()), ("art/slime-key.png", key())];
    let files = vec![("art/slime.anim.json", doc)];
    run_document(
        ui,
        shown,
        files,
        pictures,
        vec![event("slime", "ops", pick)],
    );
}

fn blank(ui: &mut Ui) {
    let shown = Document {
        name: "animation-blank",
        doc: &panel(false),
        assets: &NoAssets,
    };
    run_document(ui, shown, Vec::new(), Vec::new(), Vec::new());
}
