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

use super::{check_made, check_part};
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

/// Play the service for the fixture's run: answer the request for `made`
/// with `bytes` as the file, or `error` as why there is none, when it is
/// asked.
fn answered(f: &Fixture, made: &str, bytes: Option<&[u8]>, error: Option<&str>) {
    let staged = polywright_context::stage::StagedRun::new(f.root(), &f.site.run);
    let dir = staged.dir().to_path_buf();
    crate::tests::support::serve_when_asked(
        dir,
        made,
        bytes.map(<[u8]>::to_vec),
        error.map(str::to_owned),
    );
}

#[test]
fn a_run_s_checks_say_a_spec_value_is_never_its_to_change_or_to_offer() {
    // Live run 9: the composer's question offered to change the spec,
    // which nothing in the app carries out.
    let specs = crate::context_mcp::tool_specs(crate::context_mcp::Access::Propose);
    for name in ["check_made", "check_part"] {
        let spec = specs.iter().find(|spec| spec["name"] == name).unwrap();
        let said = spec["description"].as_str().unwrap();
        assert!(
            said.ends_with(
                "`set_by` says who sets each spec value a problem is held to: the item's own \
                 field, or the kind. Neither is this run's to change on an item it did not \
                 make, so never offer changing one as an answer to a question: report the \
                 shortfall."
            ),
            "{name}: {said}"
        );
    }
}

