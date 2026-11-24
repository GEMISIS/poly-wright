use panel_spec::contract::{Contract, ContractError, ContractRef};
use serde_json::{Value, json};

use super::*;
use crate::kind::KindId;
use crate::kind::contracts::{design_errors, no_ceiling, with_spec_fields};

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

/// A kind `id` with `parts` and the declared fields `fields`.
fn kind(id: &str, parts: Vec<PartSlot>, fields: &[&str]) -> KindDef {
    let properties: serde_json::Map<String, Value> = fields
        .iter()
        .map(|name| ((*name).to_owned(), json!({"type": "number", "default": 60})))
        .collect();
    KindDef {
        parts,
        fields: Some(json!({"type": "object", "properties": properties})),
        ..KindDef::new(KindId::new(id).unwrap(), "Theme song")
    }
}

/// The live run's music kind: an audio part of a fixed 60 s, and a
/// `length` field.
fn song(fields: &[&str]) -> KindDef {
    let music = slot("music", Contract::Audio, json!({"seconds": 60}));
    kind("song", vec![music], fields)
}

/// A song kind whose music part's spec is `spec`, its fields `fields`.
fn song_with(spec: Value, fields: Value) -> KindDef {
    KindDef {
        parts: vec![slot("music", Contract::Audio, spec)],
        fields: Some(json!({"type": "object", "properties": fields})),
        ..KindDef::new(KindId::new("song").unwrap(), "Song")
    }
}

#[test]
fn an_item_sets_a_spec_value_by_the_field_its_name_gives() {
    let def = song(&["length"]);
    assert_eq!(setter(&def, "music", "seconds").as_deref(), Some("seconds"));
    // A value the kind's spec doesn't give is the contract's default:
    // the item sets none.
    assert_eq!(setter(&def, "music", "loop"), None);
    assert_eq!(setter(&def, "cover", "seconds"), None);
    // Two parts taking a length each set it by their own field.
    let both = kind(
        "scene",
        vec![
            slot("music", Contract::Audio, json!({"seconds": 60})),
            slot(
                "clip",
                Contract::Video,
                json!({"width": 64, "height": 64, "seconds": 8}),
            ),
        ],
        &[],
    );
    assert_eq!(
        setter(&both, "music", "seconds").as_deref(),
        Some("music_seconds")
    );
    assert_eq!(setter(&both, "clip", "width").as_deref(), Some("width"));
}

#[test]
fn who_sets_a_value_is_said_naming_the_field_and_the_item() {
    let def = song(&[]);
    let short =
        ContractError::new("", "a sound of about 60 s", "one of 30.8 s").held_by(&["seconds"]);
    let unheld = ContractError::new("", "audio", "a picture");
    let errors = [short.clone(), unheld, short];
    let theme = ("song/main-theme", "music");
    // Whoever asked is told how to change it.
    assert_eq!(
        told(&def, theme, &errors, Reader::Asker),
        vec![
            "song/main-theme's own field `seconds` sets its music's seconds: to change it for \
             song/main-theme, save that field, then have its music made again."
                .to_owned()
        ]
    );
    // A value only the kind gives is the kind's, for every item.
    assert_eq!(
        set_by(&def, theme, &["loop".to_owned()], Reader::Asker),
        vec![
            "song/main-theme's music loop is the theme song kind's, the same for every item, and \
             changing a kind after setup is not something PolyWright does yet."
                .to_owned()
        ]
    );
    // Several of each, in one sentence each.
    let picture = kind(
        "card",
        vec![slot(
            "art",
            Contract::Image,
            json!({"width": 64, "height": 32}),
        )],
        &[],
    );
    let params = ["width", "height", "alpha", "pixel_art"].map(str::to_owned);
    assert_eq!(
        set_by(&picture, ("card/ace", "art"), &params, Reader::Asker),
        vec![
            "card/ace's own fields `width` and `height` set its art's width and height: to change \
             them for card/ace, save those fields, then have its art made again."
                .to_owned(),
            "card/ace's art alpha and pixel_art are the theme song kind's, the same for every \
             item, and changing a kind after setup is not something PolyWright does yet."
                .to_owned(),
        ]
    );
    assert!(set_by(&def, ("song/a", "music"), &[], Reader::Asker).is_empty());
    assert!(told(&def, ("song/a", "music"), &[], Reader::Asker).is_empty());
}

