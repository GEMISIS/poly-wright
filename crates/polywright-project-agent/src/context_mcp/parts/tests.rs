//! A run is told a part's contract, and the file it points a part at is
//! held to it.

use panel_spec::contract::ContractError;
use panel_spec::error::ErrorCode;
use polywright_context::backend::FsItems;
use polywright_context::ids::ItemId;
use polywright_context::item::{ItemRecord, ItemRef};
use polywright_context::kind::{KindDef, KindId};
use polywright_context::testing::Seed;
use serde_json::{Value, json};

use super::check_made;
use crate::context_mcp::Run;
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

/// Leave the service's answer for `made` in the fixture's run: `bytes` as
/// the file, or `error` as why there is none.
fn answered(f: &Fixture, made: &str, bytes: Option<&[u8]>, error: Option<&str>) {
    use crate::made_desk::{MadeAnswer, request_id, write_answer};
    let staged = polywright_context::stage::StagedRun::new(f.root(), &f.site.run);
    let answer = MadeAnswer {
        made: made.to_owned(),
        error: error.map(str::to_owned),
    };
    write_answer(staged.dir(), &request_id(made), &answer, bytes);
}

#[test]
fn a_check_stage_measures_what_its_run_made_and_sees_what_landing_will_say() {
    // Live run 15's composer could only guess at its track's length: a
    // check stage sees stand-ins. check_made measures the made file and
    // holds it to the part's contract, with landing's own check.
    use crate::tests::wrong_files::{png_of, wav, wrong_files};
    let f = hop();
    answered(&f, "one.wav", Some(&wav(62.0)), None);
    let args = json!({"made": "one.wav", "item": "level/one", "slot": "music"});
    let (checked, error) = f.call("check_made", args);
    assert!(!error, "{checked}");
    assert_eq!(checked["contract"], "audio@1");
    assert_eq!(checked["mime"], "audio/wav");
    assert_eq!(checked["holds"], false);
    assert_eq!(checked["is"], "a 62.0 s sound, 1 channels at 8000 Hz");
    let errors: Vec<ContractError> = serde_json::from_value(checked["errors"].clone()).unwrap();
    assert_eq!(errors, [wrong_files()[1].error.clone()]);
    // A take a little off the length (within 3%) holds.
    answered(&f, "two.wav", Some(&wav(60.8)), None);
    let args = json!({"made": "two.wav", "item": "level/one", "slot": "music"});
    let (near, error) = f.call("check_made", args);
    assert!(!error, "{near}");
    assert_eq!(near["errors"], json!([]));
    // What can't be measured is said so: the spec says it loops.
    let unmeasured = checked["unmeasured"]["loop"].as_str().unwrap();
    assert!(
        unmeasured.starts_with("not measured: the spec says it loops"),
        "{unmeasured}"
    );
    assert!(
        unmeasured.contains("end doesn't meet its start"),
        "{unmeasured}"
    );
    // A right file holds, measured, with nothing unmeasured.
    answered(&f, "frog.png", Some(&png_of(32, 32)), None);
    let args = json!({"made": "frog.png", "item": "portrait/frog", "slot": "picture"});
    let (checked, error) = f.call("check_made", args);
    assert!(!error, "{checked}");
    assert_eq!(checked["holds"], true);
    assert_eq!(checked["errors"], json!([]));
    assert_eq!(checked["is"], "a 32x32 picture with an alpha channel");
    assert_eq!(checked["unmeasured"], Value::Null);
    // A map is held to the tile set its level links to.
    let map = &wrong_files()[3];
    answered(&f, "one-map.json", Some(&map.bytes), None);
    let args = json!({"made": "one-map.json", "item": "level/one", "slot": "map"});
    let (checked, error) = f.call("check_made", args);
    assert!(!error, "{checked}");
    let errors: Vec<ContractError> = serde_json::from_value(checked["errors"].clone()).unwrap();
    assert_eq!(errors, std::slice::from_ref(&map.error));
    // A tile sheet is never pointed at whole: PolyWright packs it.
    let path = "made/tiles.png";
    std::fs::create_dir_all(f.workspace.path().join("made")).unwrap();
    std::fs::write(f.workspace.path().join(path), png_of(16, 16)).unwrap();
    let args = json!({"item": "tileset/meadow", "slot": "tiles", "path": path});
    assert_eq!(f.refused("propose_set_asset", args), "OutOfScope");
}

