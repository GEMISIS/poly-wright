//! Tests for a kind's pieces as its fields schema declares them.

use serde_json::json;

use super::*;

fn schema() -> Value {
    json!({
        "type": "object",
        "required": ["name", "gone"],
        "properties": {
            "summary": {"type": "string", "format": "textarea", "description": "What happens."},
            "name": {"type": "string", "title": "Title"},
            "act": {"enum": ["setup", null, 3]},
            "order": {"type": "integer"},
            "weight": {"type": "number"},
            "done": {"type": "boolean"},
            "moods": {"type": "array", "items": {"enum": ["dark", "light"]}},
            "notes": {"type": "array", "items": {"type": "string"}},
            "cast": {"type": "array", "items": {"type": "string", "format": "ref:character"}},
            "lead": {"type": "string", "format": "ref:character"},
            "anything": {"type": "string", "format": "ref:"},
            "tiles": {"type": "array", "items": {"type": "object"}},
            "matrix": {"type": "array", "items": {"type": "array"}},
            "loose": {"type": "array"},
            "blob": {"type": "object"},
            "long": {"type": "string", "maxLength": 400},
            "short": {"type": "string", "maxLength": 40},
            "prose": {"type": "string", "x-multiline": true},
            "beat": {"type": "string", "format": "ref:beat", "x-link": true},
        },
        "x-order": ["summary", 4, "name"],
        "x-pieces": {
            "summary": {"hint": "One or two sentences."},
            "name": {"shown": {"component": "text.line"}},
            "act": 7,
        },
    })
}

fn piece<'a>(pieces: &'a [Piece], name: &str) -> &'a Piece {
    pieces.iter().find(|piece| piece.name == name).unwrap()
}

#[test]
fn a_schema_declares_one_piece_per_field_required_first() {
    let pieces = field_pieces(Some(&schema()));
    let names: Vec<&str> = pieces.iter().map(|piece| piece.name.as_str()).collect();
    assert_eq!(names[0], "name");
    assert!(
        !names.contains(&"beat"),
        "a link is the kind's, not a field"
    );
    assert!(!names.contains(&"gone"));
    assert_eq!(names.len(), 18);
    assert!(
        pieces
            .iter()
            .all(|piece| piece.source == PieceSource::Field)
    );
}

#[test]
fn each_field_has_the_shape_of_its_data() {
    let pieces = field_pieces(Some(&schema()));
    let data = |name: &str| piece(&pieces, name).data.clone();
    assert_eq!(data("summary"), DataType::LongText);
    assert_eq!(data("long"), DataType::LongText);
    assert_eq!(data("prose"), DataType::LongText);
    assert_eq!(data("short"), DataType::ShortText);
    assert_eq!(data("name"), DataType::ShortText);
    assert_eq!(
        data("act"),
        DataType::Choice {
            values: vec!["setup".to_owned(), "3".to_owned()]
        }
    );
    assert_eq!(data("order"), DataType::Number { whole: true });
    assert_eq!(data("weight"), DataType::Number { whole: false });
    assert_eq!(data("done"), DataType::Toggle);
    assert_eq!(
        data("moods"),
        DataType::Tags {
            values: vec!["dark".to_owned(), "light".to_owned()]
        }
    );
    assert_eq!(data("notes"), DataType::TextList);
    assert_eq!(
        data("cast"),
        DataType::Link {
            kind: Some("character".to_owned()),
            many: true
        }
    );
    assert_eq!(
        data("lead"),
        DataType::Link {
            kind: Some("character".to_owned()),
            many: false
        }
    );
    assert_eq!(
        data("anything"),
        DataType::Link {
            kind: None,
            many: false
        }
    );
    assert_eq!(data("tiles"), DataType::Rows);
    assert_eq!(data("matrix"), DataType::Data);
    assert_eq!(data("loose"), DataType::Data);
    assert_eq!(data("blob"), DataType::Data);
}

#[test]
fn a_piece_carries_its_label_description_and_note() {
    let pieces = field_pieces(Some(&schema()));
    let summary = piece(&pieces, "summary");
    assert_eq!(summary.label, "Summary");
    assert_eq!(summary.description, "What happens.");
    assert_eq!(summary.hint.as_deref(), Some("One or two sentences."));
    assert_eq!(summary.shown, None);
    let name = piece(&pieces, "name");
    assert_eq!(name.label, "Title");
    assert_eq!(name.shown.as_ref().unwrap().component, "text.line");
    assert_eq!(piece(&pieces, "act").hint, None);
}

#[test]
fn no_schema_or_no_properties_declares_nothing() {
    assert!(field_pieces(None).is_empty());
    assert!(field_pieces(Some(&json!({"type": "object"}))).is_empty());
    assert!(notes(None).is_empty());
    assert!(notes(Some(&json!({"x-pieces": []}))).is_empty());
    assert!(listed_order(None).is_empty());
}

