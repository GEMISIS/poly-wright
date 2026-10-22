//! PolyWright's item editors as a panel shows them, run through their own
//! pipes and scripts by the smoke test's engine: a sprite's picture in
//! item-sprite-editor, a map over its tileset item in item-map-editor, and
//! a cut of the project's media in item-clip-timeline, each with items
//! and with none.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};

use eframe::egui::{Color32, ColorImage, Ui};
use pipeui_egui::pipeui_core::catalog::Catalog;
use pipeui_egui::pipeui_core::compile::compile;
use pipeui_egui::pipeui_core::engine::Update;
use pipeui_egui::pipeui_core::payload::{Payload, Signal};
use pipeui_egui::{ImageKey, ImageRequest, ImageSource, PanelView, StandaloneHost};
use polywright_core::pipe_recipes;
use serde_json::{Value, json};

use super::editors::{mushroom, theme, tileset};
use super::{Kind, Scene};

/// The item editor scenes.
pub fn scenes() -> Vec<Scene> {
    vec![
        Scene {
            name: "editor-item-sprite",
            kind: Kind::Ui(sprite),
        },
        Scene {
            name: "editor-item-sprite-empty",
            kind: Kind::Ui(sprite_empty),
        },
        Scene {
            name: "editor-item-map",
            kind: Kind::Ui(map),
        },
        Scene {
            name: "editor-item-map-empty",
            kind: Kind::Ui(map_empty),
        },
        Scene {
            name: "editor-item-cut",
            kind: Kind::Ui(cut),
        },
        Scene {
            name: "editor-item-cut-empty",
            kind: Kind::Ui(cut_empty),
        },
        Scene {
            name: "editor-item-form",
            kind: Kind::Ui(form),
        },
    ]
}

/// A part of an item, as an `items` source sends it.
fn part(path: &str, mime: &str, slot: &str, size: [u32; 2]) -> Value {
    json!({"path": path, "mime": mime, "size": 1, "slot": slot, "sha256": "0",
           "status": "present", "width": size[0], "height": size[1]})
}

/// Three sprites, the first two drawn, and two maps, one linked to the
/// tileset; and the media to cut with.
fn items() -> BTreeMap<String, Value> {
    let sprite = |id: &str, name: &str, drawn: bool| {
        let parts = match drawn {
            true => vec![part(&format!("art/{id}.png"), "image/png", "picture", [64, 16])],
            false => Vec::new(),
        };
        json!({"key": format!("entry/{id}"), "kind": "entry", "id": id,
               "fields": {"name": name}, "parts": parts,
               "refs": [{"name": "tileset", "key": "asset/tiles"}]})
    };
    let entries = json!({"kind": "entry", "items": [
        sprite("mushroom", "Mushroom", true),
        sprite("slime", "Slime", true),
        sprite("bat", "Bat", false)
    ]});
    let assets = json!({"kind": "asset", "items": [
        {"key": "asset/tiles", "kind": "asset", "id": "tiles", "fields": {"name": "Meadow tiles"},
         "parts": [part("art/tiles.png", "image/png", "picture", [128, 16])], "refs": []},
        {"key": "asset/opening", "kind": "asset", "id": "opening", "fields": {"name": "Opening"},
         "parts": [part("media/opening.mp4", "video/mp4", "clip", [1280, 720])], "refs": []},
        {"key": "asset/forest", "kind": "asset", "id": "forest", "fields": {"name": "Forest"},
         "parts": [part("media/forest.mp4", "video/mp4", "clip", [1280, 720]),
                   part("art/forest.png", "image/png", "picture", [16, 9])], "refs": []},
        {"key": "asset/theme", "kind": "asset", "id": "theme", "fields": {"name": "Theme"},
         "parts": [part("media/theme.wav", "audio/wav", "sound", [0, 0])], "refs": []}
    ]});
    BTreeMap::from([("entry".to_owned(), entries), ("asset".to_owned(), assets)])
}

/// What one recipe shows: its compiled panel and what its engine
/// presented, with items and with none.
struct Shown {
    compiled: pipeui_egui::pipeui_core::compile::Compiled,
    populated: Vec<Update>,
    empty: Vec<Update>,
}

