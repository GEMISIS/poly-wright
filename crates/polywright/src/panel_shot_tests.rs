//! Panels drawn off screen on a real GPU: the item board recipe and a test
//! project's Levels panel, empty and with items, read back as PNGs of the
//! size asked for. The pictures are left in the system's temporary folder
//! (`polywright-panel-shots/`) to look at.

use std::collections::BTreeMap;
use std::path::PathBuf;

use pipeui_core::host::AssetReader;
use polywright_project_agent::{SHOT_SIZE, panel_states};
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
/// `<name>.png`, and checked to be a picture of [`SHOT_SIZE`] with
/// something on it.
fn draw(name: &str, doc: &Value, assets: &dyn AssetReader, items: BTreeMap<String, Value>) {
    let runner = pipeui_wasm::WasmRunner::new(pipeui_wasm::RunnerOptions::default());
    let states = panel_states(doc, assets, &runner, items);
    let compiled = states.compiled.expect("the panel compiles");
    let camera = OffscreenCamera::new(None);
    for (suffix, updates) in [("-empty", &states.empty), ("", &states.populated)] {
        let png = camera.shoot(&compiled, updates, SHOT_SIZE).unwrap();
        let picture = image::load_from_memory(&png).unwrap().to_rgba8();
        assert_eq!(picture.dimensions(), (SHOT_SIZE[0], SHOT_SIZE[1]));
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
    let error = camera.shoot(&compiled, &[], SHOT_SIZE).unwrap_err();
    assert!(error.contains("no GPU"), "{error}");
    assert!(png([2, 2], vec![0; 3]).is_err());
}
