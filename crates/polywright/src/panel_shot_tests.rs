//! Written panels drawn off screen on a real GPU: the built-in presets and
//! a sprite editor, empty and with a test project's items, read back as
//! PNGs as wide as asked for and as tall as their page. The pictures are
//! left in the system's temporary folder (`polywright-panel-shots/`) to
//! look at.

use std::path::{Path, PathBuf};

use panel_spec::PanelSpec;
use polywright_context::Store;
use polywright_context::backend::FsItems;
use polywright_core::worker::{KindView, ModelSnapshot};
use polywright_project_agent::SHOT_SIZE;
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
        };
        model.kinds.insert(def.id.to_string(), view);
    }
    model.pickable.insert(
        "entry".to_owned(),
        vec![("entry/a".to_owned(), "First".to_owned())],
    );
    model
}

/// Draw `spec`, empty and with the items of `store`; each picture is left
/// as `<name>-empty.png` and `<name>.png`, and checked to be a picture
/// [`SHOT_SIZE`] big with something on it. The picture with items.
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
    let pictures = |item: &str, slot: &str| {
        let picture = store.composite(item, slot).ok()?;
        Some(Arc::from(polywright_context::working::encode(
            &picture,
            &[],
        )))
    };
    let empty = |_: &Binding, _: &ViewState| ModelSlice::Empty {
        hint: "Nothing yet.".to_owned(),
    };
    let none = |_: &str, _: &str| None;
    let full = model(store);
    let blank = ModelSnapshot::default();
    let scenes = [
        (
            "-empty",
            Scene {
                spec,
                model: &blank,
                slices: &empty,
                pictures: &none,
            },
        ),
        (
            "",
            Scene {
                spec,
                model: &full,
                slices: &slices,
                pictures: &pictures,
            },
        ),
    ];
    let mut last = None;
    for (suffix, scene) in scenes {
        let png = camera.shoot(&scene, SHOT_SIZE).unwrap();
        let picture = image::load_from_memory(&png).unwrap().to_rgba8();
        assert_eq!(picture.dimensions(), (SHOT_SIZE[0], SHOT_SIZE[1]));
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

#[test]
fn a_scene_s_host_answers_from_its_model_and_pictures() {
    let root = tempfile::tempdir().unwrap();
    let store = project(root.path());
    let spec = preset("item-editor", json!({"item": "entry/a"}));
    let model = model(&store);
    let slices = |_: &Binding, _: &ViewState| ModelSlice::Pending;
    let pictures = |item: &str, _: &str| match item {
        "entry/a" => Some(Arc::from(painted(&["m"], 4, |_| MAGENTA))),
        "entry/b" => Some(Arc::from(&b"not a picture"[..])),
        _ => None,
    };
    let scene = Scene {
        spec: &spec,
        model: &model,
        slices: &slices,
        pictures: &pictures,
    };
    let ctx = egui::Context::default();
    let host = SceneHost::new(&scene, &ctx);
    assert!(host.kind_schema("entry").is_some());
    assert_eq!(host.kind_schema("ghost"), None);
    assert_eq!(host.pickable("entry").len(), 1);
    assert!(host.pickable("ghost").is_empty());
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
    let pictures = |_: &str, _: &str| None;
    let scene = Scene {
        spec: &spec,
        model: &model,
        slices: &slices,
        pictures: &pictures,
    };
    let error = camera.shoot(&scene, SHOT_SIZE).unwrap_err();
    assert!(error.contains("no GPU"), "{error}");
    assert!(png([2, 2], vec![0; 3]).is_err());
}

/// A panel of many components fits its window: what doesn't fit scrolls
/// inside them.
#[test]
fn a_panel_of_many_components_fits_its_window() {
    let root = tempfile::tempdir().unwrap();
    let store = project(root.path());
    let slots: Vec<String> = (0..60).map(|n| format!("s{n}")).collect();
    let mut text = format!(
        "panel_id: tall\ntitle: Tall\nlayout: {{ template: editor, main: [{}] }}\ncomponents:\n",
        slots.join(", ")
    );
    for slot in &slots {
        text.push_str(&format!(
            "  - slot: {slot}\n    component: view.field_grid\n    bind: {{ item: \"entry/a\" }}\n"
        ));
    }
    let spec = panel_spec::yaml::parse_panel(&text).unwrap();
    let picture = draw("tall", &spec, &store);
    assert_eq!(picture.dimensions(), (SHOT_SIZE[0], SHOT_SIZE[1]));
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
    let broken =
        |_: &str, _: &str| -> Option<Arc<[u8]>> { panic!("the picture is too big for the GPU") };
    let scene = Scene {
        spec: &spec,
        model: &model,
        slices: &slices,
        pictures: &broken,
    };
    let camera = OffscreenCamera::new(None);
    let error = camera.shoot(&scene, SHOT_SIZE).unwrap_err();
    assert!(
        error.starts_with("PolyWright couldn't draw the panel: "),
        "{error}"
    );
    assert!(error.contains("too big for the GPU"), "{error}");
    let none = |_: &str, _: &str| None;
    let fine = Scene {
        pictures: &none,
        ..scene
    };
    let png = camera.shoot(&fine, SHOT_SIZE).unwrap();
    assert!(image::load_from_memory(&png).is_ok());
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
