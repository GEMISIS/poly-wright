//! The editor recipes run for real: each composition's pickers, buttons
//! and document element wired through its pipes as a host runs them, doing
//! what the monolithic editors did (paint, fill, select a region, frames;
//! paint tiles, objects, layers; drag, trim and split clips with a preview).

use egui::{Color32, Key, Modifiers, vec2};
use egui_kittest::kittest::Queryable;
use pipeui_core::host::{Named, TransformCall};
use pipeui_core::wellknown::FILE_REF;
use serde_json::{Value, json};

use super::live::{Live, input, out, out_as};
use super::*;
use crate::host::{ImageKey, Picture};

/// The size every recipe is drawn at.
const SIZE: egui::Vec2 = vec2(1280.0, 800.0);

/// `saved.js`: the badge for an editor's dirty flag.
fn saved(call: &TransformCall) -> Vec<Named> {
    let status = match input(call, "dirty") == json!(true) {
        true => json!({"level": "warn", "text": "Unsaved edits"}),
        false => json!({"level": "ok", "text": "Saved"}),
    };
    vec![out("status", status)]
}

/// `selected.js`: Regenerate waits for a selection.
fn selected(call: &TransformCall) -> Vec<Named> {
    vec![out("disabled", json!(input(call, "selection").is_null()))]
}

/// `regenerate.js`: ask the agent to redraw the selected area.
fn regenerate(call: &TransformCall) -> Vec<Named> {
    let area = input(call, "selection");
    vec![out(
        "change",
        json!({"picture": "art/hero.png", "area": area}),
    )]
}

/// The decoded PNG last written to `path`.
fn written(live: &Live, path: &str) -> image::RgbaImage {
    let (_, bytes) = live.writes.iter().rev().find(|(at, _)| at == path).unwrap();
    image::load_from_memory(bytes).unwrap().to_rgba8()
}

/// The JSON last written to `path`.
fn written_json(live: &Live, path: &str) -> Value {
    let (_, bytes) = live.writes.iter().rev().find(|(at, _)| at == path).unwrap();
    serde_json::from_slice(bytes).unwrap()
}

#[test]
fn the_sprite_editor_paints_fills_selects_and_adds_frames_through_its_pipes() {
    let stands: [(&str, super::live::Stand); 3] = [
        ("saved-status", saved),
        ("has-selection", selected),
        ("regenerate-request", regenerate),
    ];
    let mut live = Live::recipe("sprite-editor", &[], &stands, SIZE);
    let images = &mut live.harness.state_mut().host.images;
    images.fail(ImageKey::Path("art/hero.png".into()), Picture::Missing);
    live.settle();
    live.harness.get_by_label_contains("32 x 32 px");
    live.harness.get_by_label_contains("frame 1 of 4");
    let grid = [32, 32];
    // The pencil and the first color, as the tool row and palette start.
    let at = live.cell("Hero sprite", grid, [1, 1]);
    live.click(at);
    live.until(|live| live.harness.query_by_label("Unsaved edits").is_some());
    // Fill with green from the palette, then save through the file sink.
    live.press("Fill");
    live.press("Color #5da14a");
    let at = live.cell("Hero sprite", grid, [10, 10]);
    live.click(at);
    live.press("Save");
    live.until(|live| live.writes.iter().any(|(path, _)| path == "art/hero.png"));
    let picture = written(&live, "art/hero.png");
    assert_eq!(picture.dimensions(), (128, 32));
    assert_eq!(picture.get_pixel(0, 0).0, [0x5d, 0xa1, 0x4a, 255]);
    assert_eq!(picture.get_pixel(1, 1).0, [0x2b, 0x1d, 0x2e, 255]);
    live.until(|live| live.harness.query_by_label("Saved").is_some());
    // Undo is enabled by can_undo and takes the fill back.
    live.press("Undo");
    live.press("Save");
    live.until(|live| written(live, "art/hero.png").get_pixel(0, 0).0 == [0, 0, 0, 0]);
    // A key picks a tool: select a region and ask the agent to redraw it.
    live.harness.key_press(Key::M);
    live.settle();
    let (from, to) = (
        live.cell("Hero sprite", grid, [2, 2]),
        live.cell("Hero sprite", grid, [5, 4]),
    );
    live.drag(from, to);
    live.press("Regenerate the selection");
    let asked = live.agent.last().unwrap().clone();
    assert_eq!(
        asked["area"],
        json!({"x": 2, "y": 2, "width": 4, "height": 3, "frame": 0})
    );
    // A button carrying an op adds a frame; the onion skin and play are
    // the raster's own ports.
    live.press("Add frame");
    live.until(|live| {
        live.harness
            .query_by_label_contains("frame 2 of 5")
            .is_some()
    });
    live.press("Onion skin");
    live.press("Play");
    live.harness.step();
    live.press("Play");
    // The picker hands its color to the palette.
    live.press("Picker");
    let at = live.cell("Hero sprite", grid, [1, 1]);
    live.click(at);
    live.press("Pencil");
    live.harness.key_press_modifiers(Modifiers::NONE, Key::E);
    live.settle();
}

