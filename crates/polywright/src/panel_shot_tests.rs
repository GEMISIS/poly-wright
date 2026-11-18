//! Written panels drawn off screen on a real GPU: the built-in presets and
//! a sprite editor, empty and with a test project's items, read back as
//! PNGs as wide as asked for and as tall as their page. The pictures are
//! left in the system's temporary folder (`polywright-panel-shots/`) to
//! look at.

use std::path::{Path, PathBuf};

use image::GenericImageView;
use panel_spec::PanelSpec;
use polywright_context::Store;
use polywright_context::backend::FsItems;
use polywright_core::worker::{KindView, ModelSnapshot};
use polywright_project_agent::{NoMedia, SHOT_SIZE, SceneMedia, StoreMedia};
use serde_json::{Map, json};

use super::*;

/// `pixels`, rows of letters each a color (`.` clear), scaled up `scale`
/// times, as PNG bytes.
fn painted(pixels: &[&str], scale: u32, color: impl Fn(char) -> [u8; 4]) -> Vec<u8> {
    let (width, height) = (pixels[0].len() as u32, pixels.len() as u32);
    let picture = image::RgbaImage::from_fn(width * scale, height * scale, |x, y| {
        let letter = pixels[(y / scale) as usize].as_bytes()[(x / scale) as usize] as char;
        image::Rgba(color(letter))
    });
    let mut bytes = std::io::Cursor::new(Vec::new());
    picture
        .write_to(&mut bytes, image::ImageFormat::Png)
        .unwrap();
    bytes.into_inner()
}

/// The magenta the test project's pictures are painted in, nowhere in the
/// theme.
const MAGENTA: [u8; 4] = [255, 0, 255, 255];

/// Where the pictures are left.
fn shots() -> PathBuf {
    let dir = std::env::temp_dir().join("polywright-panel-shots");
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Write `bytes` at `path` under `root`.
fn put(root: &Path, path: &str, bytes: &[u8]) {
    let file = root.join(path);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, bytes).unwrap();
}

/// A project at `root` with two entries, each with a name and a magenta
/// picture, and a tileset asset.
fn project(root: &Path) -> Store {
    put(
        root,
        ".polywright/kinds/entry.yaml",
        b"id: entry\nname: Entry\nfields: { type: object, properties: { name: { type: string }, notes: { type: string } } }\nparts:\n  - { name: picture, accepts: [\"image/*\"] }\n",
    );
    put(
        root,
        ".polywright/kinds/asset.yaml",
        b"id: asset\nname: Asset\nparts:\n  - { name: picture, accepts: [\"image/*\"] }\n",
    );
    let picture = painted(&["mm", "mm"], 8, |_| MAGENTA);
    for (kind, id, name) in [
        ("entry", "a", "First"),
        ("entry", "b", "Second"),
        ("asset", "tiles", "Tiles"),
    ] {
        let path = format!("art/{id}.png");
        put(root, &path, &picture);
        let record = format!(
            "id: {id}\nkind: {kind}\nfields: {{ name: {name}, notes: A sample }}\nparts:\n  - {{ slot: picture, path: {path}, sha256: \"{}\", mime_type: image/png, size: {} }}\n",
            "0".repeat(64),
            picture.len()
        );
        put(
            root,
            &format!(".polywright/items/{kind}/{id}.yaml"),
            record.as_bytes(),
        );
    }
    Store::new(Arc::new(FsItems::new(root)))
}

/// The views' model of `store`: each kind's schema, and its items.
fn model(store: &Store) -> ModelSnapshot {
    let mut model = ModelSnapshot::default();
    for def in store.catalog().unwrap().kinds() {
        let view = KindView {
            schema: def.fields.clone(),
            policy: def.policy,
            extends: def.extends.as_ref().map(ToString::to_string),
        };
        model.kinds.insert(def.id.to_string(), view);
    }
    model
        .pickable
        .push("entry", "entry/a", "First", serde_json::Map::new());
    model
}