#[test]
fn the_listed_order_is_the_names_it_lists() {
    assert_eq!(listed_order(Some(&schema())), ["summary", "name"]);
}

fn object(value: Value) -> Map<String, Value> {
    value.as_object().unwrap().clone()
}

#[test]
fn a_note_is_set_changed_and_taken_out() {
    let mut schema = object(json!({"type": "object"}));
    let read = |schema: &Map<String, Value>| notes(Some(&Value::Object(schema.clone())));
    let hint = Note {
        hint: Some("Write the scene.".to_owned()),
        shown: None,
    };
    set_note(&mut schema, "screenplay", &hint);
    assert_eq!(read(&schema)["screenplay"], hint);

    let shown = Note {
        hint: None,
        shown: Some(Shown {
            component: "text.doc".to_owned(),
            options: object(json!({"format": "screenplay"})),
        }),
    };
    set_note(&mut schema, "screenplay", &shown);
    set_note(&mut schema, "summary", &hint);
    assert_eq!(read(&schema)["screenplay"], shown);
    assert_eq!(read(&schema).len(), 2);

    set_note(&mut schema, "screenplay", &Note::default());
    assert_eq!(read(&schema).len(), 1);
    set_note(&mut schema, "summary", &Note::default());
    assert_eq!(schema, object(json!({"type": "object"})));
}

#[test]
fn a_note_replaces_an_annotation_that_is_not_one() {
    let mut schema = object(json!({"x-pieces": "nonsense"}));
    let note = Note {
        hint: Some("x".to_owned()),
        shown: None,
    };
    set_note(&mut schema, "a", &note);
    assert_eq!(notes(Some(&Value::Object(schema)))["a"], note);
}

#[test]
fn a_data_type_says_what_it_is() {
    let file = |accepts: &[&str], many| DataType::File {
        accepts: accepts
            .iter()
            .map(|pattern| (*pattern).to_owned())
            .collect(),
        many,
        contract: None,
        spec: Map::new(),
    };
    let said: Vec<String> = [
        DataType::ShortText,
        DataType::LongText,
        DataType::Number { whole: true },
        DataType::Number { whole: false },
        DataType::Toggle,
        DataType::Choice { values: vec![] },
        DataType::Tags { values: vec![] },
        DataType::TextList,
        DataType::Link {
            kind: None,
            many: true,
        },
        DataType::Link {
            kind: None,
            many: false,
        },
        DataType::Rows,
        DataType::Data,
        DataType::Date { time: false },
        DataType::Date { time: true },
        DataType::Color,
        DataType::Url,
        file(&["image/png", "image/*"], false),
        file(&["audio/*"], true),
        file(&["image/*", "video/*"], false),
        file(&["*/*"], false),
        file(&[], false),
    ]
    .iter()
    .map(DataType::said)
    .collect();
    assert_eq!(
        said,
        [
            "short text",
            "long text",
            "whole number",
            "number",
            "yes or no",
            "choice",
            "tags",
            "list of lines",
            "links",
            "link",
            "rows",
            "data",
            "date",
            "date and time",
            "color",
            "web address",
            "image file",
            "audio files",
            "any file",
            "any file",
            "any file",
        ]
    );
}

#[test]
fn a_piece_is_built_described_and_noted() {
    let piece = Piece::new("shot_notes", DataType::LongText, PieceSource::Part)
        .described("Camera notes.")
        .noted(None);
    assert_eq!(piece.label, "Shot notes");
    assert_eq!(piece.description, "Camera notes.");
    assert_eq!(piece.hint, None);
    let text = serde_json::to_value(&piece).unwrap();
    assert_eq!(text["data"]["type"], "long_text");
    assert_eq!(text["source"], "part");
    assert!(Note::default().is_empty());
}

#[test]
fn a_string_s_format_says_it_is_a_day_a_color_or_a_web_address() {
    let held = |format: &str| data_type(&json!({"type": "string", "format": format}));
    assert_eq!(held("date"), DataType::Date { time: false });
    assert_eq!(held("date-time"), DataType::Date { time: true });
    assert_eq!(held("color"), DataType::Color);
    assert_eq!(held("uri"), DataType::Url);
    // Each is written with the format it is read by, and no other data is.
    for (format, data) in FORMATS {
        assert_eq!(format_of(&data), Some(format));
        assert_eq!(held(format), data);
    }
    assert_eq!(format_of(&DataType::ShortText), None);
    // Any other format is text, long when it says so; a ref is a link
    // whatever else it says.
    assert_eq!(held("email"), DataType::ShortText);
    assert_eq!(held("textarea"), DataType::LongText);
    assert_eq!(
        data_type(&json!({"type": "string", "format": 5})),
        DataType::ShortText
    );
    // Only a string is read by its format.
    assert_eq!(
        data_type(&json!({"type": "number", "format": "date"})),
        DataType::Number { whole: false }
    );
}
