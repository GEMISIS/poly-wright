use serde_json::json;

use super::*;
use crate::ids::ItemId;
use crate::item::PartRef;
use crate::kind::KindId;

/// The literal `name`'s one definition in `text` holds.
fn literal<'a>(text: &'a str, name: &str) -> Result<&'a str, String> {
    constant_literal(text, name).map(|range| text.get(range).unwrap_or_default())
}

#[test]
fn a_constant_is_found_in_the_ways_code_defines_one() {
    let cases = [
        ("const MOVE_SPEED: float = 120.0", "120.0"),
        ("const MOVE_SPEED := 120", "120"),
        ("var MOVE_SPEED = -3.5e2 # tuned", "-3.5e2"),
        ("pub(crate) const MOVE_SPEED: f32 = 1_000.0;", "1_000.0"),
        ("static const float MOVE_SPEED = 2.5f;", "2.5"),
        ("@export var MOVE_SPEED = true", "true"),
        ("MOVE_SPEED = False", "False"),
        ("let MOVE_SPEED = \"fast \\\" one\"", "\"fast \\\" one\""),
        ("MOVE_SPEED = 'slow'", "'slow'"),
        ("#define MOVE_SPEED 12", "12"),
        ("MOVE_SPEED = 1e", "1"),
        ("MOVE_SPEED: int=7", "7"),
    ];
    for (text, want) in cases {
        assert_eq!(literal(text, "MOVE_SPEED"), Ok(want), "{text}");
    }
}

#[test]
fn what_is_no_definition_is_passed_over() {
    let none = [
        "self.MOVE_SPEED = 1",
        "x = MOVE_SPEED",
        "if MOVE_SPEED == 1:",
        "MOVE_SPEED => 1",
        "MOVE_SPEED(1)",
        "MOVE_SPEEDS = 1",
        "_MOVE_SPEED = 1",
        "MOVE_SPEED = speed()",
        "MOVE_SPEED = 0x1f",
        "MOVE_SPEED = -x",
        "MOVE_SPEED = \"open",
        "MOVE_SPEED = 'line\nbreak'",
        "MOVE_SPEED: float\n= 1",
        "MOVE_SPEED: float; = 1",
        "MOVE_SPEED: float",
        "MOVE_SPEED =",
        "MOVE_SPEED = truer",
        "#define MOVE_SPEED",
        "#define\tMOVE_SPEED(x) 1",
        "MOVE_SPEED",
    ];
    for text in none {
        let found = literal(text, "MOVE_SPEED");
        assert!(found.is_err(), "{text}: {found:?}");
    }
    let twice = "const A = 1\nfunc f():\n\tA = 2\n";
    assert_eq!(
        literal(twice, "A").unwrap_err(),
        "defines A 2 times, so which one to change is unclear"
    );
    assert_eq!(
        literal("", "A").unwrap_err(),
        "defines no A with a plain value"
    );
}

#[test]
fn literals_read_and_write_in_the_style_they_had() {
    assert_eq!(literal_value("true"), Some(json!(true)));
    assert_eq!(literal_value("False"), Some(json!(false)));
    assert_eq!(literal_value("1_000"), Some(json!(1000)));
    assert_eq!(literal_value("\"a\\nb\""), Some(json!("a\nb")));
    assert_eq!(literal_value("\"a\\qb\""), Some(json!("a\\qb")));
    assert_eq!(literal_value("'it\\'s'"), Some(json!("it's")));
    assert_eq!(literal_value("nope"), None);
    let write = |value: Value, old: &str| literal_for(&value, old);
    assert_eq!(write(json!(150), "120.0"), Ok("150.0".to_owned()));
    assert_eq!(write(json!(1.5), "120.0"), Ok("1.5".to_owned()));
    assert_eq!(write(json!(150), "120"), Ok("150".to_owned()));
    assert_eq!(write(json!(true), "False"), Ok("True".to_owned()));
    assert_eq!(write(json!(false), "true"), Ok("false".to_owned()));
    assert_eq!(write(json!(false), "True"), Ok("False".to_owned()));
    assert_eq!(write(json!(true), "false"), Ok("true".to_owned()));
    let split = |unset: Unset| unset.split().0;
    assert_eq!(
        split(Unset::Unclear(String::new())),
        ErrorCode::BindingUnresolvable
    );
    assert_eq!(
        split(Unset::Changed(String::new())),
        ErrorCode::StaleWorkingCopy
    );
    assert_eq!(
        split(Unset::NotPlain(String::new())),
        ErrorCode::SchemaViolation
    );
    assert_eq!(write(json!("it's"), "'a'"), Ok("'it\\'s'".to_owned()));
    assert_eq!(write(json!("a\"b"), "\"x.y\""), Ok("\"a\\\"b\"".to_owned()));
    assert!(write(json!([1]), "1").is_err());
    assert!(same(&json!(120), &json!(120.0)));
    assert!(!same(&json!("a"), &json!("b")));
}