/// Draw `spec`, empty and with the items of `store`; each picture is left
/// as `<name>-empty.png` and `<name>.png`, and checked to be a picture
/// [`SHOT_SIZE`] wide and as tall as its page ([`page_height`]), cut into
/// screens of at most the window ([`screens_of`]), with
/// something on it. The picture with items.
fn draw(name: &str, spec: &PanelSpec, store: &Store) -> image::RgbaImage {
    let camera = OffscreenCamera::new(None);
    let named = spec.bindings.clone();
    let slices = |binding: &Binding, state: &ViewState| {
        store
            .resolve(binding, state, &named)
            .unwrap_or_else(|error| ModelSlice::Empty {
                hint: error.message,
            })
    };
    let root = store.root().unwrap();
    let media = StoreMedia::new(&root, store);
    let empty = |_: &Binding, _: &ViewState| ModelSlice::Empty {
        hint: "Nothing yet.".to_owned(),
    };
    let full = model(store);
    let blank = ModelSnapshot::default();
    let scenes = [
        (
            "-empty",
            Scene {
                spec,
                model: &blank,
                slices: &empty,
                media: &NoMedia,
                tabs: &[],
            },
        ),
        (
            "",
            Scene {
                spec,
                model: &full,
                slices: &slices,
                media: &media,
                tabs: &[],
            },
        ),
    ];
    let mut last = None;
    for (suffix, scene) in scenes {
        let shot = camera.shoot(&scene, SHOT_SIZE).unwrap();
        // Each panel settles and fits its window: nothing is measured cut
        // off.
        assert!(shot.settled, "{name}{suffix} did not settle");
        assert!(shot.cut.is_empty(), "{name}{suffix}: {:?}", shot.cut);
        let page = page_height(shot.height, SHOT_SIZE[1]);
        let cuts = screens_of(shot.height, SHOT_SIZE[1]);
        let sizes: Vec<(u32, u32)> = shot.screens.iter().map(|png| size(png)).collect();
        let cut: Vec<(u32, u32)> = cuts
            .iter()
            .filter(|_| cuts.len() > 1)
            .map(|(top, bottom)| (SHOT_SIZE[0], bottom - top))
            .collect();
        assert_eq!(sizes, cut, "{name}{suffix}");
        let png = shot.png;
        let picture = image::load_from_memory(&png).unwrap().to_rgba8();
        assert_eq!(picture.dimensions(), (SHOT_SIZE[0], page));
        let first = *picture.get_pixel(0, 0);
        assert!(
            picture.pixels().any(|pixel| *pixel != first),
            "{name}{suffix} is blank"
        );
        std::fs::write(shots().join(format!("{name}{suffix}.png")), &png).unwrap();
        last = Some(picture);
    }
    last.unwrap()
}

/// The preset `id` as a panel, its params `params`.
fn preset(id: &str, params: serde_json::Value) -> PanelSpec {
    let params: Map<String, serde_json::Value> = serde_json::from_value(params).unwrap();
    PresetLayers::builtin_ref()
        .expand_bundle(id, &params)
        .unwrap()
        .into_spec(id, id)
}

#[test]
fn the_item_presets_are_drawn_empty_and_with_items() {
    let root = tempfile::tempdir().unwrap();
    let store = project(root.path());
    for (id, params) in [
        ("item-board", json!({"kind": "entry", "columns": ["name"]})),
        ("item-editor", json!({"item": "entry/a"})),
        (
            "item-sprite-editor",
            json!({"item": "entry/a", "sheet": "picture"}),
        ),
        (
            "sprite-viewer",
            json!({"item": "entry/a", "part": "picture"}),
        ),
        ("item-map-editor", json!({"item": "entry/a"})),
        ("item-clip-timeline", json!({"item": "entry/a"})),
        ("task-board", json!({})),
    ] {
        let spec = preset(id, params);
        draw(id, &spec, &store);
    }
}

#[test]
fn an_item_s_picture_is_drawn_from_its_part() {
    let root = tempfile::tempdir().unwrap();
    let store = project(root.path());
    let spec = panel_spec::yaml::parse_panel(
        "panel_id: art\ntitle: Art\nlayout: main\ncomponents:\n  - slot: main\n    \
         component: view.image_canvas\n    bind: { item: \"entry/a\", asset: picture }\n",
    )
    .unwrap();
    let picture = draw("entry-picture", &spec, &store);
    assert!(picture.pixels().any(|pixel| pixel.0 == MAGENTA));
}

/// Media made up for a host to answer from: `entry/a`'s picture, layer,
/// sound and video frames; nothing for anything else.
struct Made;

