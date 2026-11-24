use serde_json::json;

use super::*;
use crate::kind::{AnimationStorage, ItemFilter, KindCatalog, KindId, RefDef};

fn slot(name: &str, accepts: &str, contract: Contract, spec: Value) -> PartSlot {
    PartSlot {
        name: name.to_owned(),
        accepts: vec![accepts.to_owned()],
        many: false,
        description: String::new(),
        purpose: None,
        contract: Some(ContractRef::current(contract)),
        spec: spec.as_object().cloned().unwrap_or_default(),
    }
}

fn tileset() -> KindDef {
    KindDef {
        parts: vec![slot(
            "tiles",
            "image/*",
            Contract::TileSheet,
            json!({"tile_size": 16}),
        )],
        ..KindDef::new(KindId::new("tileset").unwrap(), "Tile set")
    }
}

fn level(link: &str) -> KindDef {
    KindDef {
        parts: vec![slot(
            "tilemap",
            "application/json",
            Contract::TileMap,
            json!({"width": 40, "height": 12, "tileset": link, "entities": [{"name": "start"}]}),
        )],
        refs: vec![RefDef {
            name: "tileset".to_owned(),
            kind: Some(KindId::new("tileset").unwrap()),
            many: false,
            description: String::new(),
            filter: ItemFilter::default(),
        }],
        ..KindDef::new(KindId::new("level").unwrap(), "Level")
    }
}

#[test]
fn an_items_spec_fields_are_its_kind_fields_typed_by_the_contract() {
    let (catalog, problems) = KindCatalog::with_project(vec![tileset(), level("tileset")]);
    assert_eq!(problems, vec![]);
    let set = catalog.get("tileset").unwrap();
    let properties = &set.fields.as_ref().unwrap()["properties"];
    assert_eq!(properties["tile_size"]["default"], 16);
    assert_eq!(properties["tiles"]["type"], "array");
    let map = catalog.get("level").unwrap();
    let properties = &map.fields.as_ref().unwrap()["properties"];
    assert_eq!(properties["width"]["default"], 40);
    assert!(
        properties.get("tileset").is_none(),
        "the link is the kind's alone"
    );
    let bad = json!({"tile_size": "big"});
    assert!(!catalog.field_errors("tileset", &bad).is_empty());
}

#[test]
fn a_declared_field_is_kept_as_the_kind_wrote_it() {
    let mut set = tileset();
    set.fields = Some(
        json!({"type": "object", "properties": {"tile_size": {"type": "integer", "title": "Tile size"}}}),
    );
    let with = with_spec_fields(set);
    let properties = &with.fields.unwrap()["properties"];
    assert_eq!(properties["tile_size"]["title"], "Tile size");
    let mut bare = tileset();
    bare.fields = Some(json!({"type": "object"}));
    assert!(with_spec_fields(bare).fields.unwrap()["properties"]["tiles"].is_object());
    let plain = KindDef::new(KindId::new("note").unwrap(), "Note");
    assert_eq!(with_spec_fields(plain.clone()), plain);
}

#[test]
fn two_slots_sharing_a_parameter_each_have_their_own_field() {
    let mut card = KindDef::new(KindId::new("card").unwrap(), "Card");
    card.parts = vec![
        slot(
            "icon",
            "image/*",
            Contract::Image,
            json!({"width": 32, "height": 32}),
        ),
        slot(
            "banner",
            "image/*",
            Contract::Image,
            json!({"width": 640, "height": 160}),
        ),
    ];
    assert_eq!(spec_field(&card, "icon", "width"), "icon_width");
    let card = with_spec_fields(card);
    let properties = &card.fields.as_ref().unwrap()["properties"];
    assert_eq!(properties["banner_width"]["default"], 640);
    let fields = json!({"banner_width": 320}).as_object().cloned().unwrap();
    let spec = part_spec(&card, &card.parts[1], &fields).unwrap().unwrap();
    assert_eq!(spec.picture_rules().unwrap().size(), (320, 160));
}

