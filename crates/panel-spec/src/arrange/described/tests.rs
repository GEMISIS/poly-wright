//! Tests for the described components and which of them show what.

use serde_json::{Map, json};

use super::super::compile::{ITEM_VIEWS, LIST_VIEWS};
use super::super::shown::{COMPONENTS, Draw};
use super::super::{ArrangeAgent, ArrangeKind, ArrangeModel, Arrangement, compile};
use super::*;
use crate::catalog::Catalog;
use crate::piece::{Piece, PieceSource};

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
    assert_eq!(all.len(), 42);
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
        [
            "table", "gallery", "tree", "timeline", "graph", "board", "chart"
        ]
    );
    assert_eq!(ids(Group::Many), crate::arrange::list_ways());
    assert_eq!(ids(Group::One), ["form", "card"]);
    assert_eq!(ids(Group::One), crate::arrange::item_ways());
    assert_eq!(ids(Group::Action), ["make", "command", "new", "duplicate"]);
    assert_eq!(ids(Group::Project), ["live", "web", "history"]);
    assert_eq!(ids(Group::Piece).len(), 26);
    // What draws them, each once.
    let drawn = drawn();
    assert_eq!(drawn.len(), 28);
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
    // A day, a color and a web address each have the one component, so
    // nobody is asked which shows them.
    assert_eq!(ids(&DataType::Date { time: false }), ["date"]);
    assert_eq!(ids(&DataType::Date { time: true }), ["date"]);
    assert_eq!(ids(&DataType::Color), ["color"]);
    assert_eq!(ids(&DataType::Url), ["url"]);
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
    // A PDF is a document to read; any other paged type is a file.
    assert_eq!(ids(&file(&["application/pdf"], None)), ["document", "file"]);
    assert_eq!(ids(&file(&["application/epub+zip"], None)), ["file"]);
    // A file of rows is a table, by its type alone.
    assert_eq!(
        ids(&file(&["text/csv"], Some("values@1"))),
        ["table.file", "file"]
    );
    assert_eq!(
        ids(&file(&["text/tab-separated-values", "text/csv"], None)),
        ["table.file", "file"]
    );
    assert_eq!(ids(&file(&["text/plain", "text/csv"], None)), ["file"]);
    assert_eq!(
        ids(&file(&["text/csv"], Some("tile_map@1"))),
        ["grid", "file"]
    );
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
        "text.doc has no option \"size\"; it takes: format, rows"
    );
    assert_eq!(
        check(&long, &shown("text.area", json!({"format": "plain"}))).unwrap_err(),
        "text.area has no option \"format\"; it takes: rows"
    );
    assert_eq!(
        check(&DataType::Toggle, &shown("toggle", json!({"big": true}))).unwrap_err(),
        "toggle takes no options; leave out \"big\""
    );
    // A choice says how its values are offered, or leaves it to how many
    // there are.
    let choice = DataType::Choice { values: vec![] };
    for offered in ["segmented", "dropdown"] {
        assert_eq!(
            check(&choice, &shown("choice", json!({"as": offered}))),
            Ok(())
        );
    }
    assert_eq!(
        check(&choice, &shown("choice", json!({"as": "radio"}))).unwrap_err(),
        "choice's as is one of: segmented, dropdown"
    );
    // A range is a least, a most, or both: whole numbers from 1, in order.
    for rows in [
        json!({"min": 3, "max": 12}),
        json!({"min": 3}),
        json!({"max": 8}),
        json!({"min": 4, "max": 4}),
    ] {
        assert_eq!(
            check(&long, &shown("text.area", json!({"rows": rows}))),
            Ok(())
        );
        assert_eq!(
            check(&long, &shown("text.doc", json!({"rows": rows}))),
            Ok(())
        );
    }
    for rows in [
        json!(6),
        json!("tall"),
        json!(null),
        json!({}),
        json!({"min": 0}),
        json!({"min": 2.5}),
        json!({"max": "many"}),
        json!({"min": 9, "max": 3}),
        json!({"min": 3, "most": 9}),
    ] {
        assert_eq!(
            check(&long, &shown("text.area", json!({"rows": rows}))).unwrap_err(),
            "text.area's rows is a least and a most whole number, each 1 or more, such as \
             {\"min\": 3, \"max\": 12}",
            "{rows}"
        );
    }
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
    assert!(
        all.contains("A application file held to tile_map@1 is shown by one of:\n- grid"),
        "{all}"
    );
    assert!(all.contains("A video file is shown by one of:\n- video"));
    assert!(!all.ends_with('\n'));
}