impl SceneMedia for Made {
    fn picture(&self, item: &str, _: &str) -> Option<Raster> {
        (item == "entry/a").then(|| Raster::from_rgba(4, 4, &[255; 64]).unwrap())
    }

    fn layer(&self, item: &str, _: &str, _: &str) -> Option<Raster> {
        (item == "entry/a").then(|| Raster::new(1, 1))
    }

    fn track(&self, item: &str, _: &str) -> Option<TrackInfo> {
        (item == "entry/a").then(|| TrackInfo {
            duration_ms: Some(2_000),
            peaks: vec![0.5, 1.0],
            sound: None,
        })
    }

    fn frame(&self, item: &str, _: &str, at_ms: u64) -> Option<Raster> {
        (item == "entry/a" && at_ms < 1_000).then(|| Raster::new(2, 1))
    }
}

#[test]
fn a_scene_s_host_answers_from_its_model_and_media() {
    let root = tempfile::tempdir().unwrap();
    let store = project(root.path());
    let spec = preset("item-editor", json!({"item": "entry/a"}));
    let mut model = model(&store);
    model
        .unavailable
        .insert("painter".into(), "no model draws".into());
    model
        .unavailable
        .insert("command/playtest".into(), "godot isn't installed".into());
    let slices = |_: &Binding, _: &ViewState| ModelSlice::Pending;
    let scene = Scene {
        spec: &spec,
        model: &model,
        slices: &slices,
        media: &Made,
        tabs: &[],
    };
    let ctx = egui::Context::default();
    let host = SceneHost::new(&scene, &ctx);
    assert_eq!(
        host.agent_unavailable("painter").as_deref(),
        Some("no model draws")
    );
    assert_eq!(host.agent_unavailable("scout"), None);
    assert_eq!(
        host.command_unavailable("command/playtest").as_deref(),
        Some("godot isn't installed")
    );
    assert_eq!(host.command_unavailable("command/test"), None);
    assert!(host.kind_schema("entry").is_some());
    assert_eq!(host.kind_schema("ghost"), None);
    assert_eq!(host.kind_extends("entry"), None);
    assert_eq!(host.kind_extends("ghost"), None);
    assert_eq!(host.pickable("entry", &serde_json::Map::new()).len(), 1);
    assert!(host.pickable("ghost", &serde_json::Map::new()).is_empty());
    assert!(
        host.pick_misfit("entry", &serde_json::Map::new(), "entry/a")
            .is_none()
    );
    assert_eq!(host.kind_policy("ghost"), EditPolicy::Authored);
    assert_eq!(host.kind_policy("entry"), model.kinds["entry"].policy);
    assert!(host.image("entry/a", "picture", 64).is_some());
    assert_eq!(host.image_size("entry/a", "picture"), Some([4, 4]));
    // Asked again, the same texture: decoded once.
    assert_eq!(
        host.image("entry/a", "picture", 64),
        host.image("entry/a", "picture", 64)
    );
    assert_eq!(host.image("entry/b", "picture", 64), None);
    assert_eq!(host.image_size("entry/gone", "picture"), None);
    assert_eq!(host.raster("entry/a", "picture").unwrap().width, 4);
    assert_eq!(host.raster("entry/b", "picture"), None);
    // A working copy's layer, read once.
    let layer = host.layer_raster("entry/a", "picture", "pasted").unwrap();
    assert!(Arc::ptr_eq(
        &layer,
        &host.layer_raster("entry/a", "picture", "pasted").unwrap()
    ));
    assert_eq!(host.layer_raster("entry/b", "picture", "pasted"), None);
    // A sound's timeline.
    assert_eq!(host.waveform("entry/a", "sound", 1), Some(vec![1.0]));
    assert_eq!(host.duration_ms("entry/a", "sound"), Some(2_000));
    assert_eq!(host.waveform("entry/b", "sound", 1), None);
    assert_eq!(host.duration_ms("entry/b", "sound"), None);
    // A video's frame at its playhead; nothing for a preview, or past the
    // end.
    let video = |source, kind, position_ms| FrameRequest {
        kind,
        source,
        slot: Some("movie"),
        position_ms,
        playing: false,
        max_side: 64,
    };
    let still = host.frame(&video("entry/a", SurfaceKind::Video, 0));
    assert!(still.is_some());
    assert_eq!(host.frame(&video("entry/a", SurfaceKind::Video, 0)), still);
    assert_eq!(
        host.frame(&video("entry/a", SurfaceKind::Video, 5_000)),
        None
    );
    assert_eq!(host.frame(&video("entry/a", SurfaceKind::Preview, 0)), None);
    let unslotted = FrameRequest {
        slot: None,
        ..video("entry/a", SurfaceKind::Video, 0)
    };
    assert_eq!(host.frame(&unslotted), None);
    let state = ViewState::default();
    assert_eq!(
        host.resolve(&spec.components[0].bind.clone().unwrap(), &state),
        ModelSlice::Pending
    );
}

