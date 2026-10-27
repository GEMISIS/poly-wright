//! Panels drawn off screen on a real GPU: the item board recipe and a test
//! project's Levels panel, empty and with items, read back as PNGs as wide
//! as asked for and as tall as their page. The pictures are left in the
//! system's temporary folder (`polywright-panel-shots/`) to look at.

use std::collections::BTreeMap;
use std::path::PathBuf;

use pipeui_core::host::AssetReader;
use polywright_project_agent::{MAX_SHOT_HEIGHT, SHOT_SIZE, panel_states};
use serde_json::{Value, json};

use super::*;

/// A panel with no assets of its own.
struct NoAssets;

impl AssetReader for NoAssets {
    fn read(
        &self,
        _panel: &str,
        _path: &str,
    ) -> Result<Option<std::sync::Arc<[u8]>>, pipeui_core::host::PortError> {
        Ok(None)
    }
}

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

/// The project's pictures, by path: the entries' sprites, a tileset of
/// eight tiles, and a picture that doesn't decode.
fn pictures(path: &str) -> Option<std::sync::Arc<[u8]>> {
    let sprite = [
        "....kkkk....",
        "..kkrrrrkk..",
        ".krrwwrrwwk.",
        "krrrwwrrwwrk",
        "krrrrrrrrrrk",
        ".kkkkkkkkkk.",
        "...kssssk...",
        "...ksksk....",
        "...kssssk...",
        "....kkkk....",
    ];
    let tiles = ["ggddwwss", "ggddwwss", "ffaatttt", "ffaatttt"];
    let color = |letter: char| match letter {
        'k' => [0x2b, 0x1d, 0x2e, 255],
        'r' => [0xd9, 0x4a, 0x4a, 255],
        'w' => [0xf4, 0xf1, 0xe8, 255],
        's' => [0xf2, 0xd7, 0xb6, 255],
        'g' => [0x5d, 0xa1, 0x4a, 255],
        'd' => [0x9a, 0x6b, 0x3f, 255],
        'f' => [0xf0, 0xc8, 0x3c, 255],
        'a' => [0xe3, 0xcf, 0x8a, 255],
        't' => [0x8c, 0x8c, 0x94, 255],
        _ => [0x3f, 0x7f, 0xc8, if letter == '.' { 0 } else { 255 }],
    };
    let bytes = match path {
        "art/a.png" => painted(&sprite, 1, color),
        "art/tiles.png" => painted(&tiles, 8, color),
        "art/b.png" => b"not a picture".to_vec(),
        _ => return None,
    };
    Some(bytes.into())
}

