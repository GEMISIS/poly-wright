//! Tests for the tools a piece's options attach to its surface.

use serde_json::{Value, json};

use super::super::described::{self, Group, OptionKind, check};
use super::super::shown::{self, Draw};
use super::super::{ArrangeKind, ArrangeModel, Arrangement, automatic, compile};
use super::*;
use crate::catalog::Catalog;
use crate::piece::{DataType, PieceSource, Shown};
use crate::spec::PanelSpec;

/// A file slot taking `accepts`, held to `contract` when it names one.
fn file(name: &str, accepts: &str, contract: &str) -> Piece {
    let data = DataType::File {
        accepts: vec![accepts.to_owned()],
        many: false,
        contract: (!contract.is_empty()).then(|| contract.to_owned()),
        spec: serde_json::Map::new(),
    };
    Piece::new(name, data, PieceSource::Part)
}

/// `piece` shown by `component` with `options`.
fn shown_by(mut piece: Piece, component: &str, options: Value) -> Piece {
    piece.shown = Some(Shown {
        component: component.to_owned(),
        options: options.as_object().cloned().unwrap_or_default(),
    });
    piece
}

fn map() -> Piece {
    file("map", "application/json", "tile_map@1")
}

fn picture() -> Piece {
    file("art", "image/png", "")
}

/// The automatic panel of a kind `thing` holding `piece`.
fn panel(piece: Piece) -> PanelSpec {
    let model = ArrangeModel {
        kinds: vec![ArrangeKind {
            id: "thing".to_owned(),
            name: "Thing".to_owned(),
            pieces: vec![piece],
            ..ArrangeKind::default()
        }],
        ..ArrangeModel::default()
    };
    let arrangement: Arrangement = automatic(&model.kinds[0], &model);
    compile(&arrangement, &model).unwrap()
}

/// The packs on the part of `spec` drawn by `view`.
fn packs(spec: &PanelSpec, view: &str) -> Vec<String> {
    let part = spec
        .components
        .iter()
        .find(|part| part.component.as_deref() == Some(view));
    let packs = part.into_iter().flat_map(|part| &part.controllers);
    packs.map(|pack| pack.id.clone()).collect()
}

#[test]
fn a_tile_map_is_painted_unless_its_piece_says_not() {
    // Nobody chose: the map is painted, and pans and zooms.
    assert_eq!(attached(&map(), "view.tile_grid"), ["ctl.tile_paint"]);
    assert_eq!(
        packs(&panel(map()), "view.tile_grid"),
        ["ctl.tile_paint", "ctl.navigate"]
    );
    let on = shown_by(map(), "grid", json!({"paint": true}));
    assert_eq!(
        packs(&panel(on), "view.tile_grid"),
        ["ctl.tile_paint", "ctl.navigate"]
    );
    let off = shown_by(map(), "grid", json!({"paint": false}));
    assert_eq!(packs(&panel(off), "view.tile_grid"), ["ctl.navigate"]);
    // A value that is neither on nor off says nothing.
    let odd = shown_by(map(), "grid", json!({"paint": "no"}));
    assert_eq!(attached(&odd, "view.tile_grid"), ["ctl.tile_paint"]);
    // The option is no prop of the view.
    let told = shown_by(map(), "grid", json!({"paint": true, "cell_size": 16}));
    let spec = panel(told);
    let grid = spec.component_in("thing_map").unwrap();
    assert_eq!(grid.props.get("paint"), None);
    assert_eq!(grid.props["cell_size"], json!(16));
}

#[test]
fn a_picture_is_edited_only_when_its_piece_says_so() {
    assert!(attached(&picture(), "view.image_canvas").is_empty());
    assert_eq!(
        packs(&panel(picture()), "view.image_canvas"),
        ["ctl.navigate"]
    );
    let edited = shown_by(picture(), "image", json!({"edit": true}));
    assert_eq!(
        packs(&panel(edited), "view.image_canvas"),
        ["ctl.pixel_edit", "ctl.navigate"]
    );
    let looked_at = shown_by(picture(), "image", json!({"edit": false}));
    assert_eq!(
        packs(&panel(looked_at), "view.image_canvas"),
        ["ctl.navigate"]
    );
    // A tool is its own view's: a sound has none of a picture's.
    let sound = shown_by(file("sound", "audio/wav", ""), "audio", json!({}));
    assert!(attached(&sound, "view.audio").is_empty());
    assert!(attached(&picture(), "view.audio").is_empty());
    // A picture cut into frames is played, on a view with no tools.
    let frames = file("sheet", "image/png", "sprite_animation@1");
    assert!(attached(&frames, "view.animation").is_empty());
    assert!(packs(&panel(frames), "view.image_canvas").is_empty());
}

#[test]
fn every_tool_is_an_option_of_the_component_its_view_draws() {
    let catalog = Catalog::builtin();
    // Each on-or-off option of a piece's component is a tool of the view
    // that draws the component, on or off as the entry says when left
    // out, and its pack is one the catalog lays over that view.
    let mut flags = 0;
    for info in described::grouped(Group::Piece) {
        for option in info.options {
            if option.kind != OptionKind::Flag {
                continue;
            }
            flags += 1;
            let tool = TOOLS
                .iter()
                .find(|tool| tool.view == info.draws && tool.option == option.name);
            let tool = tool.unwrap_or_else(|| panic!("{} {}", info.id, option.name));
            assert_eq!(option.default, tool.on.to_string(), "{}", info.id);
            let pack = catalog.pack(tool.pack).unwrap();
            assert!(
                pack.applies_to.includes(tool.view),
                "{} on {}",
                tool.pack,
                tool.view
            );
        }
    }
    assert_eq!(flags, TOOLS.len());
    // The views with tools are surfaces a piece is drawn on.
    for tool in TOOLS {
        let drawn = shown::COMPONENTS
            .iter()
            .any(|(_, draw)| matches!(draw, Draw::Surface(surface) if surface.view == tool.view));
        assert!(drawn, "{}", tool.view);
    }
}

#[test]
fn a_flag_is_true_or_false() {
    let map = map().data;
    let chosen = |options: Value| Shown {
        component: "grid".to_owned(),
        options: options.as_object().cloned().unwrap_or_default(),
    };
    assert_eq!(check(&map, &chosen(json!({"paint": false}))), Ok(()));
    assert_eq!(check(&map, &chosen(json!({"paint": true}))), Ok(()));
    for bad in [json!("no"), json!(0), json!(null)] {
        assert_eq!(
            check(&map, &chosen(json!({"paint": bad}))).unwrap_err(),
            "grid's paint is true or false"
        );
    }
    assert_eq!(
        check(&map, &chosen(json!({"edit": true}))).unwrap_err(),
        "grid has no option \"edit\"; it takes: paint"
    );
    let text = described::candidates_text(&map);
    assert!(
        text.contains("\n  Option paint: Whether a person changes the map in place"),
        "{text}"
    );
    assert!(
        text.contains("On unless set to false. true or false."),
        "{text}"
    );
}
