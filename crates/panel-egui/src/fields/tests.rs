use serde_json::{Map, json};

use super::*;

fn by_key(fields: &[Field], key: &str) -> Field {
    fields.iter().find(|f| f.key == key).unwrap().clone()
}

#[test]
fn each_schema_property_becomes_the_field_that_edits_it() {
    let fields = from_schema(&json!({
        "type": "object",
        "required": ["age", "name", "ghost"],
        "x-order": ["age"],
        "properties": {
            "zeta": {"type": "boolean"},
            "age": {"type": "integer", "minimum": 0, "maximum": 120},
            "name": {"type": "string", "title": "Full name", "description": "As on the card"},
            "mood": {"enum": ["calm", "wild"]},
            "tags": {"type": "array", "items": {"enum": ["a", "b"]}},
            "friends": {"type": "array", "items": {"type": "string", "format": "ref:person"}},
            "best": {"type": "string", "format": "ref:person", "x-link": true,
                     "x-where": {"role": ["lead", "reviewer"]},
                     "x-where-problem": "This link picks by role boss"},
            "notes": {"type": "array", "items": {"type": "string"}},
            "ratio": {"type": "number", "format": "unit:kg"},
            "blob": {"type": "array", "items": {"type": "object"}},
            "weird": {"type": "null"},
            "odd": {"type": "string", "format": 5},
            "address": {"type": "object", "properties": {
                "city": {"type": "string"},
                "deep": {"type": "object", "properties": {"x": {"type": "string"}}}
            }}
        }
    }));
    let keys: Vec<&str> = fields.iter().map(|f| f.key.as_str()).collect();
    // x-order first, then required, then the rest by name.
    assert_eq!(&keys[..2], ["age", "name"]);
    assert_eq!(by_key(&fields, "age").kind, FieldKind::Integer);
    assert_eq!(by_key(&fields, "age").min, Some(0.0));
    assert_eq!(by_key(&fields, "age").max, Some(120.0));
    let name = by_key(&fields, "name");
    assert_eq!(name.label, "Full name");
    assert_eq!(name.help.as_deref(), Some("As on the card"));
    assert_eq!(name.kind, FieldKind::Text);
    assert_eq!(name.pointer, "/name");
    assert_eq!(
        by_key(&fields, "mood").kind,
        FieldKind::Choice(vec![json!("calm"), json!("wild")])
    );
    assert_eq!(
        by_key(&fields, "tags").kind,
        FieldKind::Chips(vec![json!("a"), json!("b")])
    );
    assert_eq!(
        by_key(&fields, "friends").kind,
        FieldKind::Item {
            kind: "person".into(),
            many: true,
            link: false,
            filter: Map::new(),
            problem: None,
        }
    );
    assert_eq!(
        by_key(&fields, "best").kind,
        FieldKind::Item {
            kind: "person".into(),
            many: false,
            link: true,
            filter: json!({"role": ["lead", "reviewer"]})
                .as_object()
                .unwrap()
                .clone(),
            problem: Some("This link picks by role boss".into()),
        }
    );
    assert_eq!(by_key(&fields, "notes").kind, FieldKind::Strings);
    assert_eq!(by_key(&fields, "zeta").kind, FieldKind::Bool);
    assert_eq!(by_key(&fields, "ratio").kind, FieldKind::Number);
    assert_eq!(by_key(&fields, "ratio").unit.as_deref(), Some("kg"));
    assert_eq!(by_key(&fields, "blob").kind, FieldKind::Unsupported);
    assert_eq!(by_key(&fields, "weird").kind, FieldKind::Unsupported);
    let FieldKind::Object(children) = by_key(&fields, "address").kind else {
        panic!("an object field");
    };
    assert_eq!(children[0].pointer, "/address/city");
    // Only one level of nesting is edited.
    assert_eq!(by_key(&children, "deep").kind, FieldKind::Unsupported);
}