#[test]
fn the_tile_map_paints_tiles_places_objects_and_edits_layers_through_its_pipes() {
    let level = json!({"width": 4, "height": 3, "tile_width": 16, "tile_height": 16,
        "tileset": "art/tiles.png", "layers": [{"name": "ground", "tiles": []},
        {"name": "decor", "tiles": []}], "objects": []});
    let file = serde_json::to_vec(&level).unwrap();
    let files: [(&str, &[u8]); 1] = [("levels/level-1.json", &file)];
    let mut live = Live::recipe("tile-map", &files, &[("saved-status", saved)], SIZE);
    let ctx = live.harness.ctx.clone();
    let sheet = egui::ColorImage::new([64, 32], vec![Color32::BLUE; 64 * 32]);
    let key = ImageKey::Path("art/tiles.png".into());
    live.harness
        .state_mut()
        .host
        .images
        .insert(&ctx, key, sheet);
    live.settle();
    live.harness.get_by_label_contains("4 x 3 cells");
    let grid = [4, 3];
    // A tile from the palette, painted; a fill on the decor layer picked in
    // the layer list.
    live.press("Cell 5");
    let at = live.cell("Level 1", grid, [0, 0]);
    live.click(at);
    live.press("decor");
    live.harness.get_by_label_contains("layer decor");
    live.press("Fill");
    live.press("Cell 2");
    let at = live.cell("Level 1", grid, [3, 2]);
    live.click(at);
    // Picking a tile from the map shows it in the palette.
    live.press("Pick tile");
    let at = live.cell("Level 1", grid, [3, 2]);
    live.click(at);
    live.harness.get_by_label_contains("tile 2");
    // Hide the ground layer from the list: a layer op into the grid.
    live.harness
        .get_all_by_label("Hide")
        .next()
        .unwrap()
        .click();
    live.settle();
    // Place a spawn, which the form beside it shows.
    live.press("Spawn");
    let at = live.cell("Level 1", grid, [1, 1]);
    live.click(at);
    live.harness.get_by_label("Apply");
    live.press("Save");
    live.until(|live| {
        live.writes
            .iter()
            .any(|(path, _)| path == "levels/level-1.json")
    });
    let map = written_json(&live, "levels/level-1.json");
    assert_eq!(map["layers"][0]["tiles"][0], 5);
    assert_eq!(map["layers"][0]["visible"], false);
    assert_eq!(map["layers"][1]["tiles"][11], 2);
    assert_eq!(map["objects"][0]["type"], "spawn");
    // The layer list adds a layer to the map.
    live.press("Add");
    live.press("Save");
    live.until(|live| {
        written_json(live, "levels/level-1.json")["layers"]
            .as_array()
            .unwrap()
            .len()
            == 3
    });
}

/// `to-span.js`: a file opened in the tree, as an op adding it.
fn to_span(call: &TransformCall) -> Vec<Named> {
    let path = input(call, "open")["path"].clone();
    vec![out("op", json!({"op": "add", "src": path}))]
}