#[test]
fn the_components_of_a_group_read_under_what_the_group_is() {
    let text = components_text(&BUILDER_GROUPS);
    assert!(
        text.starts_with(
            "Many items, a list's `as`:\n- table: Items as rows, their pieces as columns. A click \
             picks a row; rows drag into another order when the kind has a number piece named \
             `order`. Use for: "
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
        16
    );
    let pieces = components_text(&[Group::Piece]);
    assert!(
        pieces.starts_with(
            "A piece is shown by one of (already chosen for each piece):\n- text.line: "
        )
    );
    assert_eq!(
        pieces.lines().filter(|line| line.starts_with("- ")).count(),
        26
    );
    assert_eq!(components_text(&[]), "");
}

/// Data an entry that takes `takes` shows, and where a kind keeps it.
fn sample(takes: Takes) -> (DataType, PieceSource) {
    let part =
        |accepts: &str, contract: Option<&str>| (file(&[accepts], contract), PieceSource::Part);
    let field = |data| (data, PieceSource::Field);
    match takes {
        Takes::ShortText => field(DataType::ShortText),
        Takes::LongText => field(DataType::LongText),
        Takes::Number => field(DataType::Number { whole: false }),
        Takes::Toggle => field(DataType::Toggle),
        Takes::Choice => field(DataType::Choice { values: vec![] }),
        Takes::Tags => field(DataType::Tags { values: vec![] }),
        Takes::TextList => field(DataType::TextList),
        Takes::Rows => field(DataType::Rows),
        Takes::Data => field(DataType::Data),
        Takes::Date => field(DataType::Date { time: false }),
        Takes::Color => field(DataType::Color),
        Takes::Url => field(DataType::Url),
        Takes::Link => {
            let link = DataType::Link {
                kind: Some("thing".to_owned()),
                many: false,
            };
            (link, PieceSource::Link)
        }
        Takes::Contract("tile_map") => part("application/json", Some("tile_map@1")),
        Takes::Contract(id) => part("image/*", Some(&format!("{id}@1"))),
        Takes::Family(family) => part(&format!("{family}/*"), None),
        Takes::Type(mime) => part(mime, None),
        Takes::AnyFile => part("*/*", None),
    }
}

/// A project with one kind, `thing`, holding `pieces`, an agent and a
/// command.
fn project(pieces: Vec<Piece>) -> ArrangeModel {
    ArrangeModel {
        kinds: vec![ArrangeKind {
            id: "thing".to_owned(),
            name: "Thing".to_owned(),
            pieces,
            ..ArrangeKind::default()
        }],
        agents: vec![ArrangeAgent {
            id: "helper".to_owned(),
            name: "Helper".to_owned(),
            ..ArrangeAgent::default()
        }],
        commands: vec!["export".to_owned()],
    }
}

/// Every view and pack the panel `areas` compiles to over `model` uses.
fn compiled(areas: serde_json::Value, model: &ArrangeModel) -> Vec<String> {
    let arrangement: Arrangement =
        serde_json::from_value(json!({"id": "gate", "title": "Gate", "areas": areas})).unwrap();
    let spec = compile(&arrangement, model).unwrap();
    let parts = spec.header.iter().chain(&spec.components);
    parts
        .flat_map(|part| {
            let packs = part.controllers.iter().map(|pack| pack.id.clone());
            part.component.clone().into_iter().chain(packs)
        })
        .collect()
}

#[test]
fn every_entry_names_what_draws_it_and_the_old_catalog_knows_it() {
    let catalog = Catalog::builtin();
    for info in described() {
        let known = catalog.component(info.draws).is_some() || catalog.pack(info.draws).is_some();
        assert!(
            known,
            "{} is drawn by {}, which the catalog lacks",
            info.id, info.draws
        );
    }
    // A piece's component is drawn by what the table that draws them says.
    for (id, draw) in COMPONENTS {
        let view = match draw {
            Draw::Form => ITEM_VIEWS[0].1,
            Draw::Surface(surface) => surface.view,
        };
        let info = component(id).unwrap();
        assert_eq!((info.group, info.draws), (Group::Piece, view), "{id}");
    }
    // A list's and an item's ways are the ones compiling knows, each
    // drawn by the view it compiles to.
    let entries = |group| -> Vec<(&str, &str)> {
        let entries = grouped(group);
        entries.iter().map(|info| (info.id, info.draws)).collect()
    };
    let lists: Vec<(&str, &str)> = LIST_VIEWS
        .iter()
        .map(|(way, (_, view))| (*way, *view))
        .collect();
    assert_eq!(entries(Group::Many), lists);
    assert_eq!(entries(Group::One), ITEM_VIEWS);
}

#[test]
fn every_word_an_area_may_be_has_an_entry() {
    // What an area may be is what the schema of one says, less the keys
    // that only say how: every other is a project area's entry, and the
    // ways `as` lists are the entries of lists and items.
    let schema = crate::arrange::schema();
    let area = schema["properties"]["areas"]["items"]["properties"]
        .as_object()
        .unwrap();
    let how = [
        "list", "item", "action", "as", "show", "of", "via", "by", "x", "y", "kind", "title",
        "layout", "areas",
    ];
    let mut words: Vec<&str> = area.keys().map(String::as_str).collect();
    words.retain(|word| !how.contains(word));
    let mut project: Vec<&str> = grouped(Group::Project).iter().map(|info| info.id).collect();
    project.sort_unstable();
    assert_eq!(words, project);
    let ways: Vec<&str> = [grouped(Group::Many), grouped(Group::One)]
        .concat()
        .iter()
        .map(|info| info.id)
        .collect();
    assert_eq!(area["as"]["enum"], json!(ways));
    // Each key a component's option names is one an area reads.
    for info in described().filter(|info| info.group != Group::Piece) {
        for option in info.options {
            assert!(
                area.contains_key(option.name),
                "{} {}",
                info.id,
                option.name
            );
        }
    }
}

#[test]
fn every_entry_is_drawn_when_an_arrangement_asks_for_it() {
    // A panel that uses every word of the language once.
    let title = Piece::new("title", DataType::ShortText, PieceSource::Field);
    // A board's columns are the values of the kind's choice piece.
    let stages = DataType::Choice {
        values: vec!["todo".to_owned(), "done".to_owned()],
    };
    let stage = Piece::new("stage", stages, PieceSource::Field);
    // A chart plots its number piece.
    let size = Piece::new(
        "size",
        DataType::Number { whole: false },
        PieceSource::Field,
    );
    let model = project(vec![title, stage, size]);
    let mut areas = vec![json!({"action": "helper"}), json!({"action": "export"})];
    for way in grouped(Group::Many) {
        areas.push(json!({"list": "thing", "as": way.id}));
    }
    for way in grouped(Group::One) {
        areas.push(json!({"item": "thing", "as": way.id}));
    }
    areas.extend([
        json!("live"),
        json!({"web": "web/index.html"}),
        json!("history"),
    ]);
    let used = compiled(json!([{"layout": "tabs", "areas": areas}]), &model);
    for info in described().filter(|info| info.group != Group::Piece) {
        assert!(
            used.iter().any(|id| id == info.draws),
            "{} compiles to {}: {used:?}",
            info.id,
            info.draws
        );
    }
    // A piece that chose a component is drawn by what the entry says, for
    // data of each shape the entry takes, and may choose it.
    for info in grouped(Group::Piece) {
        for takes in info.takes {
            let (data, source) = sample(*takes);
            let chosen = shown(info.id, json!({}));
            assert_eq!(check(&data, &chosen), Ok(()), "{} {takes:?}", info.id);
            let mut piece = Piece::new("piece", data, source);
            piece.shown = Some(chosen);
            let used = compiled(json!([{"item": "thing"}]), &project(vec![piece]));
            assert!(
                used.iter().any(|id| id == info.draws),
                "{} showing {takes:?} compiles to {}: {used:?}",
                info.id,
                info.draws
            );
        }
    }
}

#[test]
fn the_fallbacks_are_the_components_that_take_anything_of_a_sort() {
    let fallbacks: Vec<&str> = described()
        .filter(|info| info.fallback())
        .map(|info| info.id)
        .collect();
    assert_eq!(fallbacks, ["data", "file"]);
    assert!(Takes::AnyFile.anything() && Takes::Data.anything());
    assert!(!Takes::LongText.anything() && !Takes::Family("image").anything());
}

#[test]
fn code_names_a_language_the_renderer_colors_or_none() {
    let long = DataType::LongText;
    let languages = crate::catalog::CODE_LANGUAGES;
    // No language comes first, and is what code that names none gets.
    assert_eq!(languages[0], crate::arrange::NO_LANGUAGE);
    for language in languages {
        assert_eq!(
            check(&long, &shown("text.code", json!({"language": language}))),
            Ok(())
        );
    }
    let refused = check(&long, &shown("text.code", json!({"language": "klingon"})));
    assert_eq!(
        refused.unwrap_err(),
        format!("text.code's language is one of: {}", languages.join(", "))
    );
    let option = component("text.code").unwrap().options[0];
    assert_eq!((option.name, option.default), ("language", "text"));
}
