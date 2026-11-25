use serde_json::json;

use super::*;
use crate::kind::KindId;

fn kind(fields: Option<Value>) -> KindDef {
    KindDef {
        fields,
        ..KindDef::new(KindId::new("character").unwrap(), "Character")
    }
}

fn with(properties: Value) -> KindDef {
    kind(Some(json!({"type": "object", "properties": properties})))
}

fn string(description: &str) -> Value {
    json!({"type": "string", "description": description})
}

fn applied(def: &KindDef, field: &str) -> Option<Value> {
    def.fields.as_ref()?["properties"][field]
        .get("enum")
        .cloned()
}

#[test]
fn a_plain_list_of_options_becomes_an_enum() {
    for text in [
        "player, enemy, boss or npc",
        "One of: player, enemy, boss, npc.",
        "either player, enemy, boss or npc",
        "Options player/enemy/boss/npc",
        "player, enemy, boss, and npc",
    ] {
        let linted = lint(&with(json!({"role": string(text)})));
        assert_eq!(
            applied(&linted.def, "role"),
            Some(json!(["player", "enemy", "boss", "npc"])),
            "{text}"
        );
        assert_eq!(
            linted.findings,
            vec![Finding::Applied {
                field: "role".to_owned(),
                options: vec!["player".into(), "enemy".into(), "boss".into(), "npc".into()],
            }],
            "{text}"
        );
        assert_eq!(linted.findings[0].advice("character"), None);
    }
}

#[test]
fn two_options_or_options_inside_prose_are_only_suggested() {
    for (text, options) in [
        ("music or sfx", vec!["music", "sfx"]),
        (
            "The element (fire, ice or arcane)",
            vec!["fire", "ice", "arcane"],
        ),
        ("Mood: calm, tense or eerie", vec!["calm", "tense", "eerie"]),
    ] {
        let linted = lint(&with(json!({"kind_of": string(text)})));
        assert_eq!(applied(&linted.def, "kind_of"), None, "{text}");
        let want = Finding::Suggested {
            field: "kind_of".to_owned(),
            options: options.into_iter().map(str::to_owned).collect(),
        };
        assert_eq!(linted.findings, vec![want.clone()], "{text}");
        let advice = want.advice("sound").unwrap();
        assert!(
            advice.contains("\"options\"") && advice.contains("sound"),
            "{advice}"
        );
    }
}

#[test]
fn descriptions_that_list_nothing_are_left_alone() {
    for text in [
        "Character name",
        "a, b or a",
        "one two, three or four",
        "averyveryveryverylongwordindeedyes, b or c",
        "just: one",
        "",
    ] {
        let linted = lint(&with(json!({"role": string(text)})));
        assert!(linted.findings.is_empty(), "{text}: {:?}", linted.findings);
    }
    // A field without a description, a number, a list: nothing to read.
    let linted = lint(&with(json!({
        "a": {"type": "string"},
        "b": {"type": "boolean"},
        "c": {"type": "array", "items": {"type": "string"}},
    })));
    assert!(linted.findings.is_empty());
}

#[test]
fn prose_and_existing_enums_are_not_touched() {
    let linted = lint(&with(json!({
        "story": {"type": "string", "format": "textarea", "description": "a, b or c"},
        "long": {"type": "string", "maxLength": 500, "description": "a, b or c"},
        "code": {"type": "string", "pattern": "^x", "description": "a, b or c"},
        "role": {"type": "string", "enum": ["x", "y"], "description": "a, b or c"},
    })));
    assert!(linted.findings.is_empty());
    let multi = lint(&with(json!({
        "story": {"type": "string", "x-multiline": true, "description": "a, b or c"},
    })));
    assert!(multi.findings.is_empty());
}

#[test]
fn a_number_without_a_default_is_flagged_with_one_to_start_from() {
    let linted = lint(&with(json!({
        "a": {"type": "number"},
        "b": {"type": "integer", "minimum": 1},
        "c": {"type": "integer", "maximum": -5},
        "d": {"type": "number", "minimum": 0.5},
        "e": {"type": "number", "minimum": -10, "maximum": 10},
        "f": {"type": "number", "default": 3},
    })));
    let got: Vec<(String, Value)> = linted
        .findings
        .iter()
        .map(|finding| match finding {
            Finding::NoDefault { field, suggested } => (field.clone(), suggested.clone()),
            other => (format!("{other:?}"), Value::Null),
        })
        .collect();
    assert_eq!(
        got,
        vec![
            ("a".to_owned(), json!(0)),
            ("b".to_owned(), json!(1)),
            ("c".to_owned(), json!(-5)),
            ("d".to_owned(), json!(0.5)),
            ("e".to_owned(), json!(0)),
        ]
    );
    let advice = linted.findings[0].advice("character").unwrap();
    assert!(
        advice.contains("\"a\"") && advice.contains("no default"),
        "{advice}"
    );
}

