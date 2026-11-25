//! A map an agent laid out, kept and held to what its spec asks of one
//! made now ([`super::made`]).

use leviath_core::mime::sha256_hex;
use serde_json::json;

use super::*;

/// A tile set kind and a stage kind whose 4x3 map says how full it is and
/// where a start stands.
const KINDS: [&str; 2] = [
    "id = \"tileset\"\nname = \"Tile set\"\n[[parts]]\nname = \"tiles\"\n\
     accepts = [\"image/*\"]\ncontract = \"tile_sheet@1\"\nspec = { tile_size = 16 }\n",
    "id = \"stage\"\nname = \"Stage\"\n[[parts]]\nname = \"map\"\n\
     accepts = [\"application/json\"]\ncontract = \"tile_map@1\"\n[parts.spec]\nwidth = 4\n\
     height = 3\ntileset = \"tileset\"\nfill = \"medium\"\n\
     entities = [{ name = \"start\", placed = \"above_tile\" }]\n[[refs]]\n\
     name = \"tileset\"\nkind = \"tileset\"\n[layout]\nfolder = \"stages\"\n",
];

/// The story rig with those kinds, the meadow set (grass and flower) and
/// `stage/one` drawn from it, in the project and in the task's copy.
fn stage_rig() -> (Unit, PathBuf) {
    let (unit, dir) = rig();
    let copy = FsStateStore::new(&dir);
    for kind in KINDS {
        let kind = toml::from_str(kind).unwrap();
        unit.rig.store.inner.save_kind(&kind).unwrap();
    }
    let mut meadow = item("tileset/meadow");
    meadow.fields.insert(
        "tiles".to_owned(),
        json!([{"name": "grass", "shape": "fill"}, {"name": "flower", "shape": "subject"}]),
    );
    let mut one = item("stage/one");
    one.refs.push(link("tileset", "tileset/meadow"));
    for item in [meadow, one] {
        unit.rig.store.inner.save_item(&item).unwrap();
        copy.save_item(&item).unwrap();
    }
    (unit, dir)
}

/// Land `map` as the run's one file for `stage/one`'s map: what was
/// checked, and the task's notes.
fn land(unit: &Unit, map: &serde_json::Value) -> (Checked, Vec<String>) {
    let bytes = map.to_string().into_bytes();
    unit.rig.backend.inner.on_run_file(Ok(bytes));
    let mut laid = plan(&[("stage", Some("map"))], Some("stage/one"));
    laid.slot = Some("map".to_owned());
    laid.from = Vec::new();
    let mut result = result(vec![output("map", "map.json", "application/json")]);
    let kept = unit
        .service
        .keep_outputs(&record(laid), &TaskStatus::Succeeded, &mut result);
    (kept.checked, result.notes)
}

#[test]
fn a_map_too_empty_with_a_marker_in_the_air_is_kept_and_goes_back_with_the_numbers() {
    let (unit, dir) = stage_rig();
    let thin = json!({"width": 4, "height": 3, "tileset": "meadow",
        "grid": [[null, null, null, null], [null, null, null, null], ["grass", null, null, null]],
        "entities": [{"kind": "start", "x": 2, "y": 1}]});
    let (checked, notes) = land(&unit, &thin);
    // It is kept: it holds to its contract, reads and draws.
    let item = saved(&dir, "stage/one").unwrap();
    assert_eq!(item.parts.len(), 1);
    assert_eq!(item.parts[0].path.as_str(), "stages/one-map.json");
    let kept = std::fs::read(dir.join("stages/one-map.json")).unwrap();
    assert_eq!(kept, thin.to_string().into_bytes());
    // And found lacking, for its agent to put right: no part of it holds.
    assert_eq!(checked.sound, Vec::new());
    assert_eq!(checked.findings.len(), 1);
    let finding = &checked.findings[0];
    assert_eq!(
        (finding.item.to_string().as_str(), finding.slot.as_str()),
        ("stage/one", "map")
    );
    assert_eq!(finding.file, None);
    assert_eq!(finding.sha256, Some(sha256_hex(&kept)));
    assert_eq!(finding.sha256, Some(item.parts[0].blob.sha256.clone()));
    let said: Vec<(&str, &str)> = finding
        .errors
        .iter()
        .map(|e| (e.pointer.as_str(), e.actual.as_str()))
        .collect();
    assert_eq!(
        said,
        [
            ("/grid", "1 of 12 cells hold a tile (8%)"),
            ("/entities/0", "the cell below x 2, y 1 is empty: it floats"),
        ]
    );
    assert_eq!(
        notes,
        [
            "stage/one's map: One tile of its tile set is not used: flower.",
            "stage/one's map was kept, and goes back to its agent for what it lacks:\n\
             stage/one's map at /grid: expected 15% to 35% of its cells holding a tile (2 to 4 \
             of 12), as its fill, medium, says, found 1 of 12 cells hold a tile (8%). lay out \
             more of it: build on what is there\n\
             stage/one's map at /entities/0: expected a start in an empty cell directly above \
             a cell that holds a tile, found the cell below x 2, y 1 is empty: it floats. move \
             this start to such a cell, or change the tiles around it",
        ]
    );
}

#[test]
fn a_map_laid_out_as_its_spec_asks_holds() {
    let (unit, dir) = stage_rig();
    let good = json!({"width": 4, "height": 3, "tileset": "meadow",
        "grid": [[null, null, null, null], [null, null, null, "flower"], ["grass", "grass", "grass", null]],
        "entities": [{"kind": "start", "x": 0, "y": 1}]});
    let (checked, notes) = land(&unit, &good);
    assert_eq!(notes, Vec::<String>::new());
    assert_eq!(checked.findings, Vec::new());
    assert_eq!(checked.sound, [(key("stage/one"), "map".to_owned())]);
    assert_eq!(saved(&dir, "stage/one").unwrap().parts.len(), 1);
}