#[test]
fn a_run_is_told_who_sets_a_value_and_nothing_of_how_to_change_it() {
    // A run that can propose a field's value is never handed a recipe for
    // lowering the value its file falls short of.
    let picture = kind(
        "card",
        vec![slot(
            "art",
            Contract::Image,
            json!({"width": 64, "height": 32}),
        )],
        &[],
    );
    let params = ["width", "height", "alpha"].map(str::to_owned);
    let said = set_by(&picture, ("card/ace", "art"), &params, Reader::Run);
    assert_eq!(
        said,
        [
            "card/ace's own fields `width` and `height` set its art's width and height.",
            "card/ace's art alpha is the theme song kind's, the same for every item.",
        ]
    );
    for line in said {
        assert!(
            !line.contains("save") && !line.contains("made again"),
            "{line}"
        );
    }
}

#[test]
fn an_item_s_kind_is_found_in_the_catalog_to_say_who_sets_a_value() {
    let (catalog, _) = KindCatalog::with_project(vec![song(&[])]);
    let short = [ContractError::new("", "60 s", "30 s").held_by(&["seconds"])];
    let item = |kind: &str| {
        crate::item::ItemRecord::new(
            KindId::new(kind).unwrap(),
            crate::ids::ItemId("theme".to_owned()),
        )
    };
    assert_eq!(
        told_of(&catalog, &item("song"), "music", &short, Reader::Run),
        ["song/theme's own field `seconds` sets its music's seconds."]
    );
    assert!(told_of(&catalog, &item("tune"), "music", &short, Reader::Run).is_empty());
}

#[test]
fn the_names_and_the_values_held_to_are_listed_once_each_in_order() {
    let names = |list: &[&str]| list.iter().map(|n| (*n).to_owned()).collect::<Vec<_>>();
    assert_eq!(in_words(&[]), "");
    assert_eq!(in_words(&names(&["a"])), "a");
    assert_eq!(in_words(&names(&["a", "b"])), "a and b");
    assert_eq!(in_words(&names(&["a", "b", "c"])), "a, b and c");
    let lists = [names(&["width", "height"]), names(&["height", "alpha"])];
    assert_eq!(
        held_params(lists.iter().map(Vec::as_slice)),
        ["width", "height", "alpha"]
    );
}

#[test]
fn the_kinds_say_which_field_of_an_item_sets_each_spec_value() {
    let def = song(&[]);
    assert_eq!(
        feeds_words(&def, &def.parts[0]).as_deref(),
        Some("each item sets seconds by its field `seconds`")
    );
    let map = slot(
        "grid",
        Contract::TileMap,
        json!({"width": 8, "height": 4, "tileset": "set"}),
    );
    let level = kind("level", vec![map], &[]);
    assert_eq!(
        feeds_words(&level, &level.parts[0]).as_deref(),
        Some("each item sets height by its field `height` and width by its field `width`")
    );
    let open = slot("notes", Contract::Text, json!({}));
    let notes = kind("notes", vec![open], &[]);
    assert_eq!(feeds_words(&notes, &notes.parts[0]), None);
    let mut bare = notes.parts[0].clone();
    bare.contract = None;
    assert_eq!(feeds_words(&notes, &bare), None);
}

#[test]
fn a_field_named_like_a_spec_value_that_sets_nothing_is_found() {
    // The live run's kind: `length` beside a part whose spec reads
    // `seconds`.
    let def = song(&["length", "title"]);
    let found = unfed(&def);
    assert_eq!(
        found,
        vec![Unfed {
            field: "length".to_owned(),
            slot: "music".to_owned(),
            param: "seconds".to_owned(),
            feeding: "seconds".to_owned(),
            given: true,
        }]
    );
    assert_eq!(
        unfed_words(&found[0]),
        "its field `length` sets nothing: the music part's spec reads its seconds from `seconds`"
    );
    // Its other name, and its own name after the part's: neither is read.
    for name in ["duration", "music_seconds", "music_length"] {
        let found = unfed(&song(&[name]));
        assert_eq!(found.len(), 1, "{name}");
        assert_eq!(found[0].feeding, "seconds");
    }
    // A field named as the spec reads it sets the value.
    assert!(unfed(&song(&["seconds"])).is_empty());
    // Two parts taking a length: each reads its own `<slot>_seconds`, so a
    // bare `seconds` sets neither, and each's own name sets its.
    let scene = |fields: &[&str]| {
        kind(
            "scene",
            vec![
                slot("music", Contract::Audio, json!({"seconds": 60})),
                slot(
                    "clip",
                    Contract::Video,
                    json!({"width": 64, "height": 64, "seconds": 8}),
                ),
            ],
            fields,
        )
    };
    let feeding: Vec<String> = unfed(&scene(&["seconds"]))
        .into_iter()
        .map(|unfed| unfed.feeding)
        .collect();
    assert_eq!(feeding, ["music_seconds", "clip_seconds"]);
    assert!(unfed(&scene(&["music_seconds", "clip_seconds", "width"])).is_empty());
}

