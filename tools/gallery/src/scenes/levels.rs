//! A levels panel as an agent composes it (a split of a level list and a
//! column of cards: the level's fields, its map with a tool row, its
//! background), run through its own pipes by the smoke test's engine: with
//! no level open, and with one open. The panel is `levels.json`, a real
//! one with its agent and script nodes taken out.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};

use eframe::egui::Ui;
use pipeui_egui::pipeui_core::engine::Update;
use pipeui_egui::{PanelView, StandaloneHost};
use pipeui_wasm::{RunnerOptions, WasmRunner};
use polywright_core::pipe_recipes;
use serde_json::{Value, json};

use super::editors::theme;
use super::{Kind, Scene};

/// The levels panel scenes.
pub fn scenes() -> Vec<Scene> {
    vec![
        Scene {
            name: "levels-empty",
            kind: Kind::Ui(empty),
        },
        Scene {
            name: "levels-open",
            kind: Kind::Ui(open),
        },
        Scene {
            name: "panel-polish",
            kind: Kind::Ui(polish),
        },
    ]
}

thread_local! {
    /// Each view drawn, by state, theme and width.
    static VIEWS: RefCell<HashMap<String, (PanelView, StandaloneHost)>> =
        RefCell::new(HashMap::new());
}

/// `levels` levels, as an `items` source sends them.
fn items(levels: usize) -> BTreeMap<String, Value> {
    let level = json!({"key": "level/forest", "kind": "level", "id": "forest",
        "fields": {"title": "Mushroom Forest", "theme": "mushroom forest",
                   "objective": "Find the exit"},
        "parts": [], "refs": []});
    let items = if levels == 0 { vec![] } else { vec![level] };
    BTreeMap::from([("level".to_owned(), json!({"kind": "level", "items": items}))])
}

/// Draw the panel with `levels` levels.
fn draw(ui: &mut Ui, levels: usize) {
    let key = format!("{levels} {} {}", ui.visuals().dark_mode, ui.available_width());
    VIEWS.with(|views| {
        let mut views = views.borrow_mut();
        let (view, host) = views.entry(key).or_insert_with(|| {
            let doc: Value = serde_json::from_str(include_str!("levels.json")).expect("json");
            let reader = pipe_recipes::get("item-sprite-editor").expect("a recipe").reader();
            let runner = WasmRunner::new(RunnerOptions::default());
            let states =
                polywright_project_agent::panel_states(&doc, &reader, &runner, items(levels));
            let compiled = states.compiled.expect("the panel compiles");
            let mut view = PanelView::new(&compiled);
            let updates: Vec<Update> = match levels {
                0 => states.empty,
                _ => states.populated,
            };
            view.apply(updates);
            (view, StandaloneHost::new(theme(ui)))
        });
        view.show(ui, host);
    });
}

fn empty(ui: &mut Ui) {
    draw(ui, 0);
}

fn open(ui: &mut Ui) {
    draw(ui, 1);
}

/// A status line given an object, a form whose schema lists its fields in
/// its own order with defaults and a least, and an image with no picture.
fn polish(ui: &mut Ui) {
    let key = format!("polish {} {}", ui.visuals().dark_mode, ui.available_width());
    VIEWS.with(|views| {
        let mut views = views.borrow_mut();
        let (view, host) = views.entry(key).or_insert_with(|| {
            let doc = json!({"pipeui": 1, "id": "hero", "title": "Hero",
              "schemas": {"hero": {"type": "object",
                "x-order": ["name", "role", "health", "movement_speed", "description"],
                "properties": {
                  "description": {"type": "string", "format": "textarea",
                                  "description": "A line for the codex"},
                  "health": {"type": "integer", "minimum": 1, "default": 10},
                  "movement_speed": {"type": "number", "minimum": 0.5, "default": 2.5,
                                     "description": "Tiles per second"},
                  "name": {"type": "string"},
                  "role": {"enum": ["Hero", "Pest", "Scout"], "default": "Hero"}}}},
              "ui": {"kind": "column", "gap": 8, "children": [
                {"kind": "text", "id": "status", "style": "caption", "text": "waiting"},
                {"kind": "card", "title": "Details", "collapsible": true, "children": [
                  {"kind": "form", "id": "hero-form", "schema": "hero"}]},
                {"kind": "card", "title": "Details (folded)", "collapsible": true,
                 "collapsed": true, "children": []},
                {"kind": "image", "id": "pic", "alt": "Level background", "height": 120}
              ]}});
            let reader = pipe_recipes::get("item-sprite-editor").expect("a recipe").reader();
            let compiled = pipeui_egui::pipeui_core::compile::compile(
                &doc,
                &pipeui_egui::pipeui_core::catalog::Catalog::baseline(),
                &reader,
            )
            .expect("the panel compiles");
            let mut view = PanelView::new(&compiled);
            let port = |node: &str, port: &str, value: Value| Update::Port {
                node: node.to_owned(),
                port: port.to_owned(),
                signal: pipeui_egui::pipeui_core::payload::Signal::Value(
                    pipeui_egui::pipeui_core::payload::Payload::json(&value),
                ),
            };
            view.apply(vec![
                port("status", "value", json!({"level": "pending", "text": "Started Compose sound"})),
                port("hero-form", "value", json!({"name": "Mira", "health": 0})),
            ]);
            (view, StandaloneHost::new(theme(ui)))
        });
        view.show(ui, host);
    });
}