#[test]
fn check_made_refuses_what_the_run_did_not_make_and_a_part_it_cannot_hold_to() {
    use crate::made_desk::NOT_MADE;
    let f = hop();
    // A sha256 the run has no part of, as the service answered it.
    let sha = "ab".repeat(32);
    answered(&f, &sha, None, Some(&format!("{sha:?} is {NOT_MADE}")));
    let args = json!({"made": sha, "item": "level/one", "slot": "music"});
    let (refused, error) = f.call("check_made", args);
    assert!(error);
    assert_eq!(refused["error"]["code"], "AssetUnavailable");
    assert!(
        refused["error"]["message"]
            .as_str()
            .unwrap()
            .contains(NOT_MADE),
        "{refused}"
    );
    // A path is nothing a run made, and is refused without asking.
    let args = json!({"made": "../one.wav", "item": "level/one", "slot": "music"});
    assert_eq!(f.refused("check_made", args), "AssetUnavailable");
    // A part with no contract, a spec that isn't complete, a guessed key.
    let args = json!({"made": "one.wav", "item": "shot/opening", "slot": "frame"});
    assert_eq!(f.refused("check_made", args), "BindingUnresolvable");
    let args = json!({"made": "one.wav", "item": "tileset/bare", "slot": "tiles"});
    assert_eq!(f.refused("check_made", args), "SchemaViolation");
    let args = json!({"made": "one.wav", "item": "level/one", "slot": "music", "sha": "x"});
    assert_eq!(f.refused("check_made", args), "SchemaViolation");
    let args = json!({"made": "one.wav", "item": "Not An Item", "slot": "music"});
    assert_eq!(f.refused("check_made", args), "BindingUnresolvable");
    // Past the schema, the arguments are read whole; a store that can't be
    // read is said.
    let run = Run::open(&f.site).unwrap();
    let junk = check_made(&run, &json!({"junk": true}), std::time::Duration::ZERO);
    assert_eq!(junk.unwrap_err().code, ErrorCode::SchemaViolation);
    std::fs::create_dir_all(f.root().join(".polywright/kinds/bad.yaml")).unwrap();
    let args = json!({"made": "one.wav", "item": "level/one", "slot": "music"});
    assert_eq!(f.refused("check_made", args), "MutationNotPermitted");
}

/// The fixture with a deck kind keeping a set of three pictures (cover,
/// back, spine) and the deck `spring`, with a desk that proposes changes
/// to it.
fn deck() -> Fixture {
    let f = fixture();
    let items = FsItems::new(f.root());
    let text = "id: deck\nname: Deck\nparts:\n  - { name: cards, accepts: [\"image/*\"], many: true, contract: image@1, spec: { width: 8, height: 8, pieces: [{ name: cover }, { name: back }, { name: spine }] } }\n";
    let kind: KindDef = panel_spec::yaml::from_yaml(text).unwrap();
    items.save_kind(&kind).unwrap();
    let mut spring = ItemRecord::new(KindId::new("deck").unwrap(), ItemId("spring".to_owned()));
    // It holds a picture already, which pointing the part elsewhere drops.
    let old = panel_spec::path::ProjectPath::new("art/spring-old.png").unwrap();
    let registry = leviath_core::mime::MimeRegistry::builtin();
    let held = polywright_context::item::PartRef::detect("cards", old, vec![1], &registry);
    spring.parts.push(held);
    items.save_item(&spring).unwrap();
    f.desk(|desk| {
        desk.scope.mutate_items.insert("deck/spring".to_owned());
        desk.fed.insert("deck/spring".to_owned(), 1);
    });
    f
}

#[test]
fn a_proposal_pointing_a_set_s_part_at_one_picture_is_refused_by_the_one_check() {
    // Pointing the part at a file makes it the part's only file: a piece
    // the spec doesn't name is extra, and the pieces it leaves out are
    // missing, as the one check says them.
    let f = deck();
    for (name, said) in [
        ("spring-title.png", "another picture of \"title\""),
        ("spring-cover.png", "a picture of the piece \"back\""),
    ] {
        let path = format!("made/{name}");
        let full = f.workspace.path().join(&path);
        std::fs::create_dir_all(full.parent().unwrap()).unwrap();
        std::fs::write(full, crate::tests::wrong_files::png_of(8, 8)).unwrap();
        let args = json!({"item": "deck/spring", "slot": "cards", "path": path});
        let (refusal, error) = f.call("propose_set_asset", args);
        assert!(error, "{name}: {refusal}");
        assert_eq!(refusal["error"]["code"], "SchemaViolation", "{name}");
        let message = refusal["error"]["message"].as_str().unwrap();
        assert!(message.contains(said), "{name}: {message}");
        assert!(message.contains("/pieces/"), "{name}: {message}");
        assert!(f.staged().is_empty(), "{name} was staged");
    }
}