#[test]
fn a_part_spec_is_the_kinds_values_under_the_items() {
    let set = tileset();
    let fields = json!({"tiles": [{"name": "grass", "shape": "fill"}, {"name": "leaf", "shape": "subject"}]});
    let fields = fields.as_object().cloned().unwrap();
    let spec = part_spec(&set, &set.parts[0], &fields).unwrap().unwrap();
    let sheet = spec.sheet().unwrap();
    assert_eq!(sheet.size(), (32, 16));
    assert!(spec.map().is_none() && spec.sprite().is_none() && spec.animation().is_none());
    let rules = spec.picture_rules().unwrap();
    assert_eq!(rules.size(), (16, 16));
    assert!(rules.alpha);
    // An item that names no tiles can't have its sheet made or read.
    let errors = part_spec(&set, &set.parts[0], &Map::new())
        .unwrap()
        .unwrap_err();
    assert_eq!(errors[0].pointer, "/tiles");
    let mut loose = set.clone();
    loose.parts[0].contract = None;
    assert!(part_spec(&loose, &loose.parts[0], &Map::new()).is_none());
}

#[test]
fn a_sprite_and_a_map_resolve_to_their_own_specs() {
    let mut hero = KindDef::new(KindId::new("hero").unwrap(), "Hero");
    hero.parts = vec![slot(
        "sprite",
        "image/*",
        Contract::SpriteAnimation,
        json!({"frame_size": "32x32", "states": [{"name": "idle", "frames": 4}, {"name": "walk", "frames": 6}]}),
    )];
    let own = json!({"states": [{"name": "idle", "frames": 2}]})
        .as_object()
        .cloned()
        .unwrap();
    let spec = part_spec(&hero, &hero.parts[0], &own).unwrap().unwrap();
    let animation = spec.animation().unwrap();
    assert_eq!(animation.states.len(), 1);
    assert_eq!(animation.storage, AnimationStorage::Sheet);
    assert_eq!(hero.parts[0].animation().unwrap().states.len(), 2);
    assert_eq!(hero.parts[0].image().unwrap().size(), (32, 32));
    let frames = slot(
        "sprite",
        "image/*",
        Contract::SpriteAnimation,
        json!({"frame_size": "8x8", "storage": "frames", "states": [{"name": "a", "frames": 1}]}),
    );
    assert_eq!(
        frames.animation().unwrap().storage,
        AnimationStorage::Frames
    );
    let map = level("tileset");
    let spec = part_spec(&map, &map.parts[0], &Map::new())
        .unwrap()
        .unwrap();
    assert_eq!(spec.map().unwrap().width, 40);
    assert!(spec.picture_rules().is_none());
    assert!(map.parts[0].image().is_none() && map.parts[0].animation().is_none());
    let none = PartSlot {
        contract: None,
        ..map.parts[0].clone()
    };
    assert!(none.image().is_none());
    let broken = slot("pic", "image/*", Contract::Image, json!({"width": "x"}));
    assert!(broken.image().is_none());
    // A spec the design check refuses (a parameter the contract doesn't
    // take) is never read: a sprite that would read as one unchecked has
    // no animation and no rules.
    let refused = json!({"frame_size": "32x32", "states": [{"name": "idle", "frames": 4}],
                         "budget": "cheap"});
    let refused = slot("pic", "image/*", Contract::SpriteAnimation, refused);
    assert!(!slot_errors(&refused).is_empty());
    assert!(refused.animation().is_none() && refused.image().is_none());
    // A sheet or a sprite whose spec gives no size has no rules.
    for (contract, spec) in [
        (Contract::TileSheet, json!({"tile_size": "big"})),
        (Contract::TileSheet, json!({"tile_size": 5_000_000_000_u64})),
        (
            Contract::SpriteAnimation,
            json!({"frame_size": "big", "states": []}),
        ),
        (Contract::SpriteAnimation, json!({"states": []})),
    ] {
        let no_size = slot("pic", "image/*", contract, spec);
        assert!(no_size.image().is_none(), "{contract:?}");
    }
}

#[test]
fn the_design_check_refuses_a_part_with_no_contract() {
    let mut set = tileset();
    set.parts[0].contract = None;
    let errors = design_errors(&set, &|_| None, &no_ceiling);
    assert_eq!(errors[0].pointer, "/parts/0/contract");
    assert!(errors[0].fix.contains("tile_sheet"));
    // The catalog still reads such a kind, as an uncontracted part.
    let (_, problems) = KindCatalog::with_project(vec![set]);
    assert_eq!(problems, vec![]);
}

