//! A run is told a part's contract, and the file it points a part at is
//! held to it.

use polywright_context::backend::FsItems;
use polywright_context::ids::ItemId;
use polywright_context::item::{ItemRecord, ItemRef};
use polywright_context::kind::{KindDef, KindId};
use polywright_context::testing::Seed;
use serde_json::json;

use crate::context_mcp::tests::{Fixture, fixture};

/// The fixture, with a tile set kind, a level kind whose 3x2 map is drawn
/// from it, the meadow set and level one linked to it, and a desk that
/// proposes changes to level one.
fn levels() -> Fixture {
    let f = fixture();
    let items = FsItems::new(f.root());
    for text in [
        "id: tileset\nname: Tile set\nparts:\n  - { name: tiles, accepts: [\"image/*\"], contract: tile_sheet@1, spec: { tile_size: 16 } }\n",
        "id: level\nname: Level\nparts:\n  - { name: map, accepts: [application/json], contract: tile_map@1, spec: { width: 3, height: 1, tileset: tileset } }\nrefs:\n  - { name: tileset, kind: tileset }\n",
    ] {
        let kind: KindDef = panel_spec::yaml::from_yaml(text).unwrap();
        items.save_kind(&kind).unwrap();
    }
    let mut meadow = ItemRecord::new(KindId::new("tileset").unwrap(), ItemId("meadow".to_owned()));
    meadow.fields.insert(
        "tiles".to_owned(),
        json!([{"name": "grass", "shape": "fill"}]),
    );
    items.save_item(&meadow).unwrap();
    let mut one = ItemRecord::new(KindId::new("level").unwrap(), ItemId("one".to_owned()));
    one.refs.push(ItemRef {
        name: "tileset".to_owned(),
        kind: KindId::new("tileset").unwrap(),
        id: ItemId("meadow".to_owned()),
    });
    items.save_item(&one).unwrap();
    f.desk(|desk| {
        desk.scope.mutate_items.insert("level/one".to_owned());
        desk.fed.insert("level/one".to_owned(), 1);
    });
    f
}

/// Write `doc` in the run's copy at `path`.
fn wrote(f: &Fixture, path: &str, doc: &str) {
    let full = f.workspace.path().join(path);
    std::fs::create_dir_all(full.parent().unwrap()).unwrap();
    std::fs::write(full, doc).unwrap();
}

#[test]
fn a_run_reads_a_parts_contract_spec_schema_and_tiles() {
    let f = levels();
    let (context, error) = f.call("describe_part", json!({"item": "level/one", "slot": "map"}));
    assert!(!error, "{context}");
    assert_eq!(context["contract"], "tile_map@1");
    assert_eq!(context["spec"]["width"], 3);
    assert_eq!(context["tileset"]["tiles"], json!(["grass"]));
    // A part with no contract, or a spec that isn't complete, says so.
    let code = f.refused(
        "describe_part",
        json!({"item": "shot/opening", "slot": "frame"}),
    );
    assert_eq!(code, "BindingUnresolvable");
    let (bare, error) = f.call(
        "describe_part",
        json!({"item": "tileset/bare", "slot": "tiles"}),
    );
    assert!(error);
    assert!(bare.to_string().contains("/tiles"), "{bare}");
    assert_eq!(
        f.refused(
            "describe_part",
            json!({"item": "Not An Item", "slot": "map"})
        ),
        "SchemaViolation"
    );
    assert_eq!(
        f.refused(
            "describe_part",
            json!({"item": "level/Not An Id", "slot": "map"})
        ),
        "BindingUnresolvable"
    );
}

#[test]
fn a_map_that_breaks_its_contract_is_refused_with_each_problem_and_a_right_one_is_staged() {
    let f = levels();
    wrote(
        &f,
        "levels/one-map.json",
        r#"{"width":3,"height":1,"tileset":"meadow","grid":[["grass","lava",null]],"entities":[]}"#,
    );
    let args = json!({"item": "level/one", "slot": "map", "path": "levels/one-map.json"});
    let (refusal, error) = f.call("propose_set_asset", args.clone());
    assert!(error);
    let refusal = &refusal["error"];
    assert_eq!(refusal["code"], "SchemaViolation");
    assert!(
        refusal["message"]
            .as_str()
            .unwrap()
            .contains("at /grid/0/1"),
        "{refusal}"
    );
    assert_eq!(refusal["actual"], "\"lava\"");
    assert!(refusal["suggestions"][0].as_str().unwrap().contains("null"));
    wrote(
        &f,
        "levels/one-map.json",
        r#"{"width":3,"height":1,"tileset":"meadow","grid":[["grass",null,null]],"entities":[]}"#,
    );
    let (staged, error) = f.call("propose_set_asset", args);
    assert!(!error, "{staged}");
    assert_eq!(f.staged().len(), 1);
}