thread_local! {
    /// Each recipe's run, by name.
    static SHOWN: RefCell<HashMap<&'static str, Shown>> = RefCell::new(HashMap::new());
    /// Each view drawn, by name, state, theme and width.
    static VIEWS: RefCell<HashMap<String, (PanelView, StandaloneHost)>> =
        RefCell::new(HashMap::new());
}

/// Run recipe `name` once, through the smoke test's engine and the JS
/// sandbox.
fn shown(name: &'static str) -> Shown {
    let recipe = pipe_recipes::get(name).expect("a recipe");
    let runner = pipeui_wasm::WasmRunner::new(pipeui_wasm::RunnerOptions::default());
    let states =
        polywright_project_agent::panel_states(&recipe.document(), &recipe.reader(), &runner, items());
    Shown {
        compiled: states.compiled.expect("the recipe compiles"),
        populated: states.populated,
        empty: states.empty,
    }
}

/// Draw recipe `name` with items (or `empty`), its pictures decoded as a
/// project window's host decodes them.
fn draw(ui: &mut Ui, name: &'static str, empty: bool) {
    let key = format!("{name} {empty} {} {}", ui.visuals().dark_mode, ui.available_width());
    VIEWS.with(|views| {
        let mut views = views.borrow_mut();
        let (view, host) = views.entry(key).or_insert_with(|| {
            SHOWN.with(|all| {
                let mut all = all.borrow_mut();
                let run = all.entry(name).or_insert_with(|| shown(name));
                let mut view = PanelView::new(&run.compiled);
                let updates = if empty { &run.empty } else { &run.populated };
                view.apply(updates.clone());
                let mut host = StandaloneHost::new(theme(ui));
                let forest = ColorImage::new([16, 9], vec![Color32::from_rgb(0x2e, 0x5a, 0x3a); 144]);
                let pictures = [
                    ("art/mushroom.png", mushroom()),
                    ("art/slime.png", slime()),
                    ("art/tiles.png", strip()),
                    ("art/forest.png", forest),
                ];
                for (path, picture) in pictures {
                    // Asked for with its pixels first, as a raster asks.
                    host.images.get(&ImageRequest {
                        node: None,
                        source: ImageSource::Path(path),
                        pixels: true,
                    });
                    host.images.insert(ui.ctx(), ImageKey::Path(path.to_owned()), picture);
                }
                (view, host)
            })
        });
        view.show(ui, host);
    });
}

/// The editors' tileset as one strip of its eight 16x16 tiles, as the
/// item map editor cuts it (eight across).
fn strip() -> ColorImage {
    let sheet = tileset();
    let mut pixels = vec![Color32::TRANSPARENT; 128 * 16];
    for tile in 0..8 {
        let (left, top) = ((tile % 4) * 16, (tile / 4) * 16);
        for y in 0..16 {
            for x in 0..16 {
                pixels[y * 128 + tile * 16 + x] = sheet.pixels[(top + y) * 64 + left + x];
            }
        }
    }
    ColorImage::new([128, 16], pixels)
}

/// A 16x16 green slime, four frames side by side.
fn slime() -> ColorImage {
    let mut picture = mushroom();
    for pixel in &mut picture.pixels {
        if *pixel == Color32::from_rgb(0xd9, 0x4a, 0x4a) {
            *pixel = Color32::from_rgb(0x5d, 0xa1, 0x4a);
        }
    }
    picture
}

fn sprite(ui: &mut Ui) {
    draw(ui, "item-sprite-editor", false);
}

fn sprite_empty(ui: &mut Ui) {
    draw(ui, "item-sprite-editor", true);
}

fn map(ui: &mut Ui) {
    draw(ui, "item-map-editor", false);
}

fn map_empty(ui: &mut Ui) {
    draw(ui, "item-map-editor", true);
}

fn cut(ui: &mut Ui) {
    draw(ui, "item-clip-timeline", false);
}

fn cut_empty(ui: &mut Ui) {
    draw(ui, "item-clip-timeline", true);
}

