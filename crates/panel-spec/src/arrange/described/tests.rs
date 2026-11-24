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
    let pieces: Vec<&str> = grouped(Group::Piece).iter().map(|info| info.id).collect();
    for id in &drawn {
        assert_eq!(
            pieces.iter().filter(|known| known == &id).count(),
            1,
            "{id} is described once"
        );
    }
    assert_eq!(drawn.len(), pieces.len());
    let all: Vec<&ComponentInfo> = described().collect();
    assert_eq!(all.len(), 34);
    for info in &all {
        let same = all.iter().filter(|other| other.id == info.id).count();
        assert_eq!(same, 1, "{} is described once", info.id);
        for (what, text) in [
            ("shows", info.shows),
            ("use_for", info.use_for),
            ("not_for", info.not_for),
            ("empty", info.empty),
        ] {
            assert!(text.len() > 6, "{} says its {what}", info.id);
            assert!(text.ends_with(['.', '"']), "{}'s {what} ends", info.id);
        }
        for option in info.options {
            assert!(
                option.about.len() > 6,
                "{}'s {} says what it does",
                info.id,
                option.name
            );
            // Only an option that is one of a set has the set.
            assert_eq!(
                option.kind == OptionKind::Choice,
                !option.choices.is_empty(),
                "{}'s {}",
                info.id,
                option.name
            );
        }
        // A piece's component says what data it shows; nothing else does.
        assert_eq!(
            info.group == Group::Piece,
            !info.takes.is_empty(),
            "{}",
            info.id
        );
    }
    assert_eq!(component("text.doc").unwrap().options[0].name, "format");
    assert_eq!(
        component("text.doc").unwrap().options[0].default,
        "markdown"
    );
    assert_eq!(component("table").unwrap().group, Group::Many);
    assert!(component("form").unwrap().edits && !component("image").unwrap().edits);
    assert_eq!(component("nothing"), None);
}

#[test]
fn the_words_of_an_arrangement_are_the_described_components_of_each_group() {
    let ids = |group| -> Vec<&str> { grouped(group).iter().map(|info| info.id).collect() };
    assert_eq!(
        ids(Group::Many),
        ["table", "gallery", "tree", "timeline", "graph"]
    );
    assert_eq!(ids(Group::Many), crate::arrange::list_ways());
    assert_eq!(ids(Group::One), ["form", "card"]);
    assert_eq!(ids(Group::One), crate::arrange::item_ways());
    assert_eq!(ids(Group::Action), ["make", "command", "new"]);
    assert_eq!(ids(Group::Project), ["live", "web", "history"]);
    assert_eq!(ids(Group::Piece).len(), 21);
    // What draws them, each once.
    let drawn = drawn();
    assert_eq!(drawn.len(), 22);
    assert!(drawn.windows(2).all(|pair| pair[0] < pair[1]), "{drawn:?}");
    assert!(drawn.contains(&"view.field_grid") && drawn.contains(&"ctl.create"));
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
    // A contract a component takes decides alone, whatever type the slot
    // says, with or without its version.
    assert_eq!(
        ids(&file(&["application/json"], Some("sprite_animation@1"))),
        ["image.frames", "image", "file"]
    );
    assert_eq!(
        ids(&file(&[], Some("tile_sheet"))),
        ["image.tiles", "image", "file"]
    );
    assert_eq!(
        ids(&file(&["image/*"], Some("tile_map@2"))),
        ["grid", "file"]
    );
    // Any other contract leaves it to the type.
    assert_eq!(
        ids(&file(&["image/png"], Some("values@1"))),
        ["image", "file"]
    );
    assert_eq!(ids(&file(&["text/csv"], Some("values@1"))), ["file"]);
    let links = DataType::Link {
        kind: Some("note".to_owned()),
        many: true,
    };
    assert_eq!(ids(&links), ["link"]);
    assert_eq!(ids(&DataType::Number { whole: false }), ["number"]);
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

#[test]
fn the_components_of_a_group_read_under_what_the_group_is() {
    let text = components_text(&BUILDER_GROUPS);
    assert!(
        text.starts_with(
            "Many items, a list's `as`:\n- table: Items as rows, their pieces as columns. Use for: "
        ),
        "{text}"
    );
    assert!(text.contains("\n  Option show: The pieces shown as columns, in order."));
    for heading in [
        "\nOne item's plain values, an item's `as`:\n- form: ",
        "\nButtons:\n- make: ",
        "\nThe project itself, each an area of its own:\n- live: ",
    ] {
        assert!(text.contains(heading), "{heading} in {text}");
    }
    // A piece's components are no choice of an arrangement's.
    assert!(!text.contains("- text.doc") && !text.ends_with('\n'));
    assert_eq!(
        text.lines().filter(|line| line.starts_with("- ")).count(),
        13
    );
    let pieces = components_text(&[Group::Piece]);
    assert!(
        pieces.starts_with(
            "A piece is shown by one of (already chosen for each piece):\n- text.line: "
        )
    );
    assert_eq!(
        pieces.lines().filter(|line| line.starts_with("- ")).count(),
        21
    );
    assert_eq!(components_text(&[]), "");
}
