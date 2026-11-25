//! Tests for reading a decision model's answer.

use serde_json::json;

use super::*;
use crate::piece::PieceSource;

fn shown(component: &str, options: Value) -> Shown {
    Shown {
        component: component.to_owned(),
        options: options.as_object().cloned().unwrap_or_default(),
    }
}

fn image() -> DataType {
    DataType::File {
        accepts: vec!["image/*".to_owned()],
        many: false,
        contract: None,
        spec: Map::new(),
    }
}

#[test]
fn a_piece_is_undecided_only_with_a_choice_nobody_made() {
    let text = Piece::new("script", DataType::LongText, PieceSource::Field);
    assert!(undecided(&text));
    let mut chosen = text.clone();
    chosen.shown = Some(general(&DataType::LongText));
    assert!(!undecided(&chosen));
    let only = Piece::new("done", DataType::Toggle, PieceSource::Field);
    assert!(!undecided(&only));
    assert!(undecided(&Piece::new("art", image(), PieceSource::Part)));
}

#[test]
fn the_general_component_is_the_first_candidate() {
    assert_eq!(
        general(&DataType::LongText),
        shown("text.area", Value::Null)
    );
    assert_eq!(general(&image()), shown("image", Value::Null));
    assert_eq!(general(&DataType::Toggle), shown("toggle", Value::Null));
}

#[test]
fn a_sample_is_cut_to_its_bound_on_a_character() {
    assert_eq!(sample("  short  "), "short");
    let long = "é".repeat(SAMPLE_CHARS + 5);
    let cut = sample(&long);
    assert_eq!(cut.chars().count(), SAMPLE_CHARS + 3);
    assert!(cut.ends_with("..."));
    assert_eq!(sample(&"a".repeat(SAMPLE_CHARS)).len(), SAMPLE_CHARS);
}

#[test]
fn a_plain_answer_is_read_with_its_options_and_hint() {
    let reply = r#"{"component": "text.doc", "options": {"format": "screenplay"}, "hint": " Write the scene. "}"#;
    assert_eq!(
        read(&DataType::LongText, reply),
        Ok(Decision {
            shown: shown("text.doc", json!({"format": "screenplay"})),
            hint: Some("Write the scene.".to_owned()),
        })
    );
}

#[test]
fn an_answer_is_found_in_whatever_surrounds_it() {
    let fenced = "Sure {here}:\n```json\n{\"component\": \"text.code\", \"options\": \
                  {\"language\": \"rust\"}}\n```\nDone.";
    assert_eq!(
        read(&DataType::LongText, fenced),
        Ok(Decision {
            shown: shown("text.code", json!({"language": "rust"})),
            hint: None,
        })
    );
}

#[test]
fn options_left_out_or_null_are_no_options() {
    for reply in [
        r#"{"component": "text.area"}"#,
        r#"{"component": " text.area ", "options": null, "hint": "  "}"#,
        r#"{"component": "text.area", "options": {}, "hint": 3}"#,
    ] {
        assert_eq!(
            read(&DataType::LongText, reply),
            Ok(Decision {
                shown: shown("text.area", Value::Null),
                hint: None,
            }),
            "{reply}"
        );
    }
    let nulled = r#"{"component": "text.doc", "options": {"format": null}}"#;
    assert_eq!(
        read(&DataType::LongText, nulled).map(|decision| decision.shown),
        Ok(shown("text.doc", Value::Null))
    );
}

#[test]
fn a_long_hint_is_cut() {
    let reply = json!({"component": "text.area", "hint": "x".repeat(HINT_CHARS + 40)}).to_string();
    let hint = read(&DataType::LongText, &reply).unwrap().hint.unwrap();
    assert_eq!(hint.len(), HINT_CHARS + 3);
}

#[test]
fn an_answer_that_cannot_be_used_says_why() {
    let cases = [
        ("I would pick text.doc.", "the answer holds no JSON object"),
        ("[1, 2] {broken", "the answer holds no JSON object"),
        (r#"{"options": {}}"#, "the answer names no component"),
        (r#"{"component": 4}"#, "the answer names no component"),
        (
            r#"{"component": "text.doc", "options": "screenplay"}"#,
            "the answer's options are not an object",
        ),
    ];
    for (reply, why) in cases {
        assert_eq!(
            read(&DataType::LongText, reply),
            Err(why.to_owned()),
            "{reply}"
        );
    }
    let wrong = read(&DataType::LongText, r#"{"component": "image"}"#).unwrap_err();
    assert!(wrong.contains("can't show a long text"), "{wrong}");
    let option = read(
        &DataType::LongText,
        r#"{"component": "text.doc", "options": {"format": "comic"}}"#,
    )
    .unwrap_err();
    assert!(option.contains("format is one of"), "{option}");
    let unknown = read(
        &DataType::LongText,
        r#"{"component": "text.area", "options": {"rows": "3"}}"#,
    )
    .unwrap_err();
    assert!(unknown.contains("takes no options"), "{unknown}");
}

#[test]
fn the_instructions_ask_for_the_answer_that_is_read() {
    for word in ["component", "options", "hint", "JSON object"] {
        assert!(INSTRUCTIONS.contains(word), "{word}");
    }
}