#[test]
fn the_design_check_refuses_types_and_specs_the_contract_does_not_take() {
    let mut set = tileset();
    set.parts[0].accepts = vec!["audio/*".to_owned()];
    set.parts[0].spec = Map::new();
    let errors = design_errors(&set, &|_| None, &no_ceiling);
    let at: Vec<&str> = errors.iter().map(|e| e.pointer.as_str()).collect();
    assert_eq!(at, vec!["/parts/0/accepts/0", "/parts/0/spec/tile_size"]);
    assert!(errors[0].fix.contains("image/*"));
}

#[test]
fn a_maps_tile_set_must_be_a_one_item_link_to_a_tile_sheet() {
    let sets = |id: &str| (id == "tileset").then(tileset);
    assert!(design_errors(&level("tileset"), &sets, &no_ceiling).is_empty());
    let errors = design_errors(&level("tiles"), &sets, &no_ceiling);
    assert_eq!(errors[0].pointer, "/parts/0/spec/tileset");
    assert!(errors[0].fix.contains("add a ref"));
    let errors = design_errors(&level("tileset"), &|_| None, &no_ceiling);
    assert!(errors[0].actual.contains("a ref to tileset"));
    let mut any = level("tileset");
    any.refs[0].kind = None;
    assert!(
        design_errors(&any, &sets, &no_ceiling)[0]
            .actual
            .contains("any kind")
    );
    let mut plain = tileset();
    plain.parts[0] = slot(
        "tiles",
        "image/*",
        Contract::Image,
        json!({"width": 8, "height": 8}),
    );
    let (_, problems) = KindCatalog::with_project(vec![plain, level("tileset")]);
    assert!(problems[0].message.contains("tile map"), "{problems:?}");
    let (catalog, problems) = KindCatalog::with_project(vec![tileset(), level("tileset")]);
    assert_eq!(problems, vec![]);
    let fields = Map::new();
    assert!(
        catalog
            .part_spec("level", "tilemap", &fields)
            .unwrap()
            .is_ok()
    );
    assert!(catalog.part_spec("level", "music", &fields).is_none());
    assert!(catalog.part_spec("nope", "tilemap", &fields).is_none());
}

#[test]
fn spec_fields_pass_over_what_names_no_contract_or_no_parameter() {
    let mut set = tileset();
    let mut loose = slot("notes", "text/*", Contract::Text, json!({}));
    loose.contract = None;
    set.parts.push(loose);
    assert_eq!(spec_field(&set, "tiles", "tile_size"), "tile_size");
    // A kind value no parameter of the contract takes adds no field.
    set.parts[0].spec.insert("colour".to_owned(), json!("red"));
    let with = with_spec_fields(set.clone());
    assert!(with.fields.unwrap()["properties"].get("colour").is_none());
    // Fields whose properties are no object take none.
    set.fields = Some(json!({"type": "object", "properties": 3}));
    assert_eq!(with_spec_fields(set).fields.unwrap()["properties"], 3);
}

/// A track kind whose music part asks for `seconds` of audio.
fn track(seconds: f64) -> KindDef {
    let mut track = tileset();
    track.id = KindId::new("track").unwrap();
    track.parts[0] = slot(
        "music",
        "audio/*",
        Contract::Audio,
        json!({"seconds": seconds}),
    );
    track
}

#[test]
fn a_length_past_what_joined_segments_make_is_refused_at_design() {
    // Live run 16: the model designer asked for 60 s of music, and the one
    // music model connected was seen to make 30.8 s a request. Its agent
    // makes it in two segments and joins them, so the kind holds; a length
    // past ten such segments is refused, with the limit and the ways out.
    let known = |_: &KindDef, _: &PartSlot| Some(30.8);
    assert!(design_errors(&track(60.0), &|_| None, &known).is_empty());
    assert!(design_errors(&track(308.0), &|_| None, &known).is_empty());
    let errors = design_errors(&track(400.0), &|_| None, &known);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert_eq!(errors[0].pointer, "/parts/0/spec/seconds");
    assert_eq!(errors[0].actual, "400 s");
    assert!(
        errors[0]
            .expected
            .contains("a sound of at most 308 s: 10 segments joined, each the 30.8 s"),
        "{}",
        errors[0]
    );
    assert!(
        errors[0].fix.contains("lower seconds to 308 or less"),
        "{}",
        errors[0]
    );
    assert!(
        errors[0]
            .fix
            .contains("or connect a model that makes a longer sound")
    );
    // A part asking no length has nothing to refuse, and with nothing
    // known to be short, any length passes.
    let mut open = track(1.0);
    open.parts[0].spec.remove("seconds");
    assert!(design_errors(&open, &|_| None, &known).is_empty());
    assert!(design_errors(&track(600.0), &|_| None, &no_ceiling).is_empty());
    let clip = over_segments(Contract::Video, 120.0, 8.0);
    assert!(
        clip.expected.starts_with("a clip of at most 80 s"),
        "{clip}"
    );
    assert!(exceeds(9.0, 8.0) && !exceeds(8.5, 8.0));
}

