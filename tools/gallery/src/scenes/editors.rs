//! pipeui's native editors as a panel shows them, each on its own: a
//! sprite in `pixel_canvas`, a level in `tile_map` over a made-up tileset,
//! and a cut in `timeline` with its playhead partway through.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};

use eframe::egui::{Color32, ColorImage, Ui};
use pipeui_egui::pipeui_core::compile::Compiled;
use pipeui_egui::pipeui_core::diag::Report;
use pipeui_egui::pipeui_core::doc;
use pipeui_egui::pipeui_core::engine::Update;
use pipeui_egui::pipeui_core::payload::{Payload, Signal};
use pipeui_egui::{ImageKey, ImageRequest, ImageSource, PanelView, StandaloneHost, Theme};
use polywright_ui::theme::series::{DARK_SERIES, LIGHT_SERIES};
use polywright_ui::theme::{Text, colors, radius, space};
use serde_json::{Value, json};

use super::{Kind, Scene};

/// The editor scenes.
pub fn scenes() -> Vec<Scene> {
    vec![
        Scene {
            name: "editor-pixel-canvas",
            kind: Kind::Ui(pixel_canvas),
        },
        Scene {
            name: "editor-tile-map",
            kind: Kind::Ui(tile_map),
        },
        Scene {
            name: "editor-timeline",
            kind: Kind::Ui(timeline),
        },
    ]
}

/// A 16x16 mushroom, one letter per pixel: k outline, r cap, w spots,
/// s stem.
const MUSHROOM: [&str; 16] = [
    "................",
    ".....kkkkkk.....",
    "...kkrrrrrrkk...",
    "..krrwwrrrrwwrk.",
    ".krrrwwrrrrwwrrk",
    ".krrrrrrrrrrrrrk",
    "krwwrrrrrrrrwwrk",
    "krwwrrrrrrrrwwrk",
    ".kkrrrrrrrrrrkk.",
    "...kkkkkkkkkk...",
    "....kssssssk....",
    "....kskssksk....",
    "....kssssssk....",
    "....kssssssk....",
    ".....kkkkkk.....",
    "................",
];

/// The mushroom as a picture.
fn mushroom() -> ColorImage {
    let color = |letter: char| match letter {
        'k' => Color32::from_rgb(0x2b, 0x1d, 0x2e),
        'r' => Color32::from_rgb(0xd9, 0x4a, 0x4a),
        'w' => Color32::from_rgb(0xf4, 0xf1, 0xe8),
        's' => Color32::from_rgb(0xf2, 0xd7, 0xb6),
        _ => Color32::TRANSPARENT,
    };
    let pixels = MUSHROOM.iter().flat_map(|row| row.chars().map(color)).collect();
    ColorImage::new([16, 16], pixels)
}

/// A tileset of eight 8x8 tiles, four across: grass, dirt, water, stone,
/// wall, flowers, sand, shadow; each speckled so its pattern shows.
fn tileset() -> ColorImage {
    let tiles: [(Color32, Color32); 8] = [
        (Color32::from_rgb(0x5d, 0xa1, 0x4a), Color32::from_rgb(0x4c, 0x8a, 0x3c)),
        (Color32::from_rgb(0x9a, 0x6b, 0x3f), Color32::from_rgb(0x85, 0x5a, 0x33)),
        (Color32::from_rgb(0x3f, 0x7f, 0xc8), Color32::from_rgb(0x5a, 0x97, 0xdc)),
        (Color32::from_rgb(0x8c, 0x8c, 0x94), Color32::from_rgb(0x74, 0x74, 0x7c)),
        (Color32::from_rgb(0x5a, 0x4a, 0x4a), Color32::from_rgb(0x3e, 0x32, 0x32)),
        (Color32::from_rgb(0x5d, 0xa1, 0x4a), Color32::from_rgb(0xf0, 0xc8, 0x3c)),
        (Color32::from_rgb(0xe3, 0xcf, 0x8a), Color32::from_rgb(0xd2, 0xbb, 0x72)),
        (Color32::from_rgb(0x2e, 0x3a, 0x2e), Color32::from_rgb(0x26, 0x30, 0x26)),
    ];
    let mut pixels = vec![Color32::TRANSPARENT; 32 * 16];
    for (index, (base, speck)) in tiles.iter().enumerate() {
        let (left, top) = ((index % 4) * 8, (index / 4) * 8);
        for y in 0..8 {
            for x in 0..8 {
                let specked = (x * 3 + y * 5 + index) % 7 == 0;
                pixels[(top + y) * 32 + left + x] = if specked { *speck } else { *base };
            }
        }
    }
    ColorImage::new([32, 16], pixels)
}