#[test]
fn a_stored_kind_only_gets_a_choice_its_values_fit() {
    let def = with(json!({"biome": string("forest, cave, ruins or sea")}));
    // Values the options contain: applied.
    let fits = |field: &str, options: &[String]| {
        assert_eq!(field, "biome");
        options.contains(&"cave".to_owned())
    };
    let linted = lint_stored(&def, &fits);
    assert_eq!(
        applied(&linted.def, "biome"),
        Some(json!(["forest", "cave", "ruins", "sea"]))
    );
    // A value the options lack: left as it is, and only suggested.
    let linted = lint_stored(&def, &|_, _| false);
    assert_eq!(applied(&linted.def, "biome"), None);
    assert_eq!(
        linted.findings,
        vec![Finding::Suggested {
            field: "biome".to_owned(),
            options: vec!["forest".into(), "cave".into(), "ruins".into(), "sea".into()],
        }]
    );
}

#[test]
fn a_kind_with_no_properties_has_nothing_to_lint() {
    assert!(lint(&kind(None)).findings.is_empty());
    let bare = kind(Some(json!({"type": "object"})));
    let linted = lint(&bare);
    assert!(linted.findings.is_empty());
    assert_eq!(linted.def, bare);
}

#[test]
fn reserved_and_doubled_names_are_refused() {
    assert_eq!(reserved(&kind(None)), Ok(()));
    let odd = kind(Some(json!({"properties": 3})));
    assert_eq!(reserved(&odd), Ok(()));
    assert_eq!(reserved(&kind(Some(json!({"type": "object"})))), Ok(()));
    assert_eq!(reserved(&with(json!({"name": string("x")}))), Ok(()));
    for name in RESERVED_FIELDS {
        let error = reserved(&with(json!({ name: string("x") }))).unwrap_err();
        assert!(error.contains(&format!("{name:?}")), "{error}");
        assert!(error.contains("keeps for itself"), "{error}");
    }
    let mut def = with(json!({"sprite": string("x"), "spells": string("x")}));
    def.parts
        .push(crate::kind::slot("sprite", &["image/*"], false, ""));
    let error = reserved(&def).unwrap_err();
    assert!(
        error.contains("\"sprite\"") && error.contains("parts or refs"),
        "{error}"
    );
    let mut linked = with(json!({"spells": string("x")}));
    linked
        .refs
        .push(crate::kind::link("spells", None, true, ""));
    assert!(reserved(&linked).unwrap_err().contains("\"spells\""));
}

#[test]
fn fields_are_ordered_by_what_they_are() {
    let properties = json!({
        "health": {"type": "integer"},
        "notes": {"type": "string", "format": "textarea"},
        "name": {"type": "string"},
        "alive": {"type": "boolean"},
        "tags": {"type": "array"},
        "spell": {"type": "string", "format": "ref:spell"},
        "role": {"type": "string"},
        "speed": {"type": "number"},
    });
    let properties = properties.as_object().unwrap();
    let given: Vec<String> = ["speed", "health", "role", "name", "notes"]
        .map(str::to_owned)
        .to_vec();
    assert_eq!(
        natural_order(properties, &given),
        [
            "name", "role", "notes", "speed", "health", "alive", "tags", "spell"
        ]
    );
    // Names the order doesn't know come after, in the map's order; names it
    // has that the properties lack are dropped.
    let missing = vec!["ghost".to_owned(), "speed".to_owned()];
    let order = natural_order(properties, &missing);
    assert_eq!(order[0], "name");
    assert!(!order.contains(&"ghost".to_owned()));
    assert_eq!(order.len(), properties.len());
}

#[test]
fn a_kind_without_an_order_is_given_one() {
    let props = json!({
        "speed": {"type": "number"},
        "name": {"type": "string"},
        "role": {"type": "string"},
    });
    // Alphabetical says nothing: the natural order is used.
    let mut sorted = with(props.clone());
    order_fields(&mut sorted, &["name".into(), "role".into(), "speed".into()]);
    assert_eq!(
        sorted.fields.unwrap()[ORDER_KEY],
        json!(["name", "role", "speed"])
    );
    // An order that is not alphabetical is the author's, kept as it is.
    let mut authored = with(props.clone());
    order_fields(
        &mut authored,
        &["speed".into(), "role".into(), "name".into()],
    );
    assert_eq!(
        authored.fields.unwrap()[ORDER_KEY],
        json!(["speed", "role", "name"])
    );
    // A name the order leaves out follows it.
    let mut partial = with(props.clone());
    order_fields(&mut partial, &["speed".into(), "ghost".into()]);
    assert_eq!(
        partial.fields.unwrap()[ORDER_KEY],
        json!(["speed", "name", "role"])
    );
    let strings = json!({"b": {"type": "string"}, "a": {"type": "string"}});
    let mut kept = with(strings);
    order_fields(&mut kept, &["b".into(), "a".into()]);
    assert_eq!(kept.fields.unwrap()[ORDER_KEY], json!(["b", "a"]));
    // Linting orders a kind too.
    assert_eq!(
        lint(&with(props)).def.fields.unwrap()[ORDER_KEY],
        json!(["name", "role", "speed"])
    );
}