#[test]
fn a_camera_with_no_gpu_says_so_and_pixels_that_don_t_fit_are_refused() {
    let camera = OffscreenCamera::with_maker(None, || None);
    let spec = preset("item-editor", json!({"item": "entry/a"}));
    let model = ModelSnapshot::default();
    let slices = |_: &Binding, _: &ViewState| ModelSlice::Pending;
    let scene = Scene {
        spec: &spec,
        model: &model,
        slices: &slices,
        media: &NoMedia,
        tabs: &[],
    };
    let error = camera.shoot(&scene, SHOT_SIZE).unwrap_err();
    assert!(error.contains("no GPU"), "{error}");
    assert!(png([2, 2], vec![0; 3]).is_err());
}

/// A panel of `count` field grids, one under another.
fn stacked(count: usize) -> PanelSpec {
    let slots: Vec<String> = (0..count).map(|n| format!("s{n}")).collect();
    let mut text = format!(
        "panel_id: tall\ntitle: Tall\nlayout: {{ template: editor, main: [{}] }}\ncomponents:\n",
        slots.join(", ")
    );
    for slot in &slots {
        text.push_str(&format!(
            "  - slot: {slot}\n    component: view.field_grid\n    bind: {{ item: \"entry/a\" }}\n"
        ));
    }
    panel_spec::yaml::parse_panel(&text).unwrap()
}

/// The shot of `spec` with the items of `store`, drawn in a window of
/// `size`.
fn shoot(spec: &PanelSpec, store: &Store, size: [u32; 2]) -> Shot {
    let named = spec.bindings.clone();
    let slices = |binding: &Binding, state: &ViewState| {
        store
            .resolve(binding, state, &named)
            .unwrap_or_else(|error| ModelSlice::Empty {
                hint: error.message,
            })
    };
    let full = model(store);
    let scene = Scene {
        spec,
        model: &full,
        slices: &slices,
        media: &NoMedia,
        tabs: &[],
    };
    OffscreenCamera::new(None).shoot(&scene, size).unwrap()
}

/// The height of the PNG `png`.
fn tall(png: &[u8]) -> u32 {
    size(png).1
}

/// The width and height of the PNG `png`.
fn size(png: &[u8]) -> (u32, u32) {
    image::load_from_memory(png).unwrap().dimensions()
}

#[test]
fn a_panel_longer_than_its_window_is_drawn_whole_down_to_the_most_a_picture_is() {
    // #359: the look saw the first screen alone, and took what lay below
    // it for missing. Three field grids fit the window: one window tall.
    let root = tempfile::tempdir().unwrap();
    let store = project(root.path());
    let short = shoot(&stacked(3), &store, SHOT_SIZE);
    assert!(short.height <= SHOT_SIZE[1], "{}", short.height);
    assert_eq!(tall(&short.png), SHOT_SIZE[1]);
    // Twelve are longer than the window: drawn whole, as tall as the panel,
    // laid out as in the window (nothing cut, settled), and cut into screens
    // of the window's height, the last what is left.
    let long = shoot(&stacked(12), &store, SHOT_SIZE);
    assert!(long.height > SHOT_SIZE[1], "{}", long.height);
    assert!(long.height <= SHOT_MOST_HEIGHT, "{}", long.height);
    assert_eq!(tall(&long.png), long.height);
    assert!(long.settled && long.cut.is_empty(), "{:?}", long.cut);
    let screens: Vec<(u32, u32)> = long.screens.iter().map(|png| size(png)).collect();
    let last = long.height - SHOT_SIZE[1] * (screens.len() as u32 - 1);
    let mut wanted = vec![(SHOT_SIZE[0], SHOT_SIZE[1]); screens.len() - 1];
    wanted.push((SHOT_SIZE[0], last));
    assert!(screens.len() > 1, "{screens:?}");
    assert_eq!(screens, wanted);
    // The picture below the window's bottom is not blank.
    let picture = image::load_from_memory(&long.png).unwrap().to_rgba8();
    let below = *picture.get_pixel(5, SHOT_SIZE[1] + 5);
    let drawn = (SHOT_SIZE[1]..long.height)
        .flat_map(|y| (0..SHOT_SIZE[0]).map(move |x| (x, y)))
        .any(|(x, y)| *picture.get_pixel(x, y) != below);
    assert!(drawn, "nothing is drawn below the first screen");
    // Sixty are longer than the most a picture is: drawn down to it, and
    // the shot says how tall the panel is.
    let longest = shoot(&stacked(60), &store, SHOT_SIZE);
    assert!(longest.height > SHOT_MOST_HEIGHT, "{}", longest.height);
    assert_eq!(tall(&longest.png), SHOT_MOST_HEIGHT);
    assert_eq!(longest.screens.len(), 3);
    assert!(
        longest
            .screens
            .iter()
            .all(|png| size(png) == (SHOT_SIZE[0], SHOT_SIZE[1]))
    );
}

