use panel_spec::contract::{Contract, ContractRef};
use serde_json::{Value, json};

use super::*;
use crate::ids::ItemId;
use crate::item::ItemRef;
use crate::kind::{KindId, PartSlot};

fn slot(name: &str, contract: Contract, spec: Value) -> PartSlot {
    PartSlot {
        name: name.to_owned(),
        accepts: contract.accepts().iter().map(|t| (*t).to_owned()).collect(),
        many: false,
        description: String::new(),
        purpose: None,
        contract: Some(ContractRef::current(contract)),
        spec: spec.as_object().cloned().unwrap_or_default(),
    }
}

fn kind(parts: Vec<PartSlot>) -> KindDef {
    KindDef {
        parts,
        ..KindDef::new(KindId::new("thing").unwrap(), "Thing")
    }
}

/// An item `thing/a` with `fields` and links `refs` (name, kind/id).
fn item(fields: Value, refs: &[(&str, &str)]) -> ItemRecord {
    let mut record = ItemRecord::new(KindId::new("thing").unwrap(), ItemId("a".to_owned()));
    record.fields = fields.as_object().cloned().unwrap();
    for (name, to) in refs {
        let key = ItemKey::parse(to).unwrap();
        record.refs.push(ItemRef {
            name: (*name).to_owned(),
            kind: key.kind,
            id: key.id,
        });
    }
    record
}

#[test]
fn no_value_is_null_or_an_empty_list_text_or_object() {
    for value in [json!(null), json!([]), json!(""), json!({})] {
        assert!(empty(&value), "{value}");
    }
    for value in [
        json!(0),
        json!(false),
        json!([0]),
        json!(" "),
        json!({"a": 1}),
    ] {
        assert!(!empty(&value), "{value}");
    }
}

#[test]
fn numbers_are_the_same_by_value_at_every_depth() {
    assert!(same(&json!(60), &json!(60.0)));
    assert!(same(&json!([64, 64]), &json!([64.0, 64.0])));
    assert!(same(
        &json!({"size": {"w": 4}, "tags": ["a"]}),
        &json!({"tags": ["a"], "size": {"w": 4.0}})
    ));
    assert!(!same(&json!([64, 64]), &json!([64, 32])));
    assert!(!same(&json!([64]), &json!([64, 64])));
    assert!(!same(&json!({"w": 4}), &json!({"w": 4, "h": 4})));
    assert!(!same(&json!({"w": 4}), &json!({"h": 4})));
    assert!(!same(&json!("4"), &json!(4)));
}

#[test]
fn a_value_moved_is_one_the_part_held_and_an_empty_one_is_a_gap() {
    let sheet = slot("sheet", Contract::TileSheet, json!({"tile_size": 16}));
    let mut def = kind(vec![sheet]);
    let tiles = json!({"tiles": [{"name": "grass", "shape": "fill"}]});
    // No tiles, or an empty list of them: filling the gap moves nothing.
    for before in [json!({}), json!({"tiles": []}), json!({"tiles": null})] {
        let found = moved(&def, &item(before, &[]), &item(tiles.clone(), &[]));
        assert!(found.is_empty(), "{found:?}");
    }
    // Tiles it had are held; the kind's tile size written out is not moved.
    let other = json!({"tiles": [{"name": "sand", "shape": "fill"}], "tile_size": 16.0});
    let found = moved(&def, &item(tiles.clone(), &[]), &item(other, &[]));
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].via, Via::Field("tiles".to_owned()));
    assert_eq!(found[0].slot, "sheet");
    assert_eq!(found[0].from, tiles["tiles"]);
    assert!(!found[0].taken_off && !found[0].kinds);
    let gone = moved(&def, &item(tiles, &[]), &item(json!({}), &[]));
    assert_eq!((gone[0].to.clone(), gone[0].taken_off), (None, true));
    // A part with no contract holds nothing.
    def.parts[0].contract = None;
    assert_eq!(spec_values(&def, &def.parts[0], &Map::new()), None);
    let loose = moved(
        &def,
        &item(json!({"tiles": [1]}), &[]),
        &item(json!({}), &[]),
    );
    assert!(loose.is_empty());
}