/// A binding of `speed` to `MOVE_SPEED` in `scripts/player.gd`.
fn binding() -> ConstantBinding {
    ConstantBinding {
        field: "speed".to_owned(),
        path: ProjectPath::new("scripts/player.gd").unwrap(),
        name: "MOVE_SPEED".to_owned(),
    }
}

#[test]
fn a_constant_is_rewritten_only_where_the_code_still_holds_the_items_value() {
    let text = "const MOVE_SPEED: float = 120.0 # tuned\n";
    let set =
        |was: Option<Value>, value: Value| rewrite_constant(text, &binding(), was.as_ref(), &value);
    assert_eq!(
        set(Some(json!(120)), json!(150)),
        Ok(Some("const MOVE_SPEED: float = 150.0 # tuned\n".to_owned()))
    );
    assert_eq!(set(None, json!(150)).unwrap().unwrap().len(), text.len());
    assert_eq!(set(Some(json!(1)), json!(120)), Ok(None), "already set");
    assert!(matches!(
        set(Some(json!(90)), json!(150)),
        Err(Unset::Changed(why)) if why.contains("MOVE_SPEED = 120.0, but the item says 90")
    ));
    assert!(matches!(set(None, json!({})), Err(Unset::NotPlain(_))));
    assert!(matches!(
        rewrite_constant("", &binding(), None, &json!(1)),
        Err(Unset::Unclear(_))
    ));
}

#[test]
fn a_values_file_is_a_json_object_whose_fields_are_taken() {
    assert_eq!(values_of(b"{\"speed\": 1}").unwrap()["speed"], 1);
    assert_eq!(values_of(b"[1]").unwrap_err(), "isn't a JSON object");
    assert!(values_of(b"{").unwrap_err().starts_with("isn't JSON"));
    let catalog = catalog();
    let mut record = ItemRecord::new(KindId::new("character").unwrap(), ItemId("frog".into()));
    record.fields.insert("title".into(), json!("Frog"));
    let members = values_of(b"{\"speed\": 150}").unwrap();
    let fields = taken(&catalog, &record, &members).unwrap();
    assert_eq!(fields["speed"], 150);
    assert_eq!(fields["title"], "Frog");
    // A member that is no field of the kind: the file isn't taken, never
    // read around.
    let odd = values_of(b"{\"speed\": 150, \"sprite_row\": 2, \"zed\": 1}").unwrap();
    assert_eq!(
        taken(&catalog, &record, &odd).unwrap_err(),
        "names sprite_row, zed, which are no fields of character"
    );
    let one = values_of(b"{\"sprite_row\": 2}").unwrap();
    assert_eq!(
        taken(&catalog, &record, &one).unwrap_err(),
        "names sprite_row, which is no field of character"
    );
    assert_eq!(values_path("character", "frog"), "data/character/frog.json");
    assert_eq!(values_slot().accepts, [VALUES_MIME]);
}

#[test]
fn a_marker_names_the_item_field_and_the_constant_on_its_line() {
    let text = "\
const MOVE_SPEED: float = 120.0 # polywright: character/frog-hero.speed\n\
var hops = 3 // polywright: character/frog-hero.hops,\n\
x = 1 # polywright: not an item.speed\n\
y = 1 # polywright:\n\
z = 1 # polywright: character/frog.\n\
w = 1 # polywright: character/frog.a-b\n\
self.v = 1 # polywright: character/frog.v\n\
call() # polywright: character/frog.v\n\
q = 1 # polywright: notakey.speed\n\
const PLAIN = 1\n";
    let found = markers(text);
    assert_eq!(
        found,
        [
            Marker {
                item: "character/frog-hero".into(),
                field: "speed".into(),
                name: "MOVE_SPEED".into(),
            },
            Marker {
                item: "character/frog-hero".into(),
                field: "hops".into(),
                name: "hops".into(),
            },
        ]
    );
}

/// A catalog with a `character` kind of a title, a speed and hit points.
fn catalog() -> KindCatalog {
    let kind: crate::kind::KindDef = panel_spec::yaml::from_yaml(
        "id: character\nname: Character\nfields:\n  type: object\n  properties:\n    title: { type: string }\n    speed: { type: number }\n    hit_points: { type: integer }\n",
    )
    .unwrap();
    KindCatalog::with_project(vec![kind]).0
}