#[test]
fn a_panel_that_fits_its_window_is_pictured_at_exactly_its_size() {
    // The fitting case the whole picture must not grow by a hairline: a
    // stack that fits, and presets whose lists grow to fill the window.
    let root = tempfile::tempdir().unwrap();
    let store = project(root.path());
    let fitting = [
        stacked(3),
        preset("item-board", json!({"kind": "entry", "columns": ["name"]})),
        preset("item-editor", json!({"item": "entry/a"})),
        preset("task-board", json!({})),
    ];
    for spec in &fitting {
        let shot = shoot(spec, &store, SHOT_SIZE);
        assert!(
            shot.height <= SHOT_SIZE[1] + 2,
            "{}: {}",
            spec.panel_id,
            shot.height
        );
        assert_eq!(
            size(&shot.png),
            (SHOT_SIZE[0], SHOT_SIZE[1]),
            "{}",
            spec.panel_id
        );
        // One screen: the picture itself, encoded once.
        assert!(shot.screens.is_empty(), "{}", spec.panel_id);
    }
}

#[test]
fn a_deep_layout_is_drawn_until_it_settles() {
    // Splits eight deep, alternating across and down: drawn until a frame
    // measures what the one before did, then measured (draw asserts it).
    let root = tempfile::tempdir().unwrap();
    let store = project(root.path());
    let mut layout = "s8".to_owned();
    for depth in (0..8).rev() {
        let direction = ["vertical", "horizontal"][depth % 2];
        layout = format!("{{ split: {{ direction: {direction}, a: s{depth}, b: {layout} }} }}");
    }
    let mut text = format!("panel_id: deep\ntitle: Deep\nlayout: {layout}\ncomponents:\n");
    for slot in 0..=8 {
        text.push_str(&format!(
            "  - slot: s{slot}\n    component: view.field_grid\n    bind: {{ item: \"entry/a\" }}\n"
        ));
    }
    let spec = panel_spec::yaml::parse_panel(&text).unwrap();
    draw("deep", &spec, &store);
}

#[test]
fn a_layout_is_measured_once_a_frame_measures_what_the_one_before_did() {
    // It settles on its ninth frame, past six: the cuts it settled on.
    let mut frames = 0;
    let (cut, settled) = settle(MOST_FRAMES, &mut || {
        frames += 1;
        let cut = match frames >= 8 {
            true => vec!["kept".to_owned()],
            false => vec![frames.to_string()],
        };
        (frames >= 9, cut)
    });
    assert_eq!((frames, settled), (9, true));
    assert_eq!(cut, ["kept"]);
    // A frame that moved nothing but cut off something new is not yet it.
    let mut frames = 0;
    let (cut, settled) = settle(3, &mut || {
        frames += 1;
        (true, vec![frames.to_string()])
    });
    assert_eq!((cut, settled), (Vec::<String>::new(), false));
    // One that never settles reports nothing as cut.
    let (cut, settled) = settle(5, &mut || (false, vec!["moving".to_owned()]));
    assert_eq!((cut, settled), (Vec::<String>::new(), false));
}