#[test]
fn a_link_a_spec_reads_through_is_held_like_a_field() {
    let map = slot(
        "map",
        Contract::TileMap,
        json!({"width": 2, "height": 1, "tileset": "set"}),
    );
    let def = kind(vec![map]);
    let meadow = [("set", "tileset/meadow")];
    let at = |refs: &[(&str, &str)]| item(json!({}), refs);
    // Re-pointed, or taken off: moved.
    let repointed = moved(&def, &at(&meadow), &at(&[("set", "tileset/desert")]));
    assert_eq!(repointed.len(), 1, "{repointed:?}");
    assert_eq!(repointed[0].via, Via::Link("set".to_owned()));
    assert_eq!(repointed[0].param, "tileset");
    assert_eq!(repointed[0].from, json!("tileset/meadow"));
    assert_eq!(repointed[0].to, Some(json!("tileset/desert")));
    let off = moved(&def, &at(&meadow), &at(&[]));
    assert_eq!((off[0].to.clone(), off[0].taken_off), (None, true));
    // Linked where nothing was, the same again, or another link: free.
    assert!(moved(&def, &at(&[]), &at(&meadow)).is_empty());
    assert!(moved(&def, &at(&meadow), &at(&[("set", "tileset/meadow")])).is_empty());
    let other = [("set", "tileset/meadow"), ("hero", "creature/frog")];
    assert!(moved(&def, &at(&meadow), &at(&other)).is_empty());
    // A map whose kind names no link reads through none.
    let unlinked = kind(vec![slot("map", Contract::TileMap, json!({"width": 2}))]);
    assert!(moved(&unlinked, &at(&meadow), &at(&[])).is_empty());
}

#[test]
fn the_refusal_names_what_sets_it_and_what_the_run_did() {
    let key = ItemKey::parse("thing/a").unwrap();
    let field = |to: Option<Value>, taken_off: bool, kinds: bool| Moved {
        via: Via::Field("seconds".to_owned()),
        slot: "music".to_owned(),
        param: "seconds".to_owned(),
        from: json!(45),
        to,
        taken_off,
        kinds,
    };
    let set = refusal(&key, &[field(Some(json!(30)), false, true)]);
    assert_eq!(set.actual.as_deref(), Some("`seconds` set to 30"));
    let off = refusal(&key, &[field(Some(json!(60)), true, true)]);
    assert_eq!(
        off.message,
        "`seconds` sets what thing/a's music part is held to (its seconds, 45): that is the \
         asker's to change, not this run's. Keep `seconds` at 45 and make the music at it, as \
         the item has it, or say in your result that it can't be made so and what can."
    );
    assert_eq!(
        off.actual.as_deref(),
        Some("`seconds` taken off, so the kind's 60 would stand in place of the item's 45")
    );
    let default = refusal(&key, &[field(Some(json!(60)), true, false)]);
    assert_eq!(
        default.actual.as_deref(),
        Some("`seconds` taken off, so the default 60 would stand in place of the item's 45")
    );
    let bare = refusal(&key, &[field(None, true, false)]);
    assert_eq!(bare.actual.as_deref(), Some("`seconds` taken off"));
    let link = |to: Option<Value>| Moved {
        via: Via::Link("set".to_owned()),
        slot: "map".to_owned(),
        param: "tileset".to_owned(),
        from: json!("tileset/meadow"),
        to,
        taken_off: false,
        kinds: false,
    };
    let unlinked = refusal(&key, &[link(None)]);
    assert_eq!(unlinked.actual.as_deref(), Some("`set` unlinked"));
    assert_eq!(
        unlinked.expected.as_deref(),
        Some("`set` left linked to tileset/meadow")
    );
}