/// A 20x12 level: grass with a river and a dirt path, walls and flowers on
/// top, a spawn, a chest and an exit.
fn level() -> Value {
    let (width, height) = (20, 12);
    let mut ground = vec![0; width * height];
    let mut top = vec![-1; width * height];
    for y in 0..height {
        let river = 11 + (y % 3) / 2;
        ground[y * width + river] = 2;
        ground[y * width + river + 1] = 2;
    }
    for x in 0..width {
        ground[6 * width + x] = if (11..=12).contains(&x) { 3 } else { 1 };
    }
    for x in 2..8 {
        top[2 * width + x] = 4;
        top[9 * width + x] = 4;
    }
    for at in [3 * width + 15, 4 * width + 17, 9 * width + 14, 10 * width + 16, 1 * width + 3] {
        top[at] = 5;
    }
    json!({
        "width": width, "height": height, "tile_width": 8, "tile_height": 8,
        "tileset": "art/tiles.png",
        "layers": [{"name": "ground", "tiles": ground}, {"name": "decor", "tiles": top}],
        "objects": [
            {"id": "spawn", "type": "spawn", "x": 2.5, "y": 6.5, "properties": {}},
            {"id": "chest", "type": "chest", "x": 5.5, "y": 4.5, "properties": {"gold": 30}},
            {"id": "exit", "type": "exit", "x": 18.5, "y": 6.5, "properties": {}}
        ]
    })
}

/// A short cut: three shots, music under them, two title cards.
fn cut() -> Value {
    json!({"tracks": [
        {"id": "v1", "name": "Shots", "kind": "video", "clips": [
            {"id": "c1", "src": "media/opening.mp4", "name": "Opening", "start": 0, "in": 0, "out": 4.5},
            {"id": "c2", "src": "media/forest.mp4", "name": "Forest", "start": 4.5, "in": 2, "out": 8},
            {"id": "c3", "src": "media/village.mp4", "name": "Village", "start": 10.5, "in": 0, "out": 5}
        ]},
        {"id": "a1", "name": "Music", "kind": "audio", "clips": [
            {"id": "m1", "src": "media/theme.mp3", "name": "Theme", "start": 0, "in": 0, "out": 15.5}
        ]},
        {"id": "t1", "name": "Titles", "kind": "image", "clips": [
            {"id": "i1", "src": "art/title.png", "name": "Title card", "start": 1, "out": 3},
            {"id": "i2", "src": "art/credits.png", "name": "Credits", "start": 12, "out": 3.5}
        ]}
    ]})
}

/// The shell's palette and type scale as pipeui's theme, as a project
/// window gives its panels.
fn theme(ui: &Ui) -> Theme {
    let p = colors(ui);
    let series = match ui.visuals().dark_mode {
        true => DARK_SERIES.to_vec(),
        false => LIGHT_SERIES.to_vec(),
    };
    Theme {
        text: p.text,
        text_secondary: p.text_secondary,
        text_tertiary: p.text_tertiary,
        raised: p.raised,
        raised_hover: p.raised_hover,
        inset: p.inset,
        hairline: p.hairline,
        border: p.border,
        accent: p.accent,
        ok: p.success,
        info: p.info,
        warn: p.warning,
        error: p.danger,
        pending: p.secondary,
        series,
        radius: radius::CARD,
        gap: space::S8,
        body_size: Text::Body.size(),
        mono_size: Text::Mono.size(),
        caption_size: Text::Caption.size(),
        heading_size: Text::Headline.size(),
        title_size: Text::Title.size(),
    }
}