#[test]
fn a_check_stage_measures_what_its_run_made_and_sees_what_landing_will_say() {
    // Live run 15's composer could only guess at its track's length: a
    // check stage sees stand-ins. check_made measures the made file and
    // holds it to the part's contract, with landing's own check.
    use crate::tests::wrong_files::{png_of, wav, wrong_files};
    let f = hop();
    answered(&f, "one.wav", Some(&wav(70.0)), None);
    let args = json!({"made": "one.wav", "item": "level/one", "slot": "music"});
    let (checked, error) = f.call("check_made", args);
    assert!(!error, "{checked}");
    assert_eq!(checked["contract"], "audio@1");
    assert_eq!(checked["mime"], "audio/wav");
    assert_eq!(checked["holds"], false);
    assert_eq!(checked["is"], "a 70.0 s sound, 1 channels at 8000 Hz");
    let errors: Vec<ContractError> = serde_json::from_value(checked["errors"].clone()).unwrap();
    assert_eq!(errors, [wrong_files()[1].error.clone()]);
    // Who sets the length is said, naming the item's field, and nothing of
    // how to change it: it is never the run's to change (live run 9's
    // composer offered to change the spec).
    assert_eq!(
        checked["set_by"],
        json!(["level/one's own field `seconds` sets its music's seconds."])
    );
    // A take a little off the length (within 10%) holds.
    answered(&f, "two.wav", Some(&wav(64.0)), None);
    let args = json!({"made": "two.wav", "item": "level/one", "slot": "music"});
    let (near, error) = f.call("check_made", args);
    assert!(!error, "{near}");
    assert_eq!(near["errors"], json!([]));
    assert_eq!(near["set_by"], json!([]));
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
    // Its part keeps no transparency, so it is measured as it lands,
    // without the channel its model drew it with.
    assert_eq!(checked["is"], "a 32x32 picture without an alpha channel");
    assert_eq!(checked["unmeasured"], Value::Null);
    // Only a picture is fitted: a sound is held as it was made.
    assert_eq!(near["fits"], Value::Null);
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
fn a_picture_made_at_another_size_is_held_as_landing_will_fit_it() {
    // Live, a storyboard picture of 1360x768 was refused three times over
    // for a 1280x720 part it would have landed in: the run's own check
    // held it at the size its model drew it, which landing scales away.
    use crate::tests::wrong_files::png_of;
    let f = hop();
    answered(&f, "frog.png", Some(&png_of(48, 48)), None);
    let args = json!({"made": "frog.png", "item": "portrait/frog", "slot": "picture"});
    let (checked, error) = f.call("check_made", args);
    assert!(!error, "{checked}");
    assert_eq!(checked["holds"], true, "{checked}");
    assert_eq!(checked["errors"], json!([]));
    assert_eq!(checked["mime"], "image/png");
    // What it is, is the fitted picture; what it was made as is said, with
    // why that is no finding.
    assert_eq!(checked["is"], "a 32x32 picture without an alpha channel");
    let fits = checked["fits"].as_str().unwrap();
    assert!(
        fits.starts_with(
            "It was made as a 48x48 picture with an alpha channel. PolyWright has fitted it to \
             its part's size, exactly as it does when the picture lands"
        ),
        "{fits}"
    );
    assert!(
        fits.ends_with("the size it was made at is not a finding and needs no retry."),
        "{fits}"
    );
}

#[test]
fn a_picture_that_cannot_be_fitted_does_not_hold_and_says_why() {
    // Landing would not keep it, so the check never says it holds: what
    // could not be fitted is said in `fits`, as landing says it.
    let f = hop();
    // A PNG cut off after its header: a picture by its type, and none
    // that can be read.
    let torn = &crate::tests::wrong_files::png_of(32, 32)[..24];
    answered(&f, "torn.png", Some(torn), None);
    let args = json!({"made": "torn.png", "item": "portrait/frog", "slot": "picture"});
    let (checked, error) = f.call("check_made", args);
    assert!(!error, "{checked}");
    assert_eq!(checked["mime"], "image/png");
    assert_eq!(checked["holds"], false, "{checked}");
    let fits = checked["fits"].as_str().unwrap();
    assert!(
        fits.starts_with("PolyWright couldn't make it image/png"),
        "{fits}"
    );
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

#[test]
fn a_map_the_run_laid_out_is_told_what_it_lacks_before_it_is_handed_back() {
    // A stage kind whose map says how full it is and where a start
    // stands: the run's own check says what landing would send back.
    let f = levels();
    let items = FsItems::new(f.root());
    let stage = "id: stage\nname: Stage\nparts:\n  - { name: map, accepts: [application/json], \
                 contract: tile_map@1, spec: { width: 4, height: 2, tileset: tileset, \
                 fill: dense, entities: [{ name: start, placed: above_tile }] } }\n\
                 refs:\n  - { name: tileset, kind: tileset }\n";
    let kind: KindDef = panel_spec::yaml::from_yaml(stage).unwrap();
    items.save_kind(&kind).unwrap();
    let mut one = ItemRecord::new(KindId::new("stage").unwrap(), ItemId("one".to_owned()));
    one.refs.push(ItemRef {
        name: "tileset".to_owned(),
        kind: KindId::new("tileset").unwrap(),
        id: ItemId("meadow".to_owned()),
    });
    items.save_item(&one).unwrap();
    let args = json!({"item": "stage/one", "slot": "map", "path": "stages/one-map.json"});
    wrote(
        &f,
        "stages/one-map.json",
        r#"{"width":4,"height":2,"tileset":"meadow","grid":[[null,null,null,null],["grass",null,null,null]],"entities":[{"kind":"start","x":2,"y":0}]}"#,
    );
    let (thin, error) = f.call("check_part", args.clone());
    assert!(!error, "{thin}");
    assert_eq!(thin["holds"], false);
    assert_eq!(thin["problem"], super::LACKS);
    let said: Vec<(&str, &str)> = thin["errors"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| {
            (
                e["pointer"].as_str().unwrap(),
                e["actual"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        said,
        [
            ("/grid", "1 of 8 cells hold a tile (13%)"),
            ("/entities/0", "the cell below x 2, y 0 is empty: it floats"),
        ]
    );
    // The item's own fields set how full it is and what is placed, and
    // the check says so.
    assert_eq!(
        thin["set_by"],
        json!(["stage/one's own fields `fill` and `entities` set its map's fill and entities."]),
        "{thin}"
    );
    // Built up under the start, it holds.
    wrote(
        &f,
        "stages/one-map.json",
        r#"{"width":4,"height":2,"tileset":"meadow","grid":[[null,null,null,null],["grass","grass","grass",null]],"entities":[{"kind":"start","x":2,"y":0}]}"#,
    );
    let (held, _) = f.call("check_part", args);
    assert_eq!(held["holds"], true, "{held}");
    assert_eq!(held["problem"], json!(null));
}

#[test]
fn a_data_file_the_run_wrote_is_held_to_its_part_s_contract_before_it_is_handed_back() {
    // A stage that writes a data part had no way to hold its file to the
    // part's contract, so "no parser was run on it" became a finding that
    // failed a map that held. check_part makes landing's own check.
    let f = levels();
    let args = json!({"item": "level/one", "slot": "map", "path": "levels/one-map.json"});
    wrote(
        &f,
        "levels/one-map.json",
        r#"{"width":3,"height":1,"tileset":"meadow","grid":[["grass",null,null]],"entities":[]}"#,
    );
    let (held, error) = f.call("check_part", args.clone());
    assert!(!error, "{held}");
    assert_eq!(held["holds"], true);
    assert_eq!(held["contract"], "tile_map@1");
    assert_eq!(held["mime"], "application/json");
    assert_eq!(held["path"], "levels/one-map.json");
    assert!(held["is"].is_string(), "{held}");
    assert_eq!(held["errors"], json!([]));
    // One that breaks it: each problem, where and how to fix it, and
    // nothing staged, since checking proposes nothing.
    wrote(
        &f,
        "levels/one-map.json",
        r#"{"width":3,"height":1,"tileset":"meadow","grid":[["grass","lava"]],"entities":[]}"#,
    );
    let (broken, error) = f.call("check_part", args);
    assert!(!error, "{broken}");
    assert_eq!(broken["holds"], false);
    let errors = broken["errors"].as_array().unwrap();
    assert!(errors.len() >= 2, "{broken}");
    let lava = errors.iter().find(|each| each["actual"] == "\"lava\"");
    let lava = lava.unwrap_or_else(|| panic!("no problem for the lava cell: {broken}"));
    assert_eq!(lava["pointer"], "/grid/0/1");
    assert!(lava["fix"].as_str().unwrap().contains("null"), "{lava}");
    let short = errors.iter().find(|each| each["pointer"] == "/grid/0");
    assert_eq!(short.unwrap()["expected"], "3 cells", "{broken}");
    // No spec value is the reason for either: no one is said to set one.
    assert_eq!(broken["set_by"], json!([]));
    assert!(f.staged().is_empty());
    // A map of another size: the item's own fields set its size, and the
    // check says so, naming them and the item.
    wrote(
        &f,
        "levels/one-map.json",
        r#"{"width":4,"height":1,"tileset":"meadow","grid":[["grass",null,null,null]],"entities":[]}"#,
    );
    let wide = json!({"item": "level/one", "slot": "map", "path": "levels/one-map.json"});
    let (wide, _) = f.call("check_part", wide);
    assert_eq!(
        wide["set_by"],
        json!(["level/one's own fields `width` and `height` set its map's width and height."]),
        "{wide}"
    );
    let said = wide["set_by"][0].as_str().unwrap();
    assert!(
        !said.contains("save") && !said.contains("made again"),
        "{said}"
    );
    // Not a JSON file at all: one problem, with its fix.
    wrote(&f, "levels/torn.json", "{\"width\": 3,");
    let torn = json!({"item": "level/one", "slot": "map", "path": "levels/torn.json"});
    let (torn, _) = f.call("check_part", torn);
    assert_eq!(torn["holds"], false, "{torn}");
}

#[test]
fn check_part_reads_only_inside_the_run_s_copy_and_only_a_part_with_a_contract() {
    let f = levels();
    let check = |path: &str| json!({"item": "level/one", "slot": "map", "path": path});
    // A path that leaves the copy is refused in words.
    for outside in ["../secret.json", "/etc/hosts", "levels/../../secret.json"] {
        let (refusal, error) = f.call("check_part", check(outside));
        assert!(error, "{outside}: {refusal}");
        assert_eq!(refusal["error"]["code"], "OutOfScope", "{outside}");
        let message = refusal["error"]["message"].as_str().unwrap();
        assert!(message.contains("outside this run's copy"), "{message}");
    }
    #[cfg(unix)]
    {
        let away = tempfile::tempdir().unwrap();
        std::fs::write(away.path().join("secret.json"), "{}").unwrap();
        std::os::unix::fs::symlink(away.path(), f.workspace.path().join("away")).unwrap();
        let refused = f.refused("check_part", check("away/secret.json"));
        assert_eq!(refused, "OutOfScope");
    }
    // No such file, a folder, a copy that is gone and a run with none.
    wrote(&f, "levels/keep", "");
    for missing in ["levels/none.json", "levels"] {
        assert_eq!(f.refused("check_part", check(missing)), "AssetUnavailable");
    }
    f.desk(|desk| desk.workspace = Some(f.root().join("gone")));
    assert_eq!(
        f.refused("check_part", check("levels/keep")),
        "AssetUnavailable"
    );
    f.desk(|desk| desk.workspace = None);
    assert_eq!(
        f.refused("check_part", check("levels/keep")),
        "AssetUnavailable"
    );
    // A part that names no contract, or whose spec isn't complete, has
    // nothing to hold the file to.
    let frame = json!({"item": "shot/opening", "slot": "frame", "path": "levels/keep"});
    assert_eq!(f.refused("check_part", frame), "BindingUnresolvable");
    let bare = json!({"item": "tileset/bare", "slot": "tiles", "path": "levels/keep"});
    assert_eq!(f.refused("check_part", bare), "SchemaViolation");
    // Its arguments are held to its schema.
    let typo = json!({"item": "level/one", "slot": "map", "pth": "levels/keep"});
    assert_eq!(f.refused("check_part", typo), "SchemaViolation");
}

#[test]
fn check_part_is_refused_when_the_item_or_the_kinds_cannot_be_read() {
    let f = levels();
    // Arguments the tool's schema would refuse are refused by the tool too.
    let run = Run::open(&f.site).unwrap();
    let junk = check_part(&run, &json!({"junk": true})).unwrap_err();
    assert_eq!(junk.code, ErrorCode::SchemaViolation);
    let dir = f.root().join(".polywright");
    std::fs::remove_file(dir.join("items/level/one.yaml")).unwrap();
    std::fs::create_dir_all(dir.join("items/level/one.yaml")).unwrap();
    let args = json!({"item": "level/one", "slot": "map", "path": "levels/one-map.json"});
    assert_eq!(f.refused("check_part", args), "MutationNotPermitted");
    std::fs::remove_dir_all(dir.join("items/level/one.yaml")).unwrap();
    std::fs::create_dir_all(dir.join("kinds/bad.yaml")).unwrap();
    let args = json!({"item": "level/two", "slot": "map", "path": "levels/one-map.json"});
    assert_eq!(f.refused("check_part", args), "MutationNotPermitted");
}

/// What `check_part` says of `path` as `item`'s `slot`, and what a
/// proposal pointing the part at it is refused with (its message).
fn checked_and_proposed(f: &Fixture, item: &str, slot: &str, path: &str) -> (Value, String) {
    let args = json!({"item": item, "slot": slot, "path": path});
    let (checked, error) = f.call("check_part", args.clone());
    assert!(!error, "{checked}");
    let (refusal, error) = f.call("propose_set_asset", args);
    assert!(error, "{refusal}");
    let message = refusal["error"]["message"].as_str().unwrap().to_owned();
    (checked, message)
}

#[test]
fn check_part_refuses_what_a_proposal_refuses_with_the_same_words() {
    // check_part said `holds: true` of a file the next step refused: it
    // made the contract check alone, not the whole one a proposal and
    // landing make.
    let png = crate::tests::wrong_files::png_of(8, 8);
    // A whole sheet for a tile sheet's part.
    let f = levels();
    f.desk(|desk| {
        desk.scope.mutate_items.insert("tileset/meadow".to_owned());
        desk.fed.insert("tileset/meadow".to_owned(), 1);
    });
    let full = f.workspace.path().join("art/meadow.png");
    std::fs::create_dir_all(full.parent().unwrap()).unwrap();
    std::fs::write(&full, &png).unwrap();
    let (checked, said) = checked_and_proposed(&f, "tileset/meadow", "tiles", "art/meadow.png");
    assert_eq!(checked["holds"], false, "{checked}");
    assert_eq!(checked["problem"], said.as_str());
    assert!(said.contains("is a tile sheet"), "{said}");
    assert_eq!(checked["errors"], json!([]));
    // One picture for a part that keeps a set of them.
    let f = deck();
    let full = f.workspace.path().join("made/spring-cover.png");
    std::fs::create_dir_all(full.parent().unwrap()).unwrap();
    std::fs::write(&full, &png).unwrap();
    let (checked, said) = checked_and_proposed(&f, "deck/spring", "cards", "made/spring-cover.png");
    assert_eq!(checked["holds"], false, "{checked}");
    assert!(
        said.starts_with(checked["problem"].as_str().unwrap()),
        "{said}"
    );
    let first = &checked["errors"][0];
    assert!(said.contains(first["expected"].as_str().unwrap()), "{said}");
    assert!(
        first["pointer"].as_str().unwrap().contains("/pieces/"),
        "{checked}"
    );
}

#[test]
fn a_sprite_index_is_held_inside_the_sheet_it_names_as_landing_holds_it() {
    let f = hop();
    let frames: Vec<Value> = (0..6).map(|n| json!({"x": n * 16, "y": 0})).collect();
    let index = json!({
        "frame_size": "16x16", "fps": 8, "sheet": "hop.png",
        "states": [{"name": "hop", "frames": frames}],
    });
    let sheet = crate::tests::wrong_files::png_of(32, 16);
    wrote(&f, "art/frog/hop.json", &index.to_string());
    std::fs::write(f.workspace.path().join("art/frog/hop.png"), &sheet).unwrap();
    let args = json!({"item": "creature/frog", "slot": "sprite", "path": "art/frog/hop.json"});
    let (checked, error) = f.call("check_part", args);
    assert!(!error, "{checked}");
    assert_eq!(checked["holds"], false, "{checked}");
    // The same problems landing finds, given the sheet's measured size.
    let catalog =
        polywright_context::kind::KindCatalog::with_project(crate::tests::wrong_files::hop_kinds())
            .0;
    let frog = crate::tests::wrong_files::hop_items()[2].clone();
    let bytes = index.to_string().into_bytes();
    let landing = polywright_core::kind::contracts::files::check_file(
        &catalog,
        &frog,
        "sprite",
        (&bytes, "application/json"),
        Some((32, 16)),
        &polywright_core::kind::contracts::files::unlinked,
    );
    let Some(Err(landing)) = landing else {
        panic!("landing holds it")
    };
    let errors: Vec<ContractError> = serde_json::from_value(checked["errors"].clone()).unwrap();
    assert_eq!(errors, landing);
    assert_eq!(errors[0].expected, "a 16x16 frame inside the 32x16 sheet");
    // With no sheet beside it to measure, at the project's top, or a
    // "sheet" that is no picture, or no sheet named, the frames are not
    // placed, and the index holds.
    let mut unnamed = index.clone();
    unnamed.as_object_mut().unwrap().remove("sheet");
    for (path, doc) in [("hop.json", index.clone()), ("art/frog/hop.json", unnamed)] {
        wrote(&f, path, &doc.to_string());
        let args = json!({"item": "creature/frog", "slot": "sprite", "path": path});
        let (checked, _) = f.call("check_part", args);
        assert_eq!(checked["holds"], true, "{path}: {checked}");
    }
    std::fs::write(f.workspace.path().join("art/frog/hop.png"), "{}").unwrap();
    wrote(&f, "art/frog/hop.json", &index.to_string());
    let args = json!({"item": "creature/frog", "slot": "sprite", "path": "art/frog/hop.json"});
    let (checked, _) = f.call("check_part", args);
    assert_eq!(checked["holds"], true, "{checked}");
}

#[test]
fn a_file_is_held_to_the_item_as_the_run_s_proposals_leave_it() {
    // The run made a new level two of its own size: its map is held to
    // the size its proposals give, as landing holds it once they are
    // applied, not to the store's. Level one, which it was given, keeps
    // the size it was asked at (issue #331): a narrower one is refused.
    let f = levels();
    f.desk(|desk| {
        desk.scope.mutate_items.insert("level/one".to_owned());
        desk.scope.create_kinds.insert("level".to_owned());
    });
    let narrow =
        r#"{"width":2,"height":1,"tileset":"meadow","grid":[["grass",null]],"entities":[]}"#;
    wrote(&f, "levels/narrow.json", narrow);
    let check = |item: &str| {
        let args = json!({"item": item, "slot": "map", "path": "levels/narrow.json"});
        f.call("check_part", args).0
    };
    assert_eq!(check("level/one")["holds"], false);
    assert_eq!(check("level/two")["holds"], false);
    let set = json!({"item": "level/one", "path": "/width", "value": 2});
    let (refused, error) = f.call("propose_set_field", set);
    assert!(error, "{refused}");
    assert_eq!(refused["error"]["code"], "OutOfScope");
    assert_eq!(
        refused["error"]["message"],
        "`width` sets what level/one's map part is held to (its width, 3): that is the asker's \
         to change, not this run's. Make the map at width 3, as the item has it, or say in \
         your result that it can't be made so and what can."
    );
    // Its tile set, which the map is read through, is held the same way.
    let set = json!({"from": "level/one", "link": "tileset", "to": "tileset/meadow"});
    let (refused, error) = f.call("propose_unlink", set);
    assert!(error, "{refused}");
    assert_eq!(refused["error"]["actual"], "`tileset` unlinked");
    // Its own level two, staged and not placed, it may still resize.
    let made = json!({"kind": "level", "id": "two", "fields": {"width": 4}});
    let (staged, error) = f.call("propose_create", made);
    assert!(!error, "{staged}");
    let set = json!({"item": "level/two", "path": "/width", "value": 2});
    let (staged, error) = f.call("propose_set_field", set);
    assert!(!error, "{staged}");
    let two = check("level/two");
    assert_eq!(two["holds"], true, "{two}");
    assert_eq!(two["spec"]["width"], 2);
    let one = check("level/one");
    assert_eq!(one["holds"], false, "{one}");
    assert_eq!(one["spec"]["width"], 3);
    // Nothing was placed: the store still has level one as it was.
    let run = Run::open(&f.site).unwrap();
    let one = polywright_context::item::ItemKey::parse("level/one").unwrap();
    let stored = run.store.backend().load_item(&one).unwrap().unwrap();
    assert_eq!(stored.fields.get("width"), None);
    // Proposals that can't be read are said, never taken for none.
    let proposals = run
        .staged
        .dir()
        .join(polywright_context::stage::PROPOSALS_FILE);
    std::fs::remove_file(&proposals).unwrap();
    std::fs::create_dir_all(&proposals).unwrap();
    let args = json!({"item": "level/one", "slot": "map", "path": "levels/narrow.json"});
    assert_eq!(f.refused("check_part", args), "MutationNotPermitted");
}

#[test]
fn a_held_proposal_is_still_refused_for_what_its_part_is_held_to() {
    // The run was fed level one at a version it no longer is: its change
    // would be held, which must never hide a refusal it would meet once
    // settled (issue #331).
    let f = levels();
    f.desk(|desk| {
        desk.scope.mutate_items.insert("level/one".to_owned());
        desk.fed.insert("level/one".to_owned(), 0);
    });
    let set = json!({"item": "level/one", "path": "/width", "value": 2});
    let (refused, error) = f.call("propose_set_field", set);
    assert!(error, "{refused}");
    assert_eq!(refused["error"]["code"], "OutOfScope");
    // A held change it may make is staged, with a warning.
    let set = json!({"item": "level/one", "path": "/height", "value": 1});
    let (staged, error) = f.call("propose_set_field", set);
    assert!(!error, "{staged}");
    let warning = staged["warning"].as_str().unwrap_or_default();
    assert!(warning.contains("changed since you read it"), "{staged}");
}
