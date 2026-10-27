//! Animated parts through the item sinks: read as an animation element's
//! document, saved from its bundle, and asked for by a dispatch.

use polywright_context::testing::Seed;
use base64::Engine as _;
use chrono::TimeZone;
use image::{Rgba, RgbaImage};
use serde_json::json;

use super::*;
use crate::kind::KindDef;
use crate::kind::animation::job::Budget;
use crate::store::MemoryStateStore;

/// Heroes with an animated sprite; `layout` says where their files go.
fn catalog(layout: bool) -> KindCatalog {
    let folder = match layout {
        true => "[layout]\nfolder = \"art\"\nfile = \"{id}/{slot}.{ext}\"\n",
        false => "",
    };
    let hero: KindDef = toml::from_str(&format!(
        r#"
id = "hero"
name = "Hero"
{folder}
[[parts]]
name = "sprite"
accepts = ["image/*"]
[parts.animation]
frame_size = "2x2"
states = [{{ name = "idle", frames = 2 }}]
"#
    ))
    .unwrap();
    let (catalog, problems) = KindCatalog::with_project(vec![hero]);
    assert_eq!(problems, vec![]);
    catalog
}

fn now() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 10, 22, 12, 0, 0).unwrap()
}

fn store() -> MemoryStateStore {
    let store = MemoryStateStore::default();
    let hero = ItemRecord::new(KindId::new("hero").unwrap(), ItemId("knight".to_owned()));
    store.save_item(&hero).unwrap();
    store
}

fn target() -> PartTarget {
    part_target(&json!({"key": "hero/knight"})).unwrap()
}

/// What an animation element saves: idle's two frames, red then green.
fn bundle() -> Vec<u8> {
    let mut sheet = RgbaImage::new(4, 2);
    for (x, color) in [(0, [255, 0, 0, 255]), (2, [0, 255, 0, 255])] {
        let frame = RgbaImage::from_pixel(2, 2, Rgba(color));
        image::imageops::replace(&mut sheet, &frame, x, 0);
    }
    let sheet = base64::engine::general_purpose::STANDARD.encode(files::encode(&sheet));
    json!({"frame_size": "2x2", "fps": 8, "states": [{"name": "idle", "frames": 2}],
           "sheet": sheet})
    .to_string()
    .into_bytes()
}

fn doc(store: &MemoryStateStore, catalog: &KindCatalog, root: &std::path::Path) -> Value {
    let read = read_part(store, catalog, root, &target()).unwrap().unwrap();
    serde_json::from_slice(&read).unwrap()
}

#[test]
fn an_animated_part_reads_as_its_editor_s_document_and_saves_whole() {
    let dir = tempfile::tempdir().unwrap();
    let (catalog, store) = (catalog(true), store());
    let store = super::tests::with_kinds(store, &catalog);
    // Before it has files, its declared states, blank.
    assert_eq!(
        doc(&store, &catalog, dir.path())["states"],
        json!([{"name": "idle", "loop": true, "frames": 2}])
    );
    let bytes = bundle();
    let write = PartWrite {
        target: &target(),
        mime: "application/json",
        bytes: &bytes,
    };
    let saved = write_part(&store, &catalog, dir.path(), write, Some("hero"), now()).unwrap();
    let paths: Vec<&str> = saved.parts.iter().map(|part| part.path.as_str()).collect();
    assert_eq!(paths, ["art/knight/sprite.json", "art/knight/sprite.png"]);
    assert_eq!(saved.updated, Some(now()));
    assert_eq!(saved.problems(&catalog), Vec::<String>::new());
    let read = doc(&store, &catalog, dir.path());
    assert_eq!(read["sheet"], "art/knight/sprite.png");
    assert_eq!(read["states"][0]["frames"][1], json!({"x": 2, "y": 0}));
    // Saved again, the key pose it was drawn from stays.
    let spec = catalog
        .slot("hero", "sprite")
        .unwrap()
        .animation
        .clone()
        .unwrap();
    let mut animation = files::read(dir.path(), &saved, "sprite", &spec);
    animation.key = Some(RgbaImage::new(2, 2));
    let mut keyed = saved.clone();
    let registry = MimeRegistry::builtin();
    let layout = Layout::new("art", "{id}/{slot}.{ext}");
    files::write(
        dir.path(),
        &mut keyed,
        ("sprite", &spec),
        &layout,
        &animation,
        &registry,
    )
    .unwrap();
    store.save_item(&keyed).unwrap();
    let again = write_part(&store, &catalog, dir.path(), write, None, now()).unwrap();
    assert!(
        again
            .parts
            .iter()
            .any(|part| part.path.as_str() == "art/knight/sprite-key.png")
    );
}

