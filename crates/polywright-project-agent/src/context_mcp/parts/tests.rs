//! A run is told a part's contract.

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
    std::fs::remove_dir_all(dir.join("items/level/one.yaml")).unwrap();
    std::fs::create_dir_all(dir.join("kinds/bad.yaml")).unwrap();
    let args = json!({"item": "level/two", "slot": "map"});
    assert_eq!(f.refused("describe_part", args), "MutationNotPermitted");
}