#[test]
fn a_cut_reaches_the_look_with_its_words_what_to_do_and_whether_it_blocks() {
    let cut = panel_egui::cutoff::Cut {
        fix: Some("Give it its own row.".to_owned()),
        blocks: false,
        by: 30.0,
        ..panel_egui::cutoff::Cut::new("arch", "flow", "Modules")
    };
    assert_eq!(
        measured(&cut),
        Measured {
            component: "flow".to_owned(),
            words: "Modules (`flow`) is cut off: 30 points of it don't show.".to_owned(),
            fix: Some("Give it its own row.".to_owned()),
            blocks: false,
        }
    );
}

/// A picture too big for the GPU once panicked in egui while a panel was
/// drawn, and egui's texture changes, dropped unapplied as that unwound,
/// panicked again, which ends the process. A bug while drawing fails just
/// that picture, with what it said, and the next is drawn as usual.
#[test]
fn a_panic_while_drawing_fails_just_that_picture() {
    let root = tempfile::tempdir().unwrap();
    let store = project(root.path());
    let spec = panel_spec::yaml::parse_panel(
        "panel_id: art\ntitle: Art\nlayout: main\ncomponents:\n  - slot: main\n    \
         component: view.image_canvas\n    bind: { item: \"entry/a\", asset: picture }\n",
    )
    .unwrap();
    let model = model(&store);
    let slices = |binding: &Binding, state: &ViewState| {
        store
            .resolve(binding, state, &Default::default())
            .unwrap_or(ModelSlice::Pending)
    };
    let scene = Scene {
        spec: &spec,
        model: &model,
        slices: &slices,
        media: &Broken,
        tabs: &[],
    };
    let camera = OffscreenCamera::new(None);
    let error = camera.shoot(&scene, SHOT_SIZE).unwrap_err();
    assert!(
        error.starts_with("PolyWright couldn't draw the panel: "),
        "{error}"
    );
    assert!(error.contains("too big for the GPU"), "{error}");
    let fine = Scene {
        media: &NoMedia,
        tabs: &[],
        ..scene
    };
    let png = camera.shoot(&fine, SHOT_SIZE).unwrap().png;
    assert!(image::load_from_memory(&png).is_ok());
}

/// Media with a bug in it: its pictures are too big for the GPU.
struct Broken;

impl SceneMedia for Broken {
    fn picture(&self, _: &str, _: &str) -> Option<Raster> {
        panic!("the picture is too big for the GPU")
    }
}

/// Texture changes still to be applied are cleared when a panic unwinds
/// past them: dropped unapplied, egui would panic again, and end the
/// process (this test with it).
#[test]
fn texture_changes_are_cleared_when_a_panic_drops_them() {
    let caught = std::panic::catch_unwind(|| {
        let mut deltas = Deltas::default();
        let mut delta = egui::TexturesDelta::default();
        delta.free.insert(egui::TextureId::Managed(1));
        deltas.push(delta);
        assert_eq!((deltas.len(), deltas.first(5).len()), (1, 1));
        panic!("a bug while they wait");
    });
    assert!(caught.is_err());
}

/// A scene opens the tabs it names: a panel's look draws each of its tabs
/// (live run 8's look saw only the first, and asked for what the second
/// shows).
#[test]
fn a_scene_opens_the_tabs_it_names() {
    let root = tempfile::tempdir().unwrap();
    let store = project(root.path());
    let spec = panel_spec::yaml::parse_panel(
        "panel_id: art\ntitle: Art\nlayout: { tabs: [{ title: Picture, content: main }, \
         { title: Fields, content: fields }] }\ncomponents:\n  - slot: main\n    \
         component: view.image_canvas\n    bind: { item: \"entry/a\", asset: picture }\n  \
         - slot: fields\n    component: view.field_grid\n    bind: { item: \"entry/a\" }\n",
    )
    .unwrap();
    let model = model(&store);
    let named = spec.bindings.clone();
    let slices = |binding: &Binding, state: &ViewState| {
        store
            .resolve(binding, state, &named)
            .unwrap_or(ModelSlice::Pending)
    };
    let media = StoreMedia::new(&store.root().unwrap(), &store);
    let camera = OffscreenCamera::new(None);
    let magenta = |tabs: &[(String, usize)]| {
        let scene = Scene {
            spec: &spec,
            model: &model,
            slices: &slices,
            media: &media,
            tabs,
        };
        let png = camera.shoot(&scene, SHOT_SIZE).unwrap().png;
        let picture = image::load_from_memory(&png).unwrap().to_rgba8();
        picture.pixels().any(|pixel| pixel.0 == MAGENTA)
    };
    // As it opens, and with its first tab named: the picture.
    assert!(magenta(&[]));
    assert!(magenta(&[("root".to_owned(), 0)]));
    // Its second: the fields, no picture.
    assert!(!magenta(&[("root".to_owned(), 1)]));
}