#[test]
fn prose_and_sliders_are_asked_for() {
    let fields = from_schema(&json!({"properties": {
        "a": {"type": "string", "format": "textarea"},
        "b": {"type": "string", "x-multiline": true},
        "c": {"type": "string", "maxLength": 500},
        "d": {"type": "string", "maxLength": 20},
        "e": {"type": "number", "minimum": 0, "maximum": 1, "x-widget": "slider"},
        "f": {"type": "number", "minimum": 0, "x-widget": "slider"},
        "g": {"type": "number", "minimum": 2, "maximum": 2, "x-widget": "slider"},
        "h": {"type": "number", "minimum": 0, "maximum": 1}
    }}));
    let multiline: Vec<bool> = fields.iter().map(|f| f.multiline).collect();
    assert_eq!(multiline[..4], [true, true, true, false]);
    let sliders: Vec<bool> = fields.iter().map(|f| f.slider).collect();
    assert_eq!(sliders[4..], [true, false, false, false]);
}

#[test]
fn an_item_with_no_schema_gets_fields_from_its_values() {
    let mut values = Map::new();
    values.insert("name".into(), json!("Hero"));
    values.insert("note".into(), json!("a\nb"));
    values.insert("hp".into(), json!(3));
    values.insert("alive".into(), json!(true));
    values.insert("tags".into(), json!(["x"]));
    values.insert("nested".into(), json!({"a": 1}));
    values.insert("mixed".into(), json!([1, "x"]));
    let fields = from_values(&values);
    assert_eq!(by_key(&fields, "name").kind, FieldKind::Text);
    assert!(!by_key(&fields, "name").multiline);
    assert!(by_key(&fields, "note").multiline);
    assert_eq!(by_key(&fields, "hp").kind, FieldKind::Number);
    assert_eq!(by_key(&fields, "alive").kind, FieldKind::Bool);
    assert_eq!(by_key(&fields, "tags").kind, FieldKind::Strings);
    assert_eq!(by_key(&fields, "nested").kind, FieldKind::Unsupported);
    assert_eq!(by_key(&fields, "mixed").kind, FieldKind::Unsupported);
    assert_eq!(by_key(&fields, "alive").label, "Alive");
}

#[test]
fn slider_steps_are_powers_of_ten() {
    assert_eq!(slider_step(0.0, 1.0), 0.01);
    assert_eq!(slider_step(0.0, 100.0), 1.0);
    assert_eq!(slider_step(0.0, 10.0), 0.1);
}

#[test]
fn lookup_follows_a_pointer_into_the_fields() {
    let mut fields = Map::new();
    fields.insert("a".into(), json!({"b": {"c": 5}}));
    assert_eq!(lookup(&fields, "/a/b/c"), Some(&json!(5)));
    assert_eq!(lookup(&fields, "/a"), Some(&json!({"b": {"c": 5}})));
    assert_eq!(lookup(&fields, "/a/x"), None);
    assert_eq!(lookup(&fields, "/z"), None);
    assert_eq!(lookup(&fields, "a"), None);
    assert_eq!(lookup(&fields, ""), None);
}

#[test]
fn values_read_as_text_a_person_would() {
    assert_eq!(json_text(&json!("hi")), "hi");
    assert_eq!(json_text(&json!(null)), "");
    assert_eq!(json_text(&json!(["a", "b"])), "a, b");
    assert_eq!(json_text(&json!([1, 2])), "[1,2]");
    assert_eq!(json_text(&json!([])), "[]");
    assert_eq!(json_text(&json!({"a": 1})), "{\"a\":1}");
    assert_eq!(json_text(&json!(3)), "3");
    assert_eq!(json_text(&json!(true)), "true");
}

#[test]
fn numbers_are_integers_when_they_are_whole() {
    assert_eq!(number_json(3.0), json!(3));
    assert_eq!(number_json(-2.0), json!(-2));
    assert_eq!(number_json(2.5), json!(2.5));
    assert_eq!(number_json(f64::NAN), json!(null));
    assert_eq!(number_json(1.0e20), json!(1.0e20));
}