#[test]
fn a_length_past_one_request_says_how_to_make_it_in_segments() {
    let sound = over_limit(Contract::Audio, 60.0, 30.8);
    assert_eq!(sound.pointer, "/seconds");
    assert_eq!(sound.actual, "60 s");
    assert!(
        sound.expected.starts_with("a sound of at most 30.8 s"),
        "{sound}"
    );
    assert!(
        sound
            .fix
            .starts_with("make it in 2 segments of at most 30.8 s and join them"),
        "{sound}"
    );
    assert!(sound.fix.contains("items__media_join"), "{sound}");
    assert!(
        sound.fix.contains("lower seconds to 30.8 or less"),
        "{sound}"
    );
    let clip = over_limit(Contract::Video, 20.0, 8.0);
    assert!(clip.fix.contains("3 segments of at most 8 s"), "{clip}");
    assert!(clip.fix.ends_with("a clip that long"), "{clip}");
    assert_eq!(segments_for(30.0, 30.0), 1);
    assert_eq!(segments_for(0.0, 30.0), 1);
    assert_eq!(segments_for(61.0, 30.0), 3);
    assert_eq!(segments_for(10.0, 0.0), u32::MAX);
}

#[test]
fn a_length_under_the_least_a_model_makes_is_out_of_its_reach() {
    // 45 s admits up to 49.5 s: a model that makes at least 54.9 s makes
    // more, one that makes at least 49 s may well land.
    assert!(falls_below(45.0, 54.9));
    assert!(!falls_below(45.0, 49.0));
    assert!(!falls_below(60.0, 54.9));
}

/// The fix's first answer when segments help: what [`over_limit`] says
/// of making 45 s from segments of at most 30.8 s.
const SEGMENTS: &str = "make it in 2 segments of at most 30.8 s and join them: the agent that \
    makes it needs a stage that makes the segments one after another, each told how the last one \
    ended, and a join stage that calls items__media_join with them and names this part";

#[test]
fn a_length_between_what_the_models_make_offers_segments_and_the_lengths_they_make() {
    let sound = between_models(Contract::Audio, 45.0, (30.8, 55.0));
    assert_eq!(
        sound.to_string(),
        format!(
            "at /seconds: expected a sound of at most 30.8 s or of at least 55 s: no model \
             connected that makes it makes a length between, found 45 s. {SEGMENTS}; or change \
             seconds to 30.8 or less or to 55 or more, or connect a model that makes a sound \
             that long"
        )
    );
    assert_eq!(sound.params, vec!["seconds".to_owned()]);
    // The same segments as the ceiling's own refusal offers.
    let ceiling = over_limit(Contract::Audio, 45.0, 30.8);
    assert!(ceiling.fix.starts_with(SEGMENTS), "{ceiling}");
    let clip = between_models(Contract::Video, 12.0, (8.0, 20.0));
    assert!(clip.fix.ends_with("a clip that long"), "{clip}");
}

#[test]
fn a_length_under_what_every_model_makes_offers_the_least_and_no_segments() {
    let sound = under_least(Contract::Audio, 20.0, 54.9);
    assert_eq!(
        sound.to_string(),
        "at /seconds: expected a sound of at least 54.9 s: no model connected that makes it \
         makes a shorter one, found 20 s. raise seconds to 54.9 or more, or connect a model that \
         makes a shorter sound"
    );
    assert_eq!(sound.params, vec!["seconds".to_owned()]);
    let clip = under_least(Contract::Video, 2.0, 8.0);
    assert!(clip.fix.ends_with("a shorter clip"), "{clip}");
}

#[test]
fn every_kind_s_design_problems_are_said_after_its_name() {
    let mut set = tileset();
    set.parts[0].contract = None;
    let lines = design_lines(&[set, level("tileset")], &no_ceiling);
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert!(lines[0].starts_with("The kind \"tileset\" at /parts/0/contract"));
    assert!(lines[1].starts_with("The kind \"level\" at /parts/0/spec/tileset"));
    assert!(design_lines(&[tileset(), level("tileset")], &no_ceiling).is_empty());
}