/// Where the pictures are left.
fn shots() -> PathBuf {
    let dir = std::env::temp_dir().join("polywright-panel-shots");
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Two items of `kind`, each with a name and a picture.
fn items(kind: &str) -> Value {
    let item = |id: &str, name: &str| {
        json!({
            "key": format!("{kind}/{id}"), "kind": kind, "id": id,
            "fields": {"name": name, "notes": "A sample"},
            "parts": [{"path": format!("art/{id}.png"), "mime": "image/png", "size": 3,
                       "slot": "picture", "sha256": "0", "status": "present"}],
            "refs": []
        })
    };
    json!({"kind": kind, "items": [item("a", "First"), item("b", "Second")]})
}

/// Draw `doc`, its assets read through `assets`, with `items`, empty and
/// populated; each picture is left as `<name>-empty.png` and
/// `<name>.png`, and checked to be a picture [`SHOT_SIZE`] wide, as tall
/// as its page (at least the window, at most [`MAX_SHOT_HEIGHT`]), with
/// something on it.
fn draw(name: &str, doc: &Value, assets: &dyn AssetReader, items: BTreeMap<String, Value>) {
    let runner = pipeui_wasm::WasmRunner::new(pipeui_wasm::RunnerOptions::default());
    let states = panel_states(doc, assets, &runner, items);
    let compiled = states.compiled.expect("the panel compiles");
    let camera = OffscreenCamera::new(None);
    for (suffix, updates) in [("-empty", &states.empty), ("", &states.populated)] {
        let png = camera
            .shoot(&compiled, updates, SHOT_SIZE, &pictures)
            .unwrap();
        let picture = image::load_from_memory(&png).unwrap().to_rgba8();
        let (width, height) = picture.dimensions();
        assert_eq!(width, SHOT_SIZE[0]);
        assert!(
            (SHOT_SIZE[1]..=MAX_SHOT_HEIGHT).contains(&height),
            "{height}"
        );
        let first = *picture.get_pixel(0, 0);
        assert!(
            picture.pixels().any(|pixel| *pixel != first),
            "{name}{suffix} is blank"
        );
        std::fs::write(shots().join(format!("{name}{suffix}.png")), &png).unwrap();
    }
}

#[test]
fn the_item_board_is_drawn_empty_and_with_items() {
    let recipe = polywright_core::pipe_recipes::get("item-board").unwrap();
    let items = BTreeMap::from([("entry".to_owned(), items("entry"))]);
    draw("item-board", &recipe.document(), &recipe.reader(), items);
}

/// Two items of the kind the item editors take tilesets and media from:
/// one with a picture, one with a clip and a sound.
fn assets() -> Value {
    let part = |path: &str, mime: &str, slot: &str| {
        json!({"path": path, "mime": mime, "size": 3, "slot": slot, "sha256": "0",
               "status": "present", "width": 128, "height": 128})
    };
    json!({"kind": "asset", "items": [
        {"key": "asset/tiles", "kind": "asset", "id": "tiles", "fields": {"name": "Tiles"},
         "parts": [part("art/tiles.png", "image/png", "picture")], "refs": []},
        {"key": "asset/intro", "kind": "asset", "id": "intro", "fields": {"name": "Intro"},
         "parts": [part("media/intro.mp4", "video/mp4", "clip"),
                   part("media/theme.wav", "audio/wav", "sound")], "refs": []}
    ]})
}

#[test]
fn the_item_editors_are_drawn_empty_and_with_items() {
    for name in [
        "item-sprite-editor",
        "item-map-editor",
        "item-clip-timeline",
    ] {
        let recipe = polywright_core::pipe_recipes::get(name).unwrap();
        let items = BTreeMap::from([
            ("entry".to_owned(), items("entry")),
            ("asset".to_owned(), assets()),
        ]);
        draw(name, &recipe.document(), &recipe.reader(), items);
    }
}

#[test]
fn a_test_project_s_levels_panel_is_drawn_as_it_was_built() {
    let fixtures = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../polywright-project-agent/src/panel_smoke/fixtures/panels");
    let text = std::fs::read_to_string(fixtures.join("levels.json")).unwrap();
    let doc: Value = serde_json::from_str(&text).unwrap();
    let assets = NoAssets;
    let items = BTreeMap::from([("level".to_owned(), items("level"))]);
    draw("levels-as-built", &doc, &assets, items);
}

#[test]
fn a_camera_with_no_gpu_says_so_and_pixels_that_don_t_fit_are_refused() {
    let camera = OffscreenCamera::with_maker(None, || None);
    let doc =
        json!({"pipeui": 1, "id": "p", "title": "P", "ui": {"kind": "column", "children": []}});
    let compiled =
        pipeui_core::compile(&doc, &polywright_core::pipe_catalog::catalog(), &NoAssets).unwrap();
    let error = camera
        .shoot(&compiled, &[], SHOT_SIZE, &pictures)
        .unwrap_err();
    assert!(error.contains("no GPU"), "{error}");
    assert!(png([2, 2], vec![0; 3]).is_err());
}

#[test]
fn pictures_are_read_from_the_project_or_their_port_and_decoded_between_frames() {
    let ctx = egui::Context::default();
    let mut images = ImageCache::new();
    let bytes = pipeui_core::payload::Payload::new(
        pipeui_core::Mime::parse("image/png").unwrap(),
        pictures("art/a.png").unwrap(),
    );
    let ask = |images: &mut ImageCache, source| {
        images.get(&pipeui_egui::ImageRequest {
            node: None,
            source,
            pixels: false,
        })
    };
    for path in ["art/tiles.png", "art/b.png", "art/gone.png"] {
        ask(&mut images, pipeui_egui::ImageSource::Path(path));
    }
    ask(&mut images, pipeui_egui::ImageSource::Bytes(&bytes));
    supply(&ctx, &mut images, &pictures);
    let tiles = ask(&mut images, pipeui_egui::ImageSource::Path("art/tiles.png"));
    assert_eq!(
        tiles.ready().map(|(_, size)| size),
        Some(egui::vec2(64.0, 32.0))
    );
    let port = ask(&mut images, pipeui_egui::ImageSource::Bytes(&bytes));
    assert_eq!(
        port.ready().map(|(_, size)| size),
        Some(egui::vec2(12.0, 10.0))
    );
    let broken = ask(&mut images, pipeui_egui::ImageSource::Path("art/b.png"));
    assert!(matches!(broken, Picture::Failed(_)), "{broken:?}");
    let gone = ask(&mut images, pipeui_egui::ImageSource::Path("art/gone.png"));
    assert_eq!(gone, Picture::Missing);
}

/// The magenta a hero's sprite sheet is painted in, nowhere in the theme.
const MAGENTA: [u8; 4] = [255, 0, 255, 255];

/// A project at `root` with one hero whose sprite landed as a sprite artist
/// leaves it, in its slot in this order: the index, the key pose, and an
/// 8x8-frame sheet of idle's two frames, all magenta.
fn sprite_project(root: &std::path::Path) {
    let put = |path: &str, bytes: &[u8]| {
        let file = root.join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, bytes).unwrap();
    };
    put(
        ".polywright/kinds/hero.toml",
        b"id = \"hero\"\nname = \"Hero\"\n[[parts]]\nname = \"sprite\"\naccepts = [\"image/*\"]\n\
          [parts.animation]\nframe_size = \"8x8\"\nstorage = \"sheet\"\n\
          states = [{ name = \"idle\", frames = 2 }]\n",
    );
    let index = json!({"frame_size": "8x8", "fps": 8, "storage": "sheet",
        "sheet": "knight-sprite.png", "key": "knight-sprite-key.png",
        "states": [{"name": "idle", "frames": [{"x": 0, "y": 0}, {"x": 8, "y": 0}]}]});
    let magenta = |_: char| MAGENTA;
    let parts = [
        (
            "characters/knight-sprite.json",
            index.to_string().into_bytes(),
        ),
        (
            "characters/knight-sprite-key.png",
            painted(&["m"], 8, magenta),
        ),
        ("characters/knight-sprite.png", painted(&["mm"], 8, magenta)),
    ];
    let mut record = String::from("id = \"knight\"\nkind = \"hero\"\n[fields]\n");
    for (path, bytes) in &parts {
        put(path, bytes);
        record.push_str(&format!(
            "[[parts]]\nslot = \"sprite\"\npath = \"{path}\"\nsha256 = \"{}\"\n\
             mime_type = \"{}\"\nsize = {}\n",
            "0".repeat(64),
            if path.ends_with(".json") {
                "application/json"
            } else {
                "image/png"
            },
            bytes.len()
        ));
    }
    put(".polywright/items/hero/knight.toml", record.as_bytes());
}