/// A part landed as a sprite artist leaves it, in its slot in this order:
/// the index (one sheet, no state with a speed of its own), the key pose,
/// and the sheet, idle's two cells red then green and walk's three blue.
fn landed(store: &MemoryStateStore, root: &std::path::Path) {
    let registry = MimeRegistry::builtin();
    let index = json!({"frame_size": "2x2", "fps": 8, "storage": "sheet",
        "sheet": "knight-sprite.png", "key": "knight-sprite-key.png", "states": [
        {"name": "idle", "loop": true, "frames": [{"x": 0, "y": 0}, {"x": 2, "y": 0}]},
        {"name": "walk", "loop": false,
         "frames": [{"x": 0, "y": 2}, {"x": 2, "y": 2}, {"x": 4, "y": 2}]}]});
    let mut sheet = RgbaImage::new(6, 4);
    for (x, y, color) in [
        (0, 0, [255, 0, 0, 255]),
        (2, 0, [0, 255, 0, 255]),
        (0, 2, [0, 0, 255, 255]),
        (2, 2, [0, 0, 255, 255]),
        (4, 2, [0, 0, 255, 255]),
    ] {
        image::imageops::replace(&mut sheet, &RgbaImage::from_pixel(2, 2, Rgba(color)), x, y);
    }
    let key = RgbaImage::from_pixel(2, 2, Rgba([9, 9, 9, 255]));
    let mut hero = store.load_item(&target().key).unwrap().unwrap();
    std::fs::create_dir_all(root.join("characters")).unwrap();
    for (path, bytes) in [
        (
            "characters/knight-sprite.json",
            index.to_string().into_bytes(),
        ),
        ("characters/knight-sprite-key.png", files::encode(&key)),
        ("characters/knight-sprite.png", files::encode(&sheet)),
    ] {
        std::fs::write(root.join(path), &bytes).unwrap();
        let path = ProjectPath::new(path).unwrap();
        hero.parts
            .push(PartRef::detect("sprite", path, bytes, &registry));
    }
    store.save_item(&hero).unwrap();
}

#[test]
fn a_landed_sheet_reads_with_its_cells_and_saves_back_in_place() {
    let dir = tempfile::tempdir().unwrap();
    let (catalog, store) = (catalog(true), store());
    let store = super::tests::with_kinds(store, &catalog);
    landed(&store, dir.path());
    // The editor is sent the index, its pictures as project paths, and
    // nothing as null: a state without a speed of its own has none.
    let read = doc(&store, &catalog, dir.path());
    assert_eq!(read["sheet"], "characters/knight-sprite.png");
    assert_eq!(read["key"], "characters/knight-sprite-key.png");
    assert_eq!(read["states"][1]["frames"][2], json!({"x": 4, "y": 2}));
    assert_eq!(
        read["states"][0],
        json!({"name": "idle", "loop": true, "frames": [{"x": 0, "y": 0}, {"x": 2, "y": 0}]})
    );
    // Saved as the editor saves it: the same files, the key pose kept.
    let bytes = bundle();
    let write = PartWrite {
        target: &target(),
        mime: "application/json",
        bytes: &bytes,
    };
    let saved = write_part(&store, &catalog, dir.path(), write, Some("hero"), now()).unwrap();
    let paths: Vec<&str> = saved.parts.iter().map(|part| part.path.as_str()).collect();
    assert_eq!(
        paths,
        [
            "characters/knight-sprite.json",
            "characters/knight-sprite-key.png",
            "characters/knight-sprite.png"
        ]
    );
    let read = doc(&store, &catalog, dir.path());
    assert_eq!(read["sheet"], "characters/knight-sprite.png");
    assert_eq!(read["key"], "characters/knight-sprite-key.png");
    assert_eq!(read["states"][0]["frames"][1], json!({"x": 2, "y": 0}));
}

#[test]
fn an_animation_s_save_that_isn_t_one_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let (catalog, store) = (catalog(false), store());
    let store = super::tests::with_kinds(store, &catalog);
    let save = |bytes: &[u8]| {
        let write = PartWrite {
            target: &target(),
            mime: "application/json",
            bytes,
        };
        write_part(&store, &catalog, dir.path(), write, None, now())
    };
    assert!(
        save(b"not json")
            .unwrap_err()
            .starts_with("an animation is saved as")
    );
    assert!(
        save(b"{}")
            .unwrap_err()
            .starts_with("this is not an animation")
    );
    // A kind with no layout keeps its files in a folder named after it.
    let saved = save(&bundle()).unwrap();
    assert_eq!(saved.parts[0].path.as_str(), "hero/knight-sprite.json");
    // Its index gone from disk, it reads as its declaration again.
    std::fs::remove_file(dir.path().join("hero/knight-sprite.json")).unwrap();
    assert_eq!(doc(&store, &catalog, dir.path()).get("sheet"), None);
    // Files that can't be written, and an item that doesn't fit its kind.
    std::fs::remove_dir_all(dir.path().join("hero")).unwrap();
    std::fs::write(dir.path().join("hero"), "").unwrap();
    assert!(save(&bundle()).unwrap_err().starts_with("couldn't write"));
    std::fs::remove_file(dir.path().join("hero")).unwrap();
    let mut odd = store.load_item(&target().key).unwrap().unwrap();
    odd.parts.push(PartRef::detect(
        "ghost",
        ProjectPath::new("x.png").unwrap(),
        Vec::new(),
        &MimeRegistry::builtin(),
    ));
    store.save_item(&odd).unwrap();
    assert!(
        save(&bundle())
            .unwrap_err()
            .contains("doesn't fit its kind")
    );
}

#[test]
fn a_dispatch_asks_for_a_state_or_a_frame_at_a_budget() {
    let asked = dispatch(
        &json!({"items": [], "animation": {"state": "walk", "frame": 2,
                                                            "budget": "cheap"}}),
    )
    .unwrap()
    .animation
    .unwrap();
    assert_eq!(asked.state.as_deref(), Some("walk"));
    assert_eq!((asked.frame, asked.budget), (Some(2), Budget::Cheap));
    assert_eq!(
        dispatch(&json!({"animation": null})).unwrap().animation,
        None
    );
    let wrong = dispatch(&json!({"animation": {"budget": "lavish"}})).unwrap_err();
    assert!(wrong.starts_with("animation is {\"state\": \"walk\""));
}