#[test]
fn a_field_for_a_value_the_kind_s_spec_does_not_give_sets_nothing() {
    // A music part whose spec gives no length: neither `length` nor
    // `seconds` sets one, since nothing is read.
    let open = song_with(json!({"loop": true}), json!({"length": {"type": "number"}}));
    let found = unfed(&open);
    assert_eq!(
        found,
        [Unfed {
            field: "length".to_owned(),
            slot: "music".to_owned(),
            param: "seconds".to_owned(),
            feeding: "seconds".to_owned(),
            given: false,
        }]
    );
    assert_eq!(
        unfed_words(&found[0]),
        "its field `length` sets nothing: the music part's spec gives no seconds"
    );
    let named = song_with(json!({}), json!({"seconds": {"type": "number"}}));
    assert_eq!(unfed(&named)[0].field, "seconds");
    for def in [&open, &named] {
        let errors = design_errors(def, &|_| None, &no_ceiling);
        assert_eq!(errors.len(), 1, "{errors:?}");
        let field = &unfed(def)[0].field;
        assert_eq!(errors[0].pointer, format!("/fields/properties/{field}"));
        assert_eq!(
            errors[0].expected,
            format!("a seconds in the music part's spec for `{field}` to set")
        );
        assert_eq!(
            errors[0].actual,
            format!("`{field}`, which sets nothing: the music part's spec gives no seconds")
        );
        assert_eq!(
            errors[0].fix,
            "give the music part's spec its seconds, which every item then starts from, and name \
             the field `seconds`, the name the spec reads it from; or, if it holds something \
             else, give it a name that says what"
        );
        assert_eq!(errors[0].params, ["seconds"]);
    }
    // With the value in the spec, the field so named sets it.
    let given = song_with(
        json!({"seconds": 60}),
        json!({"seconds": {"type": "number"}}),
    );
    assert!(design_errors(&given, &|_| None, &no_ceiling).is_empty());
    // A field named for nothing the contract takes is no one's.
    let plain = song_with(json!({}), json!({"tempo": {"type": "number"}}));
    assert!(design_errors(&plain, &|_| None, &no_ceiling).is_empty());
}

#[test]
fn a_field_is_matched_by_its_whole_name_and_by_its_name_after_the_part_s() {
    // Sprite parts `frame` and `idle`: a declared `frame_size` is read as
    // its whole name for `frame` as well as `size` after `frame_`.
    let sprite = |name: &str, spec: Value| slot(name, Contract::SpriteAnimation, spec);
    let def = kind(
        "hero",
        vec![
            sprite("frame", json!({})),
            sprite(
                "idle",
                json!({"frame_size": "8x8", "states": [{"name": "a", "frames": 1}]}),
            ),
        ],
        &["frame_size", "idle_fps"],
    );
    let found: Vec<(String, String, String)> = unfed(&def)
        .into_iter()
        .map(|unfed| (unfed.field, unfed.slot, unfed.feeding))
        .collect();
    assert_eq!(
        found,
        [
            (
                "frame_size".to_owned(),
                "frame".to_owned(),
                "frame_frame_size".to_owned()
            ),
            (
                "frame_size".to_owned(),
                "idle".to_owned(),
                "idle_frame_size".to_owned()
            ),
            ("idle_fps".to_owned(), "idle".to_owned(), "fps".to_owned()),
        ]
    );
}

#[test]
fn unrelated_fields_are_not_found() {
    // Names that only contain a parameter's, and a part with no contract.
    assert!(unfed(&song(&["title", "song_length", "tempo", "lengthy"])).is_empty());
    let mut loose = song(&["length"]);
    loose.parts[0].contract = None;
    assert!(unfed(&loose).is_empty());
    // A kind with no fields, or fields with no properties.
    let mut none = song(&[]);
    none.fields = None;
    assert!(unfed(&none).is_empty());
    assert!(declared_errors(&none).is_empty());
    none.fields = Some(json!({"type": "object"}));
    assert!(unfed(&none).is_empty());
}