/// A list, a form and a raster, as an agent composes a character panel: a
/// header with actions and the agent's badge, the cast in a card, and the
/// open character's fields, tools, palette and picture.
fn form_doc() -> Value {
    json!({"pipeui": 1, "id": "art", "title": "Art",
      "schemas": {"fields": {"type": "object", "properties": {
          "name": {"type": "string"}, "role": {"type": "string"}}}},
      "ui": {"kind": "column", "gap": 12, "children": [
        {"kind": "row", "children": [
          {"kind": "text", "text": "Art", "style": "title"},
          {"kind": "button", "id": "new", "label": "New Character", "style": "primary"},
          {"kind": "button", "id": "newset", "label": "New Tileset"},
          {"kind": "button", "id": "again", "label": "Regenerate Character"},
          {"kind": "badge", "id": "agent", "text": "sprite-artist: ready", "level": "ok"}
        ]},
        {"kind": "text", "style": "caption",
         "text": "Pick a character or tileset to edit its pixels, or press New to have the agent make one."},
        {"kind": "split", "ratio": 0.3, "children": [
          {"kind": "card", "title": "Cast", "children": [{"kind": "table", "id": "cast"}]},
          {"kind": "column", "gap": 8, "children": [
            {"kind": "text", "style": "heading", "text": "Editing Mushroom"},
            {"kind": "form", "id": "fields", "schema": "fields", "submit_label": "Save fields"},
            {"kind": "row", "children": [
              {"kind": "segmented", "id": "tool", "label": "Tool", "options": [
                {"value": "pencil", "label": "Pencil"}, {"value": "eraser", "label": "Eraser"},
                {"value": "fill", "label": "Fill"}, {"value": "line", "label": "Line"},
                {"value": "picker", "label": "Picker"}]},
              {"kind": "button", "id": "undo", "label": "Undo", "disabled": true},
              {"kind": "button", "id": "redo", "label": "Redo", "disabled": true},
              {"kind": "button", "id": "save", "label": "Save"},
              {"kind": "badge", "id": "saved", "text": "Saved", "level": "ok"}
            ]},
            {"kind": "swatches", "id": "colors", "label": "Colors", "items":
              ["#1b1b24", "#f4f1e8", "#d94a4a", "#f0c83c", "#5da14a", "#3f7fc8", "#8a5cc8"]},
            {"kind": "raster", "id": "picture", "size": "64x16", "height": 440,
             "src": "art/mushroom.png", "label": "The character's picture"}
          ]}
        ]}
      ]}})
}

/// What the document's ports hold: the cast and the open character.
fn form_updates() -> Vec<Update> {
    let port = |node: &str, port: &str, value: Value| Update::Port {
        node: node.to_owned(),
        port: port.to_owned(),
        signal: Signal::Value(Payload::json(&value)),
    };
    vec![
        port(
            "cast",
            "value",
            json!({"columns": [{"key": "name", "label": "Name"}, {"key": "role", "label": "Role"},
                               {"key": "sprite", "label": "Sprite"}],
                   "rows": [
                       {"$key": "a", "$selected": true, "name": "Mushroom", "role": "Hero", "sprite": "made"},
                       {"$key": "b", "name": "Slime", "role": "Pest", "sprite": "made"},
                       {"$key": "c", "name": "Bat", "role": "Scout", "sprite": "not made yet"}]}),
        ),
        port("fields", "value", json!({"name": "Mushroom", "role": "Hero"})),
    ]
}

fn form(ui: &mut Ui) {
    let key = format!("form {} {}", ui.visuals().dark_mode, ui.available_width());
    VIEWS.with(|views| {
        let mut views = views.borrow_mut();
        let (view, host) = views.entry(key).or_insert_with(|| {
            let reader = pipe_recipes::get("item-sprite-editor").expect("a recipe").reader();
            let compiled = compile(&form_doc(), &Catalog::baseline(), &reader)
                .expect("the panel compiles");
            let mut view = PanelView::new(&compiled);
            view.apply(form_updates());
            let mut host = StandaloneHost::new(theme(ui));
            host.images.get(&ImageRequest {
                node: None,
                source: ImageSource::Path("art/mushroom.png"),
                pixels: true,
            });
            host.images
                .insert(ui.ctx(), ImageKey::Path("art/mushroom.png".to_owned()), mushroom());
            (view, host)
        });
        view.show(ui, host);
    });
}