#[test]
fn a_sheet_or_an_animation_is_read_only_from_a_part_that_holds_to_it() {
    let (catalog, _) = KindCatalog::with_project(vec![tileset(), level("tileset")]);
    let fields = json!({"tiles": [{"name": "grass", "shape": "fill"}]});
    let fields = fields.as_object().cloned().unwrap();
    let (sheet, rules) = catalog.sheet_spec("tileset", "tiles", &fields).unwrap();
    assert_eq!(sheet.size(), (16, 16));
    assert_eq!(rules.unwrap().size(), (16, 16));
    // Not complete, another contract, or no such part: each says why.
    let empty = Map::new();
    assert_eq!(
        catalog.sheet_spec("tileset", "tiles", &empty).unwrap_err()[0].pointer,
        "/tiles"
    );
    let wrong = catalog.sheet_spec("level", "tilemap", &empty).unwrap_err();
    assert_eq!(wrong[0].expected, "a part that holds to tile_sheet@1");
    assert!(catalog.sheet_spec("level", "nope", &empty).is_err());
    let not_sprite = catalog
        .animation_spec("tileset", "tiles", &fields)
        .unwrap_err();
    assert!(not_sprite[0].expected.contains("sprite_animation@1"));
    let mut hero = KindDef::new(KindId::new("hero").unwrap(), "Hero");
    hero.parts = vec![slot(
        "sprite",
        "image/*",
        Contract::SpriteAnimation,
        json!({"frame_size": "8x8", "states": [{"name": "idle", "frames": 2}]}),
    )];
    let (catalog, _) = KindCatalog::with_project(vec![hero]);
    let (animation, rules) = catalog.animation_spec("hero", "sprite", &empty).unwrap();
    assert_eq!(animation.states[0].name, "idle");
    assert!(catalog.animation_spec("hero", "nope", &empty).is_err());
    assert!(rules.unwrap().alpha);
}

fn cards(many: bool, spec: Value) -> KindDef {
    let mut cards = slot("cards", "image/*", Contract::Image, spec);
    cards.many = many;
    KindDef {
        parts: vec![cards],
        ..KindDef::new(KindId::new("deck").unwrap(), "Deck")
    }
}

#[test]
fn the_design_check_holds_a_picture_slot_s_pieces_to_whether_it_keeps_many() {
    let size = json!({"width": 8, "height": 8});
    let pieces = json!({"width": 8, "height": 8, "pieces": [{"name": "cover", "look": "red"}]});
    // A set names its pieces; a single picture has none.
    let set = design_errors(&cards(true, pieces.clone()), &|_| None, &no_ceiling);
    assert_eq!(set, vec![]);
    let one = design_errors(&cards(false, size.clone()), &|_| None, &no_ceiling);
    assert_eq!(one, vec![]);
    let bare = design_errors(&cards(true, size), &|_| None, &no_ceiling);
    assert_eq!(bare.len(), 1);
    assert_eq!(bare[0].pointer, "/parts/0/spec/pieces");
    assert_eq!(bare[0].actual, "nothing");
    assert!(bare[0].fix.contains("{name, look}"));
    let single = design_errors(&cards(false, pieces), &|_| None, &no_ceiling);
    assert_eq!(single.len(), 1);
    assert_eq!(single[0].pointer, "/parts/0/spec/pieces");
    assert!(single[0].fix.contains("many: true"));
    // A null stands for none; pieces matter to a picture only.
    let null = json!({"width": 8, "height": 8, "pieces": null});
    assert!(!design_errors(&cards(true, null), &|_| None, &no_ceiling).is_empty());
    let mut sheet = tileset();
    sheet.parts[0].many = true;
    assert_eq!(design_errors(&sheet, &|_| None, &no_ceiling), vec![]);
    // The lines name the kind.
    let deck = cards(true, json!({"width": 8, "height": 8}));
    let lines = design_lines(&[deck], &no_ceiling);
    assert!(
        lines[0].starts_with("The kind \"deck\" at /parts/0/spec/pieces"),
        "{lines:?}"
    );
}