#[test]
fn drift_says_where_an_item_and_its_files_disagree() {
    let catalog = catalog();
    let registry = leviath_core::mime::MimeRegistry::builtin();
    let mut record = ItemRecord::new(KindId::new("character").unwrap(), ItemId("frog".into()));
    record.fields.insert("speed".into(), json!(120));
    record.fields.insert("title".into(), json!("Frog"));
    let part = |path: &str| {
        PartRef::detect(
            VALUES_SLOT,
            ProjectPath::new(path).unwrap(),
            b"{}".to_vec(),
            &registry,
        )
    };
    record.parts = [
        "data/ok.json",
        "data/off.json",
        "data/list.json",
        "data/gone.json",
    ]
    .map(part)
    .to_vec();
    let mut moved = binding();
    moved.path = ProjectPath::new("scripts/moved.gd").unwrap();
    let mut twice = binding();
    twice.path = ProjectPath::new("scripts/twice.gd").unwrap();
    let mut other = binding();
    other.path = ProjectPath::new("scripts/other.gd").unwrap();
    let mut unset = binding();
    unset.field = "hit_points".into();
    unset.path = ProjectPath::new("scripts/hp.gd").unwrap();
    record.constants = vec![binding(), moved, twice, other, unset];
    let read = |path: &ProjectPath| -> Option<Vec<u8>> {
        let text = match path.as_str() {
            "data/ok.json" => "{\"speed\": 120.0, \"title\": \"Frog\", \"extra\": 1}",
            "data/off.json" => "{\"speed\": 150, \"hit_points\": 2}",
            "data/list.json" => "[]",
            "scripts/player.gd" => "const MOVE_SPEED = 120",
            "scripts/twice.gd" => "MOVE_SPEED = 1\nMOVE_SPEED = 2",
            "scripts/other.gd" => "MOVE_SPEED = 90",
            "scripts/hp.gd" => "MOVE_SPEED = 3",
            _ => return None,
        };
        Some(text.as_bytes().to_vec())
    };
    let lines = drift(&catalog, &record, &read);
    assert_eq!(
        lines,
        [
            "character/frog's values file data/ok.json names extra, which is no field of character",
            "character/frog's values file data/off.json says hit_points is 2, but the item says nothing",
            "character/frog's values file data/off.json says speed is 150, but the item says 120",
            "character/frog's values file data/list.json isn't a JSON object",
            "character/frog's values file data/gone.json is not there",
            "character/frog's speed is bound to MOVE_SPEED in scripts/moved.gd, which is not there",
            "character/frog's speed is bound to MOVE_SPEED, but scripts/twice.gd defines MOVE_SPEED 2 times, so which one to change is unclear",
            "character/frog's speed is 120, but MOVE_SPEED in scripts/other.gd is 90",
            "character/frog's hit_points is nothing, but MOVE_SPEED in scripts/hp.gd is 3",
        ]
    );
}

#[test]
fn a_binding_stands_found_moved_or_broken_in_the_project() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let write = |path: &str, text: &str| {
        let full = root.join(path);
        std::fs::create_dir_all(full.parent().unwrap()).unwrap();
        std::fs::write(full, text).unwrap();
    };
    let stand = || standing(root, &binding());
    write("scripts/player.gd", "const MOVE_SPEED = 120\n");
    assert_eq!(stand(), Standing::Found);
    // Moved to one other file, defined once there.
    write("scripts/player.gd", "# nothing\n");
    write("scripts/tuning.gd", "const MOVE_SPEED = 120\n");
    write("big.bin", &"x".repeat(MAX_SEARCHED as usize + 1));
    write(".polywright/items/x.yaml", "MOVE_SPEED = 1\n");
    let moved = ProjectPath::new("scripts/tuning.gd").unwrap();
    assert_eq!(stand(), Standing::Moved(moved.clone()));
    // Defined in two files: which one is unclear.
    write("scripts/other.gd", "const MOVE_SPEED = 120\n");
    let Standing::Broken { why, candidates } = stand() else {
        panic!("broken")
    };
    assert_eq!(
        why,
        "is no longer in scripts/player.gd as a plain value; 2 files define it, so where it \
         went is unclear"
    );
    assert_eq!(candidates.len(), 2);
    // Gone from the project.
    std::fs::remove_file(root.join("scripts/other.gd")).unwrap();
    std::fs::remove_file(root.join("scripts/tuning.gd")).unwrap();
    std::fs::remove_file(root.join("scripts/player.gd")).unwrap();
    assert_eq!(
        stand(),
        Standing::Broken {
            why: "is no longer in scripts/player.gd: the file is gone, and no code of the \
                  project defines it"
                .to_owned(),
            candidates: Vec::new(),
        }
    );
    // Defined twice where it is bound: unclear, never moved.
    write("scripts/player.gd", "MOVE_SPEED = 1\nMOVE_SPEED = 2\n");
    write("scripts/tuning.gd", "const MOVE_SPEED = 120\n");
    assert_eq!(
        stand(),
        Standing::Broken {
            why: "is defined 2 times in scripts/player.gd, so which one is bound is unclear"
                .to_owned(),
            candidates: vec![moved],
        }
    );
}