#[test]
fn a_panel_is_drawn_with_the_sprite_sheet_its_item_landed_with() {
    let root = tempfile::tempdir().unwrap();
    sprite_project(root.path());
    let doc = json!({
        "pipeui": 1, "id": "sprites", "title": "Sprites", "edits": ["hero"],
        "ui": {"kind": "split", "ratio": 0.3, "children": [
            {"kind": "table", "id": "list"},
            {"kind": "animation", "id": "anim", "label": "Sprite", "frame_size": "8x8",
             "states": ["idle"]}
        ]},
        "sources": {"heroes": {"kind": "items", "of": "hero"}},
        "transforms": {"open": {"kind": "builtin", "name": "selection",
                                "config": {"slot": "sprite", "first": true}}},
        "sinks": {"part": {"kind": "item_part", "of": "hero", "slot": "sprite"}},
        "pipes": [
            {"from": "heroes.value", "to": "open.items"},
            {"from": "open.rows", "to": "list.value"},
            {"from": "list.select", "to": "open.select"},
            {"from": "open.subject", "to": "part.target"},
            {"from": "part.content", "to": "anim.value"},
            {"from": "anim.save", "to": "part.write"}
        ]
    });
    let runner = pipeui_wasm::WasmRunner::new(pipeui_wasm::RunnerOptions::default());
    let states =
        polywright_project_agent::project_panel_states(&doc, &NoAssets, &runner, root.path());
    let compiled = states.compiled.expect("the panel compiles");
    let project = root.path().to_path_buf();
    let files = move |path: &str| std::fs::read(project.join(path)).ok().map(Into::into);
    let png = OffscreenCamera::new(None)
        .shoot(&compiled, &states.populated, SHOT_SIZE, &files)
        .unwrap();
    std::fs::write(shots().join("landed-sprite.png"), &png).unwrap();
    // The editor shows the hero's frames, so a look at the picture sees
    // them, or sees that they are missing.
    let picture = image::load_from_memory(&png).unwrap().to_rgba8();
    assert!(picture.pixels().any(|pixel| pixel.0 == MAGENTA));
}