#[test]
fn a_list_of_simple_objects_is_rows_and_anything_deeper_is_not() {
    // Live run 2026-11-10: a tile sheet's tiles, each a name, a shape and
    // a look.
    let fields = from_schema(&json!({"properties": {
        "tiles": {"type": "array", "description": "In sheet order", "items": {
            "type": "object", "title": "Tile",
            "required": ["name", "shape"],
            "properties": {
                "look": {"type": "string", "description": "In a sentence"},
                "shape": {"enum": ["fill", "subject"]},
                "name": {"type": "string"}
            }
        }},
        "everything": {"type": "array", "items": {"type": "object", "properties": {
            "a": {"type": "string"}, "b": {"enum": [1]}, "c": {"type": "number"},
            "d": {"type": "integer"}, "e": {"type": "boolean"},
            "f": {"type": "array", "items": {"type": "string"}},
            "g": {"type": "array", "items": {"enum": ["x"]}}
        }}},
        "nested": {"type": "array", "items": {"type": "object", "properties": {
            "inner": {"type": "object", "properties": {"x": {"type": "string"}}}
        }}},
        "linked": {"type": "array", "items": {"type": "object", "properties": {
            "who": {"type": "string", "format": "ref:person"}
        }}},
        "numbers": {"type": "array", "items": {"type": "integer"}},
        "untyped": {"type": "array", "items": {"properties": {"x": {"type": "string"}}}}
    }}));
    let tiles = by_key(&fields, "tiles");
    assert_eq!(tiles.help.as_deref(), Some("In sheet order"));
    assert_eq!(tiles.each.as_deref(), Some("Tile"));
    let FieldKind::Rows(columns) = tiles.kind else {
        panic!("rows");
    };
    let keys: Vec<&str> = columns.iter().map(|c| c.key.as_str()).collect();
    assert_eq!(keys, ["name", "shape", "look"]);
    assert_eq!(columns[0].pointer, "/name");
    assert!(columns[0].required && columns[1].required && !columns[2].required);
    assert_eq!(columns[2].help.as_deref(), Some("In a sentence"));
    let FieldKind::Rows(columns) = by_key(&fields, "everything").kind else {
        panic!("rows");
    };
    assert_eq!(columns.len(), 7);
    for key in ["nested", "linked", "numbers", "untyped"] {
        assert_eq!(by_key(&fields, key).kind, FieldKind::Unsupported, "{key}");
    }
}

#[test]
fn only_simple_kinds_are_cells() {
    let item = FieldKind::Item {
        kind: "x".into(),
        many: false,
        link: false,
        filter: Map::new(),
        problem: None,
    };
    for kind in [
        item,
        FieldKind::Object(Vec::new()),
        FieldKind::Rows(Vec::new()),
        FieldKind::Unsupported,
    ] {
        assert!(!kind.is_cell(), "{kind:?}");
    }
    assert!(FieldKind::Chips(Vec::new()).is_cell());
}

#[test]
fn a_rows_name_is_its_items_title_or_a_plain_plural_less_its_s() {
    assert_eq!(row_noun("Tiles", None).as_deref(), Some("tile"));
    assert_eq!(row_noun("Whatever", Some("Tile")).as_deref(), Some("tile"));
    // Never a wrong word: "Status" is no "statu", nor "Movies" a "movy".
    for label in [
        "Status",
        "Glass",
        "Axis",
        "Series",
        "Movies",
        "Entities",
        "Boxes",
        "Batches",
        "Wishes",
        "Houses",
        "Data",
        "Tiles to draw",
    ] {
        assert_eq!(row_noun(label, None), None, "{label}");
    }
    assert_eq!(count_rows(3, "Tiles", None), "3 tiles");
    assert_eq!(count_rows(1, "Tiles", None), "1 tile");
    assert_eq!(count_rows(3, "Tiles to draw", None), "3 Tiles to draw");
    assert_eq!(count_rows(2, "Cast", Some("Person")), "2 persons");
    assert_eq!(count_of(0, "entity"), "0 entities");
}

#[test]
fn a_list_of_objects_in_a_nested_object_stays_read_only() {
    let fields = from_schema(
        &json!({"properties": {"home": {"type": "object", "properties": {
            "rooms": {"type": "array", "items": {"type": "object",
                "properties": {"name": {"type": "string"}}}}
        }}}}),
    );
    let FieldKind::Object(children) = &fields[0].kind else {
        panic!("an object");
    };
    assert_eq!(children[0].kind, FieldKind::Unsupported);
}