#[test]
fn the_design_check_refuses_an_unfed_field_naming_the_one_that_would_set_it() {
    let errors = design_errors(&song(&["length"]), &|_| None, &no_ceiling);
    assert_eq!(errors.len(), 1, "{errors:?}");
    let error = &errors[0];
    assert_eq!(error.pointer, "/fields/properties/length");
    assert_eq!(
        error.expected,
        "the field `seconds`, which the music part's spec reads its seconds from"
    );
    assert_eq!(error.actual, "`length`, which sets nothing");
    assert_eq!(
        error.fix,
        "rename `length` to `seconds` so each item sets its music's seconds by it, the part's \
         spec value its default; or, if it holds something else, give it a name that says what"
    );
    assert_eq!(error.params, ["seconds"]);
    // The fed field and an unrelated one pass.
    assert!(design_errors(&song(&["seconds", "title"]), &|_| None, &no_ceiling).is_empty());
}

#[test]
fn a_declared_field_the_spec_reads_starts_at_the_kind_s_value() {
    // Declared for its description, with no default: the form shows what
    // an item that leaves it is made at.
    let def = song_with(
        json!({"seconds": 60}),
        json!({"seconds": {"type": "number", "description": "How long it runs."}}),
    );
    let fields = with_spec_fields(def).fields.unwrap();
    assert_eq!(
        fields["properties"]["seconds"],
        json!({
            "type": "number", "description": "How long it runs.", "default": 60,
            "x-spec": "music",
        })
    );
    // Its own default is kept (the design check holds it to the kind's).
    let own = song_with(
        json!({"seconds": 60}),
        json!({"seconds": {"type": "number", "default": 30}}),
    );
    let fields = with_spec_fields(own).fields.unwrap();
    assert_eq!(fields["properties"]["seconds"]["default"], 30);
    // A field that isn't an object is left as it is.
    let odd = song_with(json!({"seconds": 60}), json!({"seconds": true}));
    assert_eq!(
        with_spec_fields(odd).fields.unwrap()["properties"]["seconds"],
        true
    );
}

#[test]
fn a_declared_field_the_spec_reads_is_held_to_the_contract_s_type_and_the_kind_s_value() {
    let check = |fields: Value| {
        design_errors(
            &song_with(json!({"seconds": 60}), fields),
            &|_| None,
            &no_ceiling,
        )
    };
    // A string, or no type at all, can't hold a length.
    let errors = check(json!({"seconds": {"type": "string"}}));
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert_eq!(errors[0].pointer, "/fields/properties/seconds/type");
    assert_eq!(
        errors[0].expected,
        "a number field, as the music part's spec takes its seconds"
    );
    assert_eq!(errors[0].actual, "a string field");
    assert_eq!(
        errors[0].fix,
        "make `seconds` a number field, or leave it out: PolyWright gives the kind a field for \
         each value its parts' specs give"
    );
    assert_eq!(errors[0].params, ["seconds"]);
    assert_eq!(check(json!({"seconds": {}}))[0].actual, "no type");
    // A default other than the kind's shows one length and makes another.
    let errors = check(json!({"seconds": {"type": "number", "default": 30}}));
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert_eq!(errors[0].pointer, "/fields/properties/seconds/default");
    assert_eq!(
        errors[0].expected,
        "60, the music part's spec value, or no default"
    );
    assert_eq!(errors[0].actual, "30");
    assert_eq!(
        errors[0].fix,
        "set `seconds`'s default to 60 or leave it out; to start every item at 30, give the \
         music part's spec seconds 30 instead"
    );
    // An integer is a number, 60.0 is 60, and no default is the kind's.
    assert!(check(json!({"seconds": {"type": "integer", "default": 60.0}})).is_empty());
    assert!(check(json!({"seconds": {"type": "number"}})).is_empty());
    // A whole number held as a number is not one; a value with no type in
    // its contract (a sprite's `facing`) is held to none.
    let picture = KindDef {
        parts: vec![
            slot("art", Contract::Image, json!({"width": 64, "height": 64})),
            slot(
                "walk",
                Contract::SpriteAnimation,
                json!({"frame_size": "8x8", "facing": "left",
                       "states": [{"name": "a", "frames": 1}]}),
            ),
        ],
        fields: Some(json!({"type": "object", "properties": {
            "width": {"type": "number"},
            "facing": {"type": "string", "default": "left"},
            "pieces": {"type": "string"}
        }})),
        ..KindDef::new(KindId::new("card").unwrap(), "Card")
    };
    let errors = declared_errors(&picture);
    let said: Vec<&str> = errors.iter().map(|e| e.pointer.as_str()).collect();
    assert_eq!(said, ["/fields/properties/width/type"], "{errors:?}");
    // A part with no contract is passed over.
    let mut loose = song_with(
        json!({"seconds": 60}),
        json!({"seconds": {"type": "string"}}),
    );
    loose.parts[0].contract = None;
    assert!(declared_errors(&loose).is_empty());
}
