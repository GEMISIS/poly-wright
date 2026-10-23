//! pipeui's editor recipes as a panel shows them, each composed from the
//! editing primitives and run through its own pipes: a sprite in
//! sprite-editor, a level in tile-map over a made-up tileset, and a cut in
//! clip-timeline with its playhead partway through.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use eframe::egui::{Color32, ColorImage, Ui};
use pipeui_egui::pipeui_core::catalog::Catalog;
use pipeui_egui::pipeui_core::compile::compile;
use pipeui_egui::pipeui_core::engine::{Effect, Engine, Input, Update};
use pipeui_egui::pipeui_core::host::AssetReader;
use pipeui_egui::pipeui_core::payload::{ContentHash, Payload, Signal};
use pipeui_egui::pipeui_core::recipes;
use pipeui_egui::pipeui_core::wellknown::FileRef;
use pipeui_egui::{ImageKey, ImageRequest, ImageSource, PanelView, StandaloneHost, Theme};
use polywright_ui::theme::series::{DARK_SERIES, LIGHT_SERIES};
use polywright_ui::theme::{Text, colors, radius, space};
use serde_json::{Value, json};

use super::{Kind, Scene};

/// The editor scenes.
pub fn scenes() -> Vec<Scene> {
    vec![
        Scene {
            name: "editor-sprite",
            kind: Kind::Ui(sprite),
        },
        Scene {
            name: "editor-tile-map",
            kind: Kind::Ui(tile_map),
        },
        Scene {
            name: "editor-clip-timeline",
            kind: Kind::Ui(clip_timeline),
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

/// The mushroom as a strip of four frames, bobbing a pixel up and down.
pub(super) fn mushroom() -> ColorImage {
    let color = |letter: char| match letter {
        'k' => Color32::from_rgb(0x2b, 0x1d, 0x2e),
        'r' => Color32::from_rgb(0xd9, 0x4a, 0x4a),
        'w' => Color32::from_rgb(0xf4, 0xf1, 0xe8),
        's' => Color32::from_rgb(0xf2, 0xd7, 0xb6),
        _ => Color32::TRANSPARENT,
    };
    let mut pixels = vec![Color32::TRANSPARENT; 64 * 16];
    for (frame, lift) in [0usize, 1, 0, 1].into_iter().enumerate() {
        for (y, row) in MUSHROOM.iter().enumerate().skip(lift) {
            for (x, letter) in row.chars().enumerate() {
                pixels[(y - lift) * 64 + frame * 16 + x] = color(letter);
            }
        }
    }
    ColorImage::new([64, 16], pixels)
}

/// A tileset of eight 16x16 tiles, four across: grass, dirt, water, stone,
/// wall, flowers, sand, shadow; each speckled so its pattern shows.
pub(super) fn tileset() -> ColorImage {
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
    let mut pixels = vec![Color32::TRANSPARENT; 64 * 32];
    for (index, (base, speck)) in tiles.iter().enumerate() {
        let (left, top) = ((index % 4) * 16, (index / 4) * 16);
        for y in 0..16 {
            for x in 0..16 {
                let specked = (x * 3 + y * 5 + index) % 7 == 0;
                pixels[(top + y) * 64 + left + x] = if specked { *speck } else { *base };
            }
        }
    }
    ColorImage::new([64, 32], pixels)
}

/// A 24x16 level: grass with a river and a dirt path, walls and flowers on
/// top, a spawn, a chest and an exit.
fn level() -> Value {
    let (width, height) = (24, 16);
    let mut ground = vec![0; width * height];
    let mut top = vec![-1; width * height];
    for y in 0..height {
        let river = 14 + (y % 3) / 2;
        ground[y * width + river] = 2;
        ground[y * width + river + 1] = 2;
    }
    for x in 0..width {
        ground[8 * width + x] = if (14..=15).contains(&x) { 3 } else { 1 };
    }
    for x in 2..9 {
        top[3 * width + x] = 4;
        top[12 * width + x] = 4;
    }
    for at in [4 * width + 19, 5 * width + 21, 12 * width + 18, 13 * width + 20, width + 3] {
        top[at] = 5;
    }
    json!({
        "width": width, "height": height, "tile_width": 16, "tile_height": 16,
        "tileset": "art/tiles.png",
        "layers": [{"name": "ground", "tiles": ground}, {"name": "decor", "tiles": top}],
        "objects": [
            {"id": "spawn", "type": "spawn", "x": 2.5, "y": 8.5, "properties": {}},
            {"id": "chest", "type": "chest", "x": 6.5, "y": 6.5, "properties": {"gold": 30}},
            {"id": "exit", "type": "exit", "x": 22.5, "y": 8.5, "properties": {}}
        ]
    })
}

/// A short cut: three shots, music under them, two title cards.
fn cut() -> Value {
    json!({"lanes": [
        {"id": "v1", "name": "Shots", "kind": "video", "spans": [
            {"id": "c1", "src": "media/opening.mp4", "name": "Opening", "start": 0, "duration": 4.5},
            {"id": "c2", "src": "media/forest.mp4", "name": "Forest", "start": 4.5, "in": 2, "duration": 6},
            {"id": "c3", "src": "media/village.mp4", "name": "Village", "start": 10.5, "duration": 5}
        ]},
        {"id": "a1", "name": "Music", "kind": "audio", "spans": [
            {"id": "m1", "src": "media/theme.mp3", "name": "Theme", "start": 0, "duration": 15.5}
        ]},
        {"id": "t1", "name": "Titles", "kind": "image", "spans": [
            {"id": "i1", "src": "art/title.png", "name": "Title card", "start": 1, "duration": 3},
            {"id": "i2", "src": "art/credits.png", "name": "Credits", "start": 12, "duration": 3.5}
        ]}
    ]})
}

/// The shell's palette and type scale as pipeui's theme, as a project
/// window gives its panels.
pub(super) fn theme(ui: &Ui) -> Theme {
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
        label_gap: space::S4,
        field_gap: space::S12,
        group_gap: space::S16,
        section_gap: space::S20,
        card_padding: space::S16,
        grid_min_cell: 160.0,
        body_size: Text::Body.size(),
        mono_size: Text::Mono.size(),
        caption_size: Text::Caption.size(),
        heading_size: Text::Headline.size(),
        title_size: Text::Title.size(),
    }
}

/// A recipe running: its view, host and engine, and the project's files.
struct Running {
    view: PanelView,
    host: StandaloneHost,
    engine: Engine,
    files: BTreeMap<String, Vec<u8>>,
    /// Updates sent once the panel has drawn: what the user did.
    script: Vec<Update>,
}

impl Running {
    /// Feed `input` to the engine and answer what it asks from memory.
    fn input(&mut self, input: Input) {
        let mut queue = vec![input];
        while let Some(input) = queue.pop() {
            for effect in self.engine.input(input) {
                queue.extend(self.effect(effect));
            }
        }
    }

    /// Carry out `effect`; what it answers.
    fn effect(&mut self, effect: Effect) -> Option<Input> {
        match effect {
            Effect::Present(updates) => {
                self.view.apply(updates);
                None
            }
            Effect::ReadFile { node, path } => {
                let bytes = self.files.get(path.as_str()).map(|b| Arc::from(&b[..]));
                Some(Input::FileRead {
                    node,
                    path,
                    result: Ok(bytes),
                })
            }
            Effect::ListFiles { node, globs } => {
                let listed = |path: &&String| {
                    globs.iter().any(|glob| path.starts_with(glob.trim_end_matches('*')))
                };
                let files = self.files.keys().filter(listed).map(|path| {
                    serde_json::from_value::<FileRef>(json!({"path": path})).expect("a file ref")
                });
                Some(Input::FilesListed {
                    node,
                    result: Ok(files.collect()),
                })
            }
            Effect::WriteFile { node, path, data, .. } => Some(Input::FileWritten {
                node,
                path,
                result: Ok(ContentHash::of(&data)),
            }),
            Effect::LoadState { node, .. } => Some(Input::StateLoaded {
                node,
                result: Ok(None),
            }),
            Effect::PrepareTransform(spec) => Some(Input::TransformReady {
                node: spec.node,
                error: None,
            }),
            Effect::RunTransform { run, .. } => Some(Input::TransformDone {
                run,
                result: Ok(Vec::new()),
            }),
            _ => None,
        }
    }

    /// Draw a frame, handing what the view emitted to the engine.
    fn show(&mut self, ui: &mut Ui) {
        let events = self.view.show(ui, &mut self.host);
        for event in events {
            self.input(Input::Element(event));
        }
        if !self.script.is_empty() {
            let script = std::mem::take(&mut self.script);
            self.view.apply(script);
        }
    }
}

thread_local! {
    /// Each recipe running, by name, theme and width.
    static RUNNING: RefCell<HashMap<String, Running>> = RefCell::new(HashMap::new());
}

/// Run recipe `name` with `files` in the project, `pictures` decoded and
/// `script` sent once it has drawn, kept from frame to frame as a project
/// window keeps its panels.
fn run(
    ui: &mut Ui,
    name: &str,
    files: Vec<(&str, Vec<u8>)>,
    pictures: Vec<(&str, ColorImage)>,
    script: Vec<Update>,
) {
    let recipe = recipes::get(name).expect("a recipe");
    let shown = Document { name, doc: &recipe.document(), assets: &recipe.reader() };
    run_document(ui, shown, files, pictures, script);
}

/// A panel document to run: its name, the document and its assets.
pub(super) struct Document<'a> {
    pub name: &'a str,
    pub doc: &'a Value,
    pub assets: &'a dyn AssetReader,
}

/// Run the panel `shown` as [`run`] runs a recipe.
pub(super) fn run_document(
    ui: &mut Ui,
    shown: Document<'_>,
    files: Vec<(&str, Vec<u8>)>,
    pictures: Vec<(&str, ColorImage)>,
    script: Vec<Update>,
) {
    let key = format!("{} {} {}", shown.name, ui.visuals().dark_mode, ui.available_width());
    RUNNING.with(|running| {
        let mut running = running.borrow_mut();
        let panel = running.entry(key).or_insert_with(|| {
            let compiled = compile(shown.doc, &Catalog::baseline(), shown.assets)
                .expect("the panel compiles");
            let mut host = StandaloneHost::new(theme(ui));
            for (path, picture) in pictures {
                // Asked for with its pixels first, as a raster asks, so the
                // cache keeps them when the picture goes in.
                let request = ImageRequest {
                    node: None,
                    source: ImageSource::Path(path),
                    pixels: true,
                };
                host.images.get(&request);
                host.images
                    .insert(ui.ctx(), ImageKey::Path(path.to_owned()), picture);
            }
            let mut panel = Running {
                view: PanelView::new(&compiled),
                host,
                engine: Engine::new(compiled),
                files: files.into_iter().map(|(p, b)| (p.to_owned(), b)).collect(),
                script,
            };
            panel.input(Input::Tick { now_ms: 0 });
            panel.input(Input::Open);
            panel
        });
        panel.show(ui);
    });
}

/// An event on `node.port`.
pub(super) fn event(node: &str, port: &str, value: Value) -> Update {
    Update::Port {
        node: node.to_owned(),
        port: port.to_owned(),
        signal: Signal::Event(Payload::json(&value)),
    }
}

fn sprite(ui: &mut Ui) {
    let select = json!({"op": "select", "x": 3, "y": 2, "width": 10, "height": 7});
    let script = vec![event("sprite", "ops", select)];
    run(ui, "sprite-editor", Vec::new(), vec![("art/hero.png", mushroom())], script);
}

fn tile_map(ui: &mut Ui) {
    let file = serde_json::to_vec(&level()).expect("a level");
    let files = vec![("levels/level-1.json", file)];
    run(ui, "tile-map", files, vec![("art/tiles.png", tileset())], Vec::new());
}

fn clip_timeline(ui: &mut Ui) {
    let file = serde_json::to_vec(&cut()).expect("a cut");
    let files = vec![
        ("edit/cut.json", file),
        ("media/opening.mp4", Vec::new()),
        ("media/forest.mp4", Vec::new()),
        ("media/village.mp4", Vec::new()),
        ("media/theme.mp3", Vec::new()),
    ];
    let title = ColorImage::new([16, 9], vec![Color32::from_rgb(0x2e, 0x24, 0x40); 16 * 9]);
    let script = vec![event("cut", "seek", json!(6.0))];
    run(ui, "clip-timeline", files, vec![("art/title.png", title)], script);
}