#[test]
fn a_part_that_cannot_be_read_is_refused_not_guessed() {
    let f = levels();
    assert_eq!(
        f.refused("describe_part", json!({"item": "level/one"})),
        "SchemaViolation"
    );
    // The model designer's check is a read every run has.
    let (checked, error) = f.call("check_model", json!({"model": {"kinds": []}}));
    assert!(!error);
    assert_eq!(checked["ok"], true);
    // An item whose record can't be read, then kinds that can't be.
    let dir = f.root().join(".polywright");
    std::fs::remove_file(dir.join("items/level/one.yaml")).unwrap();
    std::fs::create_dir_all(dir.join("items/level/one.yaml")).unwrap();
    let args = json!({"item": "level/one", "slot": "map"});
    assert_eq!(f.refused("describe_part", args), "MutationNotPermitted");
    wrote(&f, "levels/one-map.json", "{}");
    let set = json!({"item": "level/one", "slot": "map", "path": "levels/one-map.json"});
    assert_eq!(
        f.refused("propose_set_asset", set.clone()),
        "MutationNotPermitted"
    );
    std::fs::remove_dir_all(dir.join("items/level/one.yaml")).unwrap();
    std::fs::create_dir_all(dir.join("kinds/bad.yaml")).unwrap();
    let args = json!({"item": "level/two", "slot": "map"});
    assert_eq!(f.refused("describe_part", args), "MutationNotPermitted");
    let set = json!({"item": "level/two", "slot": "map", "path": "levels/one-map.json"});
    assert_eq!(f.refused("propose_set_asset", set), "MutationNotPermitted");
}

/// The fixture with the hop game's kinds and items, and a desk that
/// proposes changes to every one of them.
fn hop() -> Fixture {
    use crate::tests::wrong_files::{hop_items, hop_kinds};
    let f = fixture();
    let items = FsItems::new(f.root());
    for kind in hop_kinds() {
        items.save_kind(&kind).unwrap();
    }
    for item in hop_items() {
        items.save_item(&item).unwrap();
    }
    f.desk(|desk| {
        for item in hop_items() {
            desk.scope.mutate_items.insert(item.key().to_string());
            desk.fed.insert(item.key().to_string(), 1);
        }
    });
    f
}

#[test]
fn the_same_wrong_file_is_refused_by_a_proposal_with_the_one_check_s_error() {
    // A proposal held a binary part to nothing: a 48x48 picture for a 32x32
    // slot, or a 61 s track for a 60 s one, was staged as proposed.
    for wrong in crate::tests::wrong_files::wrong_files() {
        let f = hop();
        let path = format!("made/{}", wrong.name);
        let full = f.workspace.path().join(&path);
        std::fs::create_dir_all(full.parent().unwrap()).unwrap();
        std::fs::write(full, &wrong.bytes).unwrap();
        let args = json!({"item": wrong.item, "slot": wrong.slot, "path": path});
        let (refusal, error) = f.call("propose_set_asset", args);
        assert!(error, "{}: {refusal}", wrong.name);
        let refusal = &refusal["error"];
        assert_eq!(refusal["code"], "SchemaViolation", "{}", wrong.name);
        let message = refusal["message"].as_str().unwrap();
        assert!(
            message.contains(&wrong.error.to_string()),
            "{}: {message}",
            wrong.name
        );
        assert_eq!(refusal["expected"], wrong.error.expected, "{}", wrong.name);
        assert_eq!(refusal["actual"], wrong.error.actual, "{}", wrong.name);
        assert!(f.staged().is_empty(), "{} was staged", wrong.name);
    }
}