/// The live run's Art Review previewed a sprite as its JSON index ("The
/// image format could not be determined"): a picture of an animated part
/// is its key frame.
#[test]
fn a_preview_of_an_animated_part_is_drawn_as_its_key_frame() {
    let root = tempfile::tempdir().unwrap();
    sprite_project(root.path());
    let doc = json!({
        "pipeui": 1, "id": "art", "title": "Art",
        "ui": {"kind": "image", "id": "view", "height": 240, "fit": "contain", "alt": "Sprite"},
        "sources": {"heroes": {"kind": "items", "of": "hero"}},
        "transforms": {"open": {"kind": "builtin", "name": "selection",
                                "config": {"slot": "sprite", "first": true}}},
        "pipes": [
            {"from": "heroes.value", "to": "open.items"},
            {"from": "open.part", "to": "view.src"}
        ]
    });
    let runner = pipeui_wasm::WasmRunner::new(pipeui_wasm::RunnerOptions::default());
    let states =
        polywright_project_agent::project_panel_states(&doc, &NoAssets, &runner, root.path());
    let compiled = states.compiled.expect("the panel compiles");
    let project = root.path().to_path_buf();
    let files = move |path: &str| std::fs::read(project.join(path)).ok().map(Into::into);
    let png = OffscreenCamera::new(None)
        .shoot(&compiled, &states.populated, SHOT_SIZE, &files)
        .unwrap();
    std::fs::write(shots().join("sprite-preview.png"), &png).unwrap();
    let picture = image::load_from_memory(&png).unwrap().to_rgba8();
    assert!(picture.pixels().any(|pixel| pixel.0 == MAGENTA));
}