/// `preview.js`: the video under the playhead, cued and playing or not.
fn preview(call: &TransformCall) -> Vec<Named> {
    let cue = input(call, "cue");
    let verb = if cue["playing"] == json!(true) {
        "play"
    } else {
        "pause"
    };
    let spans = cue["spans"].as_array().cloned().unwrap_or_default();
    let mut outputs = Vec::new();
    if let Some(video) = spans.iter().find(|span| span["kind"] == "video") {
        let path = json!({"path": video["span"]["src"]});
        outputs.push(out_as("video", FILE_REF, path));
        outputs.push(out("video_seek", video["offset"].clone()));
        outputs.push(out(&format!("video_{verb}"), Value::Null));
    }
    outputs
}

#[test]
fn the_clip_timeline_moves_trims_splits_adds_and_previews_through_its_pipes() {
    let cut = json!({"lanes": [
        {"id": "v1", "name": "Video", "kind": "video", "spans": [
            {"id": "c1", "src": "media/intro.mp4", "start": 0, "duration": 4},
            {"id": "c2", "src": "media/forest.mp4", "start": 4, "duration": 4}]},
        {"id": "a1", "name": "Music", "kind": "audio", "spans": []}
    ]});
    let file = serde_json::to_vec(&cut).unwrap();
    let files: [(&str, &[u8]); 3] = [
        ("edit/cut.json", &file),
        ("media/theme.mp3", b"mp3"),
        ("media/intro.mp4", b"mp4"),
    ];
    let stands: [(&str, super::live::Stand); 3] = [
        ("saved-status", saved),
        ("to-span", to_span),
        ("preview-cue", preview),
    ];
    let mut live = Live::recipe("clip-timeline", &files, &stands, SIZE);
    live.harness.get_by_label_contains("0:00.0 / 0:08.0");
    // The preview is cued to the clip under the playhead.
    let inbox = |live: &Live| -> Vec<String> {
        let host = &live.harness.state().host;
        host.surface_inbox
            .get("picture-video")
            .map_or_else(Vec::new, |signals| {
                signals.iter().map(|(p, _)| p.clone()).collect()
            })
    };
    assert!(inbox(&live).contains(&"seek".to_owned()));
    // Play, then pause: the preview plays and pauses with it.
    live.press("Play / Pause");
    live.harness.step();
    live.harness.step();
    live.press("Play / Pause");
    assert!(inbox(&live).contains(&"play".to_owned()));
    // Split the first clip at a second in.
    let lanes = live.rect("Cut");
    let scale = (lanes.width() - crate::editor::lanes::HEADER - 16.0) / 10.0;
    let x = |time: f32| lanes.left() + crate::editor::lanes::HEADER + time * scale;
    let row = lanes.top() + crate::editor::lanes::RULER + crate::editor::lanes::LANE / 2.0;
    live.click(egui::pos2(x(1.0), lanes.top() + 4.0));
    live.click(egui::pos2(x(0.5), row));
    live.press("Split");
    // Trim the forest clip's end, and drag it later.
    let end = egui::pos2(x(8.0) - 2.0, row);
    live.drag(end, end - vec2(scale, 0.0));
    let body = egui::pos2(x(5.0), row);
    live.drag(body, body + vec2(scale, 0.0));
    // A double-clicked file in the media tree is added as a span.
    let at = live.rect("theme.mp3").center();
    super::graph_tests::double_click_at(&mut live.harness, at);
    live.settle();
    live.press("Save");
    live.until(|live| live.writes.iter().any(|(path, _)| path == "edit/cut.json"));
    let doc = written_json(&live, "edit/cut.json");
    let video = doc["lanes"][0]["spans"].as_array().unwrap();
    assert_eq!(video.len(), 3);
    assert!((video[0]["duration"].as_f64().unwrap() - 1.0).abs() < 0.01);
    let forest = video.iter().find(|span| span["id"] == "c2").unwrap();
    assert!(forest["duration"].as_f64().unwrap() < 4.0, "{forest}");
    assert!(forest["start"].as_f64().unwrap() > 4.0, "{forest}");
    assert_eq!(doc["lanes"][1]["spans"][0]["src"], "media/theme.mp3");
    // Delete and undo, through the buttons.
    live.press("Delete");
    live.press("Undo");
    live.press("Redo");
}