#[test]
fn an_order_already_set_or_no_properties_is_left_alone() {
    let mut set = kind(Some(json!({
        "type": "object",
        "properties": {"a": {"type": "string"}, "b": {"type": "string"}},
        "x-order": ["b", "a"],
    })));
    let before = set.clone();
    order_fields(&mut set, &["a".into(), "b".into()]);
    assert_eq!(set, before);
    let mut none = kind(None);
    order_fields(&mut none, &[]);
    assert_eq!(none, kind(None));
    let mut bare = kind(Some(json!({"type": "object"})));
    order_fields(&mut bare, &[]);
    assert_eq!(bare, kind(Some(json!({"type": "object"}))));
}

#[test]
fn a_kind_files_field_order_is_read_in_file_order() {
    let text = r#"
id: x
fields:
  type: object
  properties:
    zeta: { type: string }
    alpha: { type: string }
"#;
    assert_eq!(file_order(text), ["zeta", "alpha"]);
    assert!(file_order("id: x").is_empty());
    assert!(file_order("a: [").is_empty());
}

#[test]
fn a_state_with_too_few_frames_to_move_is_flagged_once_for_its_author() {
    // The character kind the live run of 2026-11-19 was proposed with: a
    // jump of one frame, said to play over and over as every state is
    // unless it says otherwise.
    let def: KindDef = toml::from_str(
        r#"
id = "character"
name = "Character"
[[parts]]
name = "portrait"
accepts = ["image/*"]
contract = "image@1"
[[parts]]
name = "sprite"
accepts = ["image/*"]
contract = "sprite_animation@1"
[parts.spec]
frame_size = "32x32"
states = [
    { name = "idle", frames = 4 },
    { name = "run", frames = 6 },
    { name = "jump", frames = 1 },
    { name = "blink", frames = 3 },
    { name = "die", frames = 1, loop = false },
    { name = "land", frames = 2, loop = false },
]
"#,
    )
    .unwrap();
    let linted = lint(&def);
    let few = |state: &str, frames: u32, looping: bool| Finding::FewFrames {
        part: "sprite".to_owned(),
        state: state.to_owned(),
        frames,
        looping,
    };
    assert_eq!(
        linted.findings,
        [
            few("jump", 1, true),
            few("blink", 3, true),
            few("die", 1, false)
        ]
    );
    // Nothing is changed: the count is its author's to set.
    assert_eq!(linted.def.parts, def.parts);
    assert_eq!(
        linted.findings[0].advice("character").unwrap(),
        "The kind \"character\": its part \"sprite\" gives the state \"jump\" 1 frame(s), and a \
         state that plays over and over needs at least 4 to read as motion (or \"loop\": false \
         when it plays once, and at least 2). Give it more; if it is right as it is (a pose held \
         still), propose it again as it is."
    );
    assert_eq!(
        linted.findings[2].advice("character").unwrap(),
        "The kind \"character\": its part \"sprite\" gives the state \"die\" 1 frame(s), and a \
         state needs at least 2 to move at all. Give it more; if it is right as it is (a pose \
         held still), propose it again as it is."
    );
}

#[test]
fn a_tile_map_that_says_no_fill_is_flagged_once_for_its_author() {
    let level = |spec: &str| -> KindDef {
        let text = format!(
            "id = \"level\"\nname = \"Level\"\n[[parts]]\nname = \"notes\"\n\
             accepts = [\"text/*\"]\ncontract = \"text@1\"\n[[parts]]\nname = \"map\"\n\
             accepts = [\"application/json\"]\ncontract = \"tile_map@1\"\nspec = {spec}\n"
        );
        toml::from_str(&text).unwrap()
    };
    let bare = level("{ width = 100, height = 20, tileset = \"tileset\" }");
    let linted = lint(&bare);
    assert_eq!(
        linted.findings,
        [Finding::NoFill {
            part: "map".to_owned()
        }]
    );
    // Nothing is changed: how full a level is, is its author's to say.
    assert_eq!(linted.def.parts, bare.parts);
    assert_eq!(
        linted.findings[0].advice("level").unwrap(),
        "The kind \"level\": its part \"map\" is a tile map whose spec says no \"fill\", so \
         nothing says how much of it an agent builds, and a level can come back as a floor and \
         little else. Give its spec \"fill\": \"sparse\", \"medium\" or \"dense\" (sparse (2% to \
         15% of its cells), medium (15% to 35% of its cells), dense (35% and over of its \
         cells)); each item then shows it as a choice the user can change. On an entity that \
         stands on the tiles, say \"placed\" too. If any amount is right, propose it again as \
         it is."
    );
    // One that says it is not flagged.
    let said = level("{ width = 100, height = 20, tileset = \"tileset\", fill = \"medium\" }");
    assert_eq!(lint(&said).findings, Vec::new());
}
