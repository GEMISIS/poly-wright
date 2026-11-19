//! Tests for the described components and which of them show what.

use serde_json::{Map, json};

use super::super::shown::COMPONENTS;
use super::*;

fn file(accepts: &[&str], contract: Option<&str>) -> DataType {
    DataType::File {
        accepts: accepts
            .iter()
            .map(|pattern| (*pattern).to_owned())
            .collect(),
        many: false,
        contract: contract.map(str::to_owned),
        spec: Map::new(),
    }
}

fn ids(data: &DataType) -> Vec<&'static str> {
    candidates(data).into_iter().map(|info| info.id).collect()
}

fn shown(component: &str, options: serde_json::Value) -> Shown {
    Shown {
        component: component.to_owned(),
        options: options.as_object().cloned().unwrap_or_default(),
    }
}

#[test]
fn every_component_that_is_drawn_is_described_once_and_in_full() {
    let drawn: Vec<&str> = COMPONENTS.iter().map(|(id, _)| *id).collect();
    let described: Vec<&str> = DESCRIBED.iter().map(|info| info.id).collect();
    for id in &drawn {
        assert_eq!(
            described.iter().filter(|known| known == &id).count(),
            1,
            "{id} is described once"
        );
    }
    assert_eq!(drawn.len(), described.len());
    for info in &DESCRIBED {
        for (what, text) in [
            ("shows", info.shows),
            ("use_for", info.use_for),
            ("not_for", info.not_for),
            ("empty", info.empty),
        ] {
            assert!(text.len() > 6, "{} says its {what}", info.id);
        }
        for option in info.options {
            assert!(
                option.about.len() > 6,
                "{}'s {} says what it does",
                info.id,
                option.name
            );
        }
    }
    assert_eq!(component("text.doc").unwrap().options[0].name, "format");
    assert_eq!(component("nothing"), None);
}

#[test]
fn every_shape_of_data_has_a_component_and_the_default_comes_first() {
    assert_eq!(ids(&DataType::ShortText), ["text.line"]);
    assert_eq!(
        ids(&DataType::LongText),
        ["text.area", "text.doc", "text.code", "text.diagram"]
    );
    assert_eq!(ids(&DataType::Number { whole: true }), ["number"]);
    assert_eq!(ids(&DataType::Toggle), ["toggle"]);
    assert_eq!(ids(&DataType::Choice { values: vec![] }), ["choice"]);
    assert_eq!(ids(&DataType::Tags { values: vec![] }), ["tags"]);
    assert_eq!(ids(&DataType::TextList), ["text.list"]);
    let link = DataType::Link {
        kind: None,
        many: false,
    };
    assert_eq!(ids(&link), ["link"]);
    assert_eq!(ids(&DataType::Rows), ["rows"]);
    assert_eq!(ids(&DataType::Data), ["data"]);
    assert_eq!(ids(&file(&["image/png"], None)), ["image", "file"]);
    assert_eq!(
        ids(&file(&["image/*"], Some("sprite_animation@1"))),
        ["image.frames", "image", "file"]
    );
    assert_eq!(
        ids(&file(&["image/*"], Some("tile_sheet@1"))),
        ["image.tiles", "image", "file"]
    );
    assert_eq!(
        ids(&file(&["application/json"], Some("tile_map@1"))),
        ["grid", "file"]
    );
    assert_eq!(ids(&file(&["audio/*"], None)), ["audio", "file"]);
    assert_eq!(ids(&file(&["video/mp4"], None)), ["video", "file"]);
    assert_eq!(
        ids(&file(&["model/gltf-binary"], None)),
        ["model3d", "file"]
    );
    // A type nobody thought of, any type, and none at all still show.
    assert_eq!(ids(&file(&["application/x-new-thing"], None)), ["file"]);
    assert_eq!(ids(&file(&["*/*"], None)), ["file"]);
    assert_eq!(ids(&file(&[], None)), ["file"]);
}

#[test]
fn a_choice_is_held_to_what_can_show_the_data_and_to_the_component_s_options() {
    let long = DataType::LongText;
    assert_eq!(check(&long, &shown("text.area", json!({}))), Ok(()));
    assert_eq!(
        check(&long, &shown("text.doc", json!({"format": "screenplay"}))),
        Ok(())
    );
    assert_eq!(
        check(&long, &shown("text.code", json!({"language": "rust"}))),
        Ok(())
    );
    assert_eq!(
        check(&long, &shown("image", json!({}))).unwrap_err(),
        "\"image\" can't show a long text; use one of: text.area, text.doc, text.code, \
         text.diagram"
    );
    assert_eq!(
        check(&long, &shown("text.doc", json!({"size": "big"}))).unwrap_err(),
        "text.doc has no option \"size\"; it takes: format"
    );
    assert_eq!(
        check(&long, &shown("text.area", json!({"format": "plain"}))).unwrap_err(),
        "text.area takes no options; leave out \"format\""
    );
    for bad in [json!("opera"), json!(3), json!(null)] {
        assert_eq!(
            check(&long, &shown("text.doc", json!({"format": bad}))).unwrap_err(),
            "text.doc's format is one of: markdown, plain, screenplay"
        );
    }
}

#[test]
fn the_candidates_read_as_lines_a_model_can_choose_from() {
    let text = candidates_text(&DataType::LongText);
    assert!(
        text.starts_with("- text.area: A few lines of plain text, in the item's form. Use for: "),
        "{text}"
    );
    assert!(
        text.contains(
            "\n  Option format: How the text is laid out when read. One of: markdown, plain, \
             screenplay."
        ),
        "{text}"
    );
    assert!(
        text.contains("\n  Option language: The language it is written in"),
        "{text}"
    );
    assert_eq!(
        text.lines().filter(|line| line.starts_with("- ")).count(),
        4
    );

    let all = choices_text();
    assert!(all.starts_with("A long text is shown by one of:\n- text.area"));
    assert!(all.contains("A image file held to tile_sheet@1 is shown by one of:\n- image.tiles"));
    assert!(all.contains("A video file is shown by one of:\n- video"));
    assert!(!all.ends_with('\n'));
}