/// A project at `root` whose level's `layout` part is a `tile_map@1` of
/// 4 x 3 cells, linked through its `tileset` ref to a set whose `sheet`
/// part is one `tile_sheet@1` picture of four 8 px tiles in a row, the
/// picture `tiles` tiles wide: four is its spec's grid. Water is magenta.
fn level_project(root: &Path, tiles: usize) -> Store {
    put(
        root,
        ".polywright/kinds/tile-set.yaml",
        b"id: tile-set\nname: Tile set\nparts:\n  - name: sheet\n    accepts: [\"image/*\"]\n    \
          contract: tile_sheet@1\n    spec:\n      tile_size: 8\n      tiles: [{ name: grass, shape: fill }, \
          { name: dirt, shape: fill }, { name: water, shape: fill }, { name: stone, shape: fill }]\n",
    );
    put(
        root,
        ".polywright/kinds/level.yaml",
        b"id: level\nname: Level\nparts:\n  - name: layout\n    accepts: [\"application/json\"]\n    \
          contract: tile_map@1\n    spec: { width: 4, height: 3, tileset: tileset, entities: [{ name: start }] }\n\
          refs:\n  - { name: tileset, kind: tile-set }\n",
    );
    let row: String = "gdwsg".chars().take(tiles).collect();
    let picture = painted(&[row.as_str()], 8, |letter| match letter {
        'g' => [40, 160, 60, 255],
        'd' => [120, 80, 40, 255],
        'w' => MAGENTA,
        _ => [128, 128, 128, 255],
    });
    put(root, "art/sheet.png", &picture);
    let layout = json!({"width": 4, "height": 3, "tileset": "pond",
        "grid": [[null, null, null, null], ["grass", "water", "water", "grass"],
                 ["dirt", "dirt", "stone", "dirt"]],
        "entities": [{"kind": "start", "x": 0, "y": 0}]});
    let layout = serde_json::to_vec(&layout).unwrap();
    put(root, "levels/one.json", &layout);
    let zeros = "0".repeat(64);
    let set = format!(
        "id: pond\nkind: tile-set\nparts:\n  - {{ slot: sheet, path: art/sheet.png, sha256: \"{zeros}\", \
         mime_type: image/png, size: {} }}\n",
        picture.len()
    );
    let level = format!(
        "id: one\nkind: level\nparts:\n  - {{ slot: layout, path: levels/one.json, sha256: \"{zeros}\", \
         mime_type: application/json, size: {} }}\nrefs:\n  - {{ name: tileset, kind: tile-set, id: pond }}\n",
        layout.len()
    );
    put(root, ".polywright/items/tile-set/pond.yaml", set.as_bytes());
    put(root, ".polywright/items/level/one.yaml", level.as_bytes());
    Store::new(Arc::new(FsItems::new(root)))
}

/// The level's map, drawn with its tiles through the ref its spec names.
const LEVEL_MAP: &str = "panel_id: level\ntitle: Level\nlayout: main\ncomponents:\n  - slot: main\n    \
     component: view.tile_grid\n    bind: { item: \"level/one\" }\n    props: { part: layout }\n";

#[test]
fn a_tile_map_is_drawn_from_its_sets_sheet_only_when_the_sheet_is_its_grid() {
    let spec = panel_spec::yaml::parse_panel(LEVEL_MAP).unwrap();
    let root = tempfile::tempdir().unwrap();
    let store = level_project(root.path(), 4);
    let picture = draw("level-map", &spec, &store);
    assert!(picture.pixels().any(|pixel| pixel.0 == MAGENTA));
    // A sheet not its spec's grid is never cut: no tile of it is drawn.
    let root = tempfile::tempdir().unwrap();
    let store = level_project(root.path(), 5);
    let picture = draw("level-map-not-its-grid", &spec, &store);
    assert!(!picture.pixels().any(|pixel| pixel.0 == MAGENTA));
}