/// Draw `ui` (an element tree) as a panel, with `values` on its ports and
/// `pictures` decoded, every frame anew.
fn panel(
    ui: &mut Ui,
    element: Value,
    values: Vec<(&str, &str, Signal)>,
    pictures: Vec<(&str, ColorImage)>,
) {
    // Kept from frame to frame, as a project window keeps its panels: the
    // editors' textures live as long as their state.
    let key = format!("{element} {} {}", ui.visuals().dark_mode, ui.available_width());
    SHOWN.with(|shown| {
        let mut shown = shown.borrow_mut();
        let (view, host) = shown
            .entry(key)
            .or_insert_with(|| made(ui, element, values, pictures));
        view.show(ui, host);
    });
}

thread_local! {
    /// Each panel drawn, with its host, by its element, theme and width.
    static SHOWN: RefCell<HashMap<String, (PanelView, StandaloneHost)>> =
        RefCell::new(HashMap::new());
}

/// A panel of `element` with `values` on its ports, and a host holding
/// `pictures` decoded.
fn made(
    ui: &Ui,
    element: Value,
    values: Vec<(&str, &str, Signal)>,
    pictures: Vec<(&str, ColorImage)>,
) -> (PanelView, StandaloneHost) {
    let document = json!({"pipeui": 1, "id": "editor", "title": "Editor", "ui": element});
    let compiled = Compiled {
        doc: doc::parse_value(&document).expect("the scene's panel parses"),
        nodes: BTreeMap::new(),
        edges: Vec::new(),
        order: Vec::new(),
        open_targets: Vec::new(),
        warnings: Report::new(),
    };
    let mut view = PanelView::new(&compiled);
    view.apply(
        values
            .into_iter()
            .map(|(node, port, signal)| Update::Port {
                node: node.to_owned(),
                port: port.to_owned(),
                signal,
            })
            .collect(),
    );
    let mut host = StandaloneHost::new(theme(ui));
    for (path, picture) in pictures {
        // Asked for with its pixels first, as an editor asks, so the cache
        // keeps them when the picture goes in.
        let request = ImageRequest {
            node: None,
            source: ImageSource::Path(path),
            pixels: true,
        };
        host.images.get(&request);
        host.images
            .insert(ui.ctx(), ImageKey::Path(path.to_owned()), picture);
    }
    (view, host)
}

fn pixel_canvas(ui: &mut Ui) {
    let element = json!({"kind": "pixel_canvas", "id": "sprite", "src": "art/mushroom.png",
        "height": 420, "label": "Mushroom sprite"});
    panel(ui, element, Vec::new(), vec![("art/mushroom.png", mushroom())]);
}

fn tile_map(ui: &mut Ui) {
    let element = json!({"kind": "tile_map", "id": "level", "object_types": ["spawn", "chest", "exit"],
        "height": 420, "label": "Level"});
    let values = vec![("level", "value", Signal::Value(Payload::json(&level())))];
    panel(ui, element, values, vec![("art/tiles.png", tileset())]);
}

fn timeline(ui: &mut Ui) {
    let element = json!({"kind": "timeline", "id": "cut", "height": 420, "label": "Cut"});
    let values = vec![
        ("cut", "value", Signal::Value(Payload::json(&cut()))),
        ("cut", "seek", Signal::Event(Payload::json(&json!(6.0)))),
    ];
    let title = ColorImage::new([16, 9], vec![Color32::from_rgb(0x2e, 0x24, 0x40); 16 * 9]);
    panel(ui, element, values, vec![("art/title.png", title)]);
}