#[test]
fn a_field_carries_its_piece_s_hint() {
    let fields = from_schema(&json!({
        "type": "object",
        "properties": {
            "script": {"type": "string"},
            "act": {"type": "string"},
            "home": {"type": "object", "properties": {"city": {"type": "string"}}}
        },
        "x-pieces": {
            "script": {"hint": "Write the scene"},
            "act": {"shown": {"component": "text.line"}},
            "city": {"hint": "Not a piece of the kind"}
        }
    }));
    assert_eq!(
        by_key(&fields, "script").hint.as_deref(),
        Some("Write the scene")
    );
    assert_eq!(by_key(&fields, "act").hint, None);
    // A nested object's fields are no pieces: only the kind's own are.
    let FieldKind::Object(inner) = by_key(&fields, "home").kind else {
        panic!("home is an object");
    };
    assert_eq!(inner[0].hint, None);
    let guessed = from_values(json!({"script": ""}).as_object().unwrap());
    assert_eq!(guessed[0].hint, None);
}

#[test]
fn a_field_is_drawn_as_the_component_its_piece_chose() {
    let schema = json!({
        "type": "object",
        "properties": {
            "name": {"type": "string"},
            "summary": {"type": "string", "format": "textarea"},
            "count": {"type": "number"}
        }
    });
    let chosen = |shown: Option<serde_json::Value>| {
        let mut fields = from_schema(&schema);
        choose(&mut fields, shown.as_ref());
        fields
    };
    // Told nothing, or something that is no list of choices, a field is
    // what its schema says.
    for told in [None, Some(json!("text.area")), Some(json!({}))] {
        let fields = chosen(told);
        assert!(!by_key(&fields, "name").multiline);
        assert!(by_key(&fields, "summary").multiline);
        assert_eq!(by_key(&fields, "name").shown, None);
        assert_eq!(by_key(&fields, "name").option("rows"), None);
    }
    // Text is a line or a box by the component chosen, whatever its
    // schema would get; the component's options are kept for its control.
    let fields = chosen(Some(json!({
        "name": {"component": "text.area", "options": {"rows": 3}},
        "summary": {"component": "text.line"},
        "count": {"component": "text.area"},
        "ghost": {"component": "text.area"}
    })));
    let name = by_key(&fields, "name");
    assert!(name.multiline);
    assert_eq!(name.option("rows"), Some(&json!(3)));
    assert_eq!(name.option("columns"), None);
    assert!(!by_key(&fields, "summary").multiline);
    // A number is no box of text, whatever it chose.
    let count = by_key(&fields, "count");
    assert_eq!((count.kind, count.multiline), (FieldKind::Number, false));
    // A choice that is no component a form draws, or no choice at all,
    // leaves the field to its schema.
    let fields = chosen(Some(json!({
        "name": {"component": "audio"},
        "summary": 5
    })));
    assert_eq!(by_key(&fields, "name").shown, None);
    assert!(by_key(&fields, "summary").multiline);
}

#[test]
fn a_string_is_a_date_a_color_or_a_web_address_by_its_format() {
    let fields = from_schema(&json!({
        "type": "object",
        "properties": {
            "day": {"type": "string", "format": "date"},
            "at": {"type": "string", "format": "date-time"},
            "accent": {"type": "string", "format": "color"},
            "page": {"type": "string", "format": "uri"},
            "email": {"type": "string", "format": "email"},
            "rows": {"type": "array", "items": {"type": "object", "properties": {
                "due": {"type": "string", "format": "date"},
                "tint": {"type": "string", "format": "color"},
                "source": {"type": "string", "format": "uri"}
            }}}
        }
    }));
    assert_eq!(by_key(&fields, "day").kind, FieldKind::Date { time: false });
    assert_eq!(by_key(&fields, "at").kind, FieldKind::Date { time: true });
    assert_eq!(by_key(&fields, "accent").kind, FieldKind::Color);
    assert_eq!(by_key(&fields, "page").kind, FieldKind::Url);
    assert_eq!(by_key(&fields, "email").kind, FieldKind::Text);
    // Each is edited in a cell, so a list of records with them is rows.
    let FieldKind::Rows(columns) = by_key(&fields, "rows").kind else {
        unreachable!()
    };
    let kinds: Vec<FieldKind> = columns.into_iter().map(|column| column.kind).collect();
    assert_eq!(
        kinds,
        [
            FieldKind::Date { time: false },
            FieldKind::Url,
            FieldKind::Color
        ]
    );
}