/// The live run's Characters preview cut its sprite editor off at 800
/// points, so its look never saw the sprite. A panel is drawn as tall as
/// its page scrolls, laid out as the window lays it out: the sprite below
/// the fold is in the picture, under the window's height; and a page
/// taller than [`MAX_SHOT_HEIGHT`] is drawn that tall.
#[test]
fn a_panel_is_drawn_whole_with_what_sits_below_the_fold() {
    let root = tempfile::tempdir().unwrap();
    sprite_project(root.path());
    // The sprite editor, under `above` room of pictures 1000 points tall.
    let page = |above: u32| {
        let room = (0..above / 1000).map(
            |n| json!({"kind": "image", "id": format!("room-{n}"), "height": 1000, "alt": "Room"}),
        );
        let children: Vec<Value> = std::iter::once(json!({"kind": "table", "id": "list"}))
            .chain(room)
            .chain(
                [json!({"kind": "animation", "id": "anim", "label": "Sprite",
                           "frame_size": "8x8", "states": ["idle"]})],
            )
            .collect();
        json!({
            "pipeui": 1, "id": "sprites", "title": "Sprites", "edits": ["hero"],
            "ui": {"kind": "column", "children": children},
            "sources": {"heroes": {"kind": "items", "of": "hero"}},
            "transforms": {"open": {"kind": "builtin", "name": "selection",
                                    "config": {"slot": "sprite", "first": true}}},
            "sinks": {"part": {"kind": "item_part", "of": "hero", "slot": "sprite"}},
            "pipes": [
                {"from": "heroes.value", "to": "open.items"},
                {"from": "open.rows", "to": "list.value"},
                {"from": "list.select", "to": "open.select"},
                {"from": "open.subject", "to": "part.target"},
                {"from": "part.content", "to": "anim.value"},
                {"from": "anim.save", "to": "part.write"}
            ]
        })
    };
    let runner = pipeui_wasm::WasmRunner::new(pipeui_wasm::RunnerOptions::default());
    let project = root.path().to_path_buf();
    let files = move |path: &str| std::fs::read(project.join(path)).ok().map(Into::into);
    let shoot = |above: u32| {
        let states = polywright_project_agent::project_panel_states(
            &page(above),
            &NoAssets,
            &runner,
            root.path(),
        );
        let compiled = states.compiled.expect("the panel compiles");
        let png = OffscreenCamera::new(None)
            .shoot(&compiled, &states.populated, SHOT_SIZE, &files)
            .unwrap();
        image::load_from_memory(&png).unwrap().to_rgba8()
    };
    let picture = shoot(1000);
    picture.save(shots().join("below-the-fold.png")).unwrap();
    let (width, height) = picture.dimensions();
    assert_eq!(width, SHOT_SIZE[0]);
    assert!(height > 1000 && height < MAX_SHOT_HEIGHT, "{height}");
    let magenta = picture
        .enumerate_pixels()
        .filter(|(_, _, pixel)| pixel.0 == MAGENTA);
    let rows: Vec<u32> = magenta.map(|(_, y, _)| y).collect();
    assert!(rows.first().is_some_and(|y| *y > SHOT_SIZE[1]), "{rows:?}");
    let tall = shoot(5000);
    assert_eq!(tall.dimensions(), (SHOT_SIZE[0], MAX_SHOT_HEIGHT));
}

/// A picture too big for the GPU once panicked in egui while a panel was
/// drawn, and egui's texture changes, dropped unapplied as that unwound,
/// panicked again, which ends the process. A bug while drawing fails just
/// that picture, with what it said, and the next is drawn as usual.
#[test]
fn a_panic_while_drawing_fails_just_that_picture() {
    let doc = json!({"pipeui": 1, "id": "art", "title": "Art",
                     "ui": {"kind": "image", "id": "view", "src": "art/a.png",
                            "height": 240, "alt": "Sprite"}});
    let compiled =
        pipeui_core::compile(&doc, &polywright_core::pipe_catalog::catalog(), &NoAssets).unwrap();
    let broken =
        |_: &str| -> Option<std::sync::Arc<[u8]>> { panic!("the picture is too big for the GPU") };
    let camera = OffscreenCamera::new(None);
    let error = camera
        .shoot(&compiled, &[], SHOT_SIZE, &broken)
        .unwrap_err();
    assert!(
        error.starts_with("PolyWright couldn't draw the panel: "),
        "{error}"
    );
    assert!(error.contains("too big for the GPU"), "{error}");
    let png = camera.shoot(&compiled, &[], SHOT_SIZE, &pictures).unwrap();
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