#[test]
fn an_item_may_give_its_own_pieces_over_the_kind_s() {
    let kind = cards(
        true,
        json!({"width": 8, "height": 8, "pieces": [{"name": "cover"}]}),
    );
    let (catalog, problems) = KindCatalog::with_project(vec![kind]);
    assert_eq!(problems, vec![]);
    let properties = &catalog.get("deck").unwrap().fields.as_ref().unwrap()["properties"];
    assert_eq!(properties["pieces"]["type"], "array");
    let mut fields = Map::new();
    fields.insert(
        "pieces".to_owned(),
        json!([{"name": "back"}, {"name": "spine"}]),
    );
    let spec = catalog
        .part_spec("deck", "cards", &fields)
        .unwrap()
        .unwrap();
    assert_eq!(panel_spec::contract::image::pieces_of(&spec.spec).len(), 2);
}

#[test]
fn a_list_a_contract_names_once_is_held_to_it_when_an_item_is_saved() {
    // The tile sheet's own rule (each tile named once) was only checked
    // when its part was made: an item naming one twice saved.
    let (catalog, problems) = KindCatalog::with_project(vec![tileset()]);
    assert_eq!(problems, Vec::new());
    let twice = json!({"tiles": [
        {"name": "grass", "shape": "fill"}, {"name": "grass", "shape": "fill"}
    ]});
    let found = catalog.field_errors("tileset", &twice);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].pointer, "/tiles/1/name");
    assert_eq!(
        found[0].message,
        "\"grass\" is used again: each needs its own name"
    );
    let once = json!({"tiles": [
        {"name": "grass", "shape": "fill"}, {"name": "sand", "shape": "fill"}
    ]});
    assert_eq!(catalog.field_errors("tileset", &once), Vec::new());
}

#[test]
fn a_spec_field_says_whose_spec_it_sets_and_what_its_rows_inherit() {
    use panel_spec::schema::{INHERITS_MARK, SPEC_MARK};
    // Live: a character's Width and Height stood under its sprite, and
    // were its reference picture's; a state's empty Fps said nothing of
    // the sprite's it plays at.
    let character = KindDef {
        fields: Some(json!({"type": "object", "properties": {
            "name": {"type": "string"},
            "frame_size": {"type": "string"},
            "width": true,
        }})),
        parts: vec![
            slot(
                "reference",
                "image/*",
                Contract::Image,
                json!({"width": 256, "height": 256}),
            ),
            slot(
                "sprite",
                "image/*",
                Contract::SpriteAnimation,
                json!({"frame_size": "16x16", "fps": 8, "states": [{"name": "idle", "frames": 4}]}),
            ),
        ],
        ..KindDef::new(KindId::new("character").unwrap(), "Character")
    };
    let fields = with_spec_fields(character).fields.unwrap();
    let properties = &fields["properties"];
    assert_eq!(properties["height"][SPEC_MARK], "reference");
    assert_eq!(properties["fps"][SPEC_MARK], "sprite");
    assert_eq!(properties["states"][SPEC_MARK], "sprite");
    // One the kind declares itself is marked too; one that is no schema
    // object is left as it is, and a field of the kind's own is no part's.
    assert_eq!(properties["frame_size"][SPEC_MARK], "sprite");
    assert_eq!(properties["frame_size"]["default"], "16x16");
    assert_eq!(properties["width"], json!(true));
    assert_eq!(properties["name"].get(SPEC_MARK), None);
    // A state's own frame rate, left empty, is the sprite's: its field.
    let state = &properties["states"]["items"]["properties"];
    assert_eq!(state["fps"][INHERITS_MARK], "fps");
    assert_eq!(state["name"].get(INHERITS_MARK), None);

    // Where two parts share a parameter's name, each field is its part's
    // own, and what inherits follows it there.
    let twice = KindDef {
        parts: vec![
            slot(
                "walk",
                "image/*",
                Contract::SpriteAnimation,
                json!({"frame_size": "16x16", "fps": 8, "states": [{"name": "a", "frames": 1}]}),
            ),
            slot(
                "swim",
                "image/*",
                Contract::SpriteAnimation,
                json!({"frame_size": "16x16", "fps": 6, "states": [{"name": "b", "frames": 1}]}),
            ),
        ],
        ..KindDef::new(KindId::new("fish").unwrap(), "Fish")
    };
    let fields = with_spec_fields(twice).fields.unwrap();
    let state = &fields["properties"]["swim_states"]["items"]["properties"];
    assert_eq!(state["fps"][INHERITS_MARK], "swim_fps");
    assert_eq!(fields["properties"]["swim_fps"][SPEC_MARK], "swim");
}
