//! set_kind: kinds made and changed piece by piece.

use panel_spec::slice::{Mutation, Origin};
use polywright_backend::tools::{PieceArg, PieceType, SetKindArgs};
use polywright_context::store::Envelope;
use polywright_context::testing::Seed;
use polywright_core::kind::KindDef;
use serde_json::json;

use crate::tests::kinds::*;
use crate::tests::support::*;

fn story() -> Unit {
    let rig = Rig::new(Vec::new());
    with_story(&rig);
    rig.unit()
}

fn kind_of(unit: &Unit, id: &str) -> KindDef {
    unit.service
        .store
        .load_kinds()
        .unwrap()
        .into_iter()
        .find(|kind| kind.id.as_str() == id)
        .unwrap()
}

fn piece(name: &str, holds: PieceType) -> PieceArg {
    PieceArg {
        name: name.to_owned(),
        holds,
        ..PieceArg::default()
    }
}

fn on(kind: &str) -> SetKindArgs {
    SetKindArgs {
        kind: kind.to_owned(),
        ..SetKindArgs::default()
    }
}

#[test]
fn a_new_kind_is_made_with_every_shape_of_piece() {
    let unit = story();
    let said = unit
        .service
        .set_kind(&SetKindArgs {
            name: Some("Beat".to_owned()),
            description: Some("One story beat.".to_owned()),
            pieces: vec![
                piece("name", PieceType::ShortText),
                PieceArg {
                    label: Some("Script".to_owned()),
                    description: Some("The beat's scene.".to_owned()),
                    hint: Some("Write the scene.".to_owned()),
                    ..piece("screenplay", PieceType::LongText)
                },
                piece("minutes", PieceType::Number),
                piece("order", PieceType::WholeNumber),
                piece("done", PieceType::Toggle),
                PieceArg {
                    options: vec!["setup".to_owned(), "resolution".to_owned()],
                    ..piece("act", PieceType::Choice)
                },
                PieceArg {
                    options: vec!["dark".to_owned()],
                    ..piece("moods", PieceType::Tags)
                },
                piece("ideas", PieceType::List),
                piece("table", PieceType::Rows),
                piece("extra", PieceType::Data),
                piece("shoot_day", PieceType::Date),
                piece("call_time", PieceType::DateTime),
                piece("grade", PieceType::Color),
                piece("reference_page", PieceType::Url),
                PieceArg {
                    kind: Some("character".to_owned()),
                    many: true,
                    ..piece("cast", PieceType::Link)
                },
                piece("reference", PieceType::File),
                PieceArg {
                    accepts: vec!["image/*".to_owned()],
                    contract: Some("image@1".to_owned()),
                    spec: json!({"width": 1280, "height": 720})
                        .as_object()
                        .unwrap()
                        .clone(),
                    ..piece("mood_board", PieceType::File)
                },
            ],
            ..on("beat")
        })
        .unwrap();
    assert_eq!(
        said,
        "Made the kind Beat. Its pieces: name (short text), screenplay (long text), minutes \
         (number), order (whole number), done (yes or no), act (choice), moods (tags), ideas \
         (list of lines), table (rows), extra (data), shoot_day (date), call_time (date and \
         time), grade (color), reference_page (web address), cast (links), reference (any file), \
         mood_board (image file). It has a panel of its own, \"beat\"."
    );
    let beat = kind_of(&unit, "beat");
    assert_eq!(beat.description, "One story beat.");
    assert_eq!(beat.layout.as_ref().unwrap().folder, "beat");
    let screenplay = beat.piece("screenplay").unwrap();
    assert_eq!(screenplay.label, "Script");
    assert_eq!(screenplay.hint.as_deref(), Some("Write the scene."));
    assert_eq!(beat.parts[0].accepts, ["*/*"]);
}

#[test]
fn a_new_kind_needs_a_name_and_an_id_of_its_own() {
    let unit = story();
    let error = unit.service.set_kind(&on("beat")).unwrap_err();
    assert_eq!(
        error,
        "There is no kind \"beat\" yet: give a new kind its name."
    );
    let error = unit.service.set_kind(&on("task")).unwrap_err();
    assert!(error.contains("one of PolyWright's own kinds"), "{error}");
    assert!(unit.service.set_kind(&on("Not An Id")).is_err());
}

#[test]
fn a_kind_the_project_has_gets_a_piece_a_name_a_folder_and_an_order() {
    let unit = story();
    let said = unit
        .service
        .set_kind(&SetKindArgs {
            name: Some("Place".to_owned()),
            folder: Some("art/places".to_owned()),
            pieces: vec![piece("mood", PieceType::LongText)],
            order: vec!["mood".to_owned()],
            ..on("location")
        })
        .unwrap();
    assert_eq!(
        said,
        "Changed the kind Place. Its pieces: mood (long text), plate (image file)."
    );
    let location = kind_of(&unit, "location");
    assert_eq!(location.layout.as_ref().unwrap().folder, "art/places");

    let moved = unit
        .service
        .set_kind(&SetKindArgs {
            folder: Some("art/shots2".to_owned()),
            ..on("shot")
        })
        .unwrap();
    assert!(moved.starts_with("Changed the kind Shot."), "{moved}");
    assert_eq!(
        kind_of(&unit, "shot").layout.as_ref().unwrap().folder,
        "art/shots2"
    );
}

#[test]
fn a_piece_put_in_again_keeps_its_hint_unless_given_another() {
    let unit = story();
    let hinted = |hint: Option<&str>| SetKindArgs {
        pieces: vec![PieceArg {
            hint: hint.map(str::to_owned),
            ..piece("title", PieceType::LongText)
        }],
        ..on("shot")
    };
    unit.service.set_kind(&hinted(Some("Name it."))).unwrap();
    unit.service
        .set_kind(&SetKindArgs {
            description: Some("A shot.".to_owned()),
            ..hinted(None)
        })
        .unwrap();
    let title = kind_of(&unit, "shot").piece("title").unwrap();
    assert_eq!(title.hint.as_deref(), Some("Name it."));
    unit.service.set_kind(&hinted(Some("Call it."))).unwrap();
    let title = kind_of(&unit, "shot").piece("title").unwrap();
    assert_eq!(title.hint.as_deref(), Some("Call it."));
}

#[test]
fn nothing_to_change_says_so_and_registers_nothing() {
    let unit = story();
    let said = unit.service.set_kind(&on("shot")).unwrap();
    assert_eq!(
        said,
        "Shot is already like that. Its pieces: title (short text), characters (links), \
         location (link), frame (image file), boards (image files)."
    );
    let said = unit.service.set_kind(&on("location")).unwrap();
    assert_eq!(
        said, "Changed the kind Location. Its pieces: plate (image file).",
        "its files get a folder"
    );
    unit.service
        .set_kind(&SetKindArgs {
            name: Some("Idea".to_owned()),
            ..on("idea")
        })
        .unwrap();
    let said = unit.service.set_kind(&on("idea")).unwrap();
    assert_eq!(said, "Idea is already like that. It has no pieces yet.");
}

#[test]
fn a_piece_items_hold_is_taken_out_only_once_the_user_agreed() {
    let unit = story();
    let taking = |pieces: &[&str], drop_values| SetKindArgs {
        remove: pieces.iter().map(|piece| (*piece).to_owned()).collect(),
        drop_values,
        ..on("shot")
    };
    let error = unit
        .service
        .set_kind(&taking(&["title", "characters", "frame"], false))
        .unwrap_err();
    assert_eq!(
        error,
        "Nothing was changed: 1 shot item holds its title; 1 shot item holds its characters. \
         Taking a piece out loses what items hold in it. Ask the user, and call again with \
         drop_values only when they agree."
    );
    let said = unit.service.set_kind(&taking(&["frame"], false)).unwrap();
    assert!(!said.contains("frame"), "{said}");

    let mut second = item("shot/closing");
    second.fields.insert("title".to_owned(), json!("The end"));
    unit.rig.store.inner.save_item(&second).unwrap();
    let error = unit
        .service
        .set_kind(&taking(&["title"], false))
        .unwrap_err();
    assert!(error.contains("2 shot items hold their title"), "{error}");

    let said = unit.service.set_kind(&taking(&["title"], true)).unwrap();
    assert!(!said.contains("title"), "{said}");
    let error = unit
        .service
        .set_kind(&taking(&["title"], true))
        .unwrap_err();
    assert!(error.contains("has no piece named \"title\""), "{error}");
}

#[test]
fn a_change_the_kind_cannot_take_changes_nothing() {
    let unit = story();
    let before = kind_of(&unit, "shot");
    let bad_piece = unit
        .service
        .set_kind(&SetKindArgs {
            pieces: vec![piece("Bad Name", PieceType::ShortText)],
            ..on("shot")
        })
        .unwrap_err();
    assert!(bad_piece.contains("a piece's name is"), "{bad_piece}");
    let bad_order = unit
        .service
        .set_kind(&SetKindArgs {
            order: vec!["nothing".to_owned()],
            ..on("shot")
        })
        .unwrap_err();
    assert!(bad_order.contains("has no piece named"), "{bad_order}");
    let refused = unit
        .service
        .set_kind(&SetKindArgs {
            pieces: vec![PieceArg {
                kind: Some("nowhere".to_owned()),
                ..piece("place", PieceType::Link)
            }],
            ..on("shot")
        })
        .unwrap_err();
    assert!(refused.starts_with("Nothing was changed: "), "{refused}");
    assert_eq!(kind_of(&unit, "shot"), before);
}

#[test]
fn kinds_that_cannot_be_read_say_so() {
    let unit = story();
    unit.rig.store.fail.set("load_items");
    let error = unit
        .service
        .set_kind(&SetKindArgs {
            remove: vec!["title".to_owned()],
            ..on("shot")
        })
        .unwrap_err();
    assert!(
        error.starts_with("PolyWright couldn't read the shot items"),
        "{error}"
    );
    unit.rig.store.fail.set("load_kinds");
    let error = unit.service.set_kind(&on("shot")).unwrap_err();
    assert!(
        error.starts_with("PolyWright couldn't read this project's kinds"),
        "{error}"
    );
}

#[test]
fn a_file_piece_items_hold_counts_as_held() {
    let unit = story();
    let error = unit
        .service
        .set_kind(&SetKindArgs {
            remove: vec!["sheet".to_owned()],
            ..on("character")
        })
        .unwrap_err();
    assert!(
        error.contains("1 character item holds its sheet"),
        "{error}"
    );
}

#[test]
fn set_kind_is_a_tool_the_project_agent_calls() {
    let rig = Rig::new(vec![
        calls(vec![call(
            "c",
            polywright_backend::tools::SET_KIND,
            json!({"kind": "shot", "pieces": [{"name": "notes", "type": "long_text"}]}),
        )]),
        reply("Added notes."),
    ]);
    with_story(&rig);
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Shots need notes");
    h.turn_finished();
    let (said, failed) = result_of(&h.requests(2)[1], "c");
    assert!(
        !failed && said.starts_with("Changed the kind Shot."),
        "{said}"
    );
}

#[test]
fn a_piece_is_shown_by_the_component_chosen_for_it_when_that_can_show_it() {
    let unit = story();
    let script = |component: Option<&str>, options: serde_json::Value, holds| SetKindArgs {
        pieces: vec![PieceArg {
            component: component.map(str::to_owned),
            component_options: options.as_object().cloned().unwrap_or_default(),
            ..piece("script", holds)
        }],
        ..on("shot")
    };
    let said = unit
        .service
        .set_kind(&script(
            Some("text.doc"),
            json!({"format": "screenplay"}),
            PieceType::LongText,
        ))
        .unwrap();
    assert!(
        said.contains("script (long text, shown as text.doc)"),
        "{said}"
    );
    let shown = kind_of(&unit, "shot")
        .piece("script")
        .unwrap()
        .shown
        .unwrap();
    assert_eq!(shown.options["format"], "screenplay");

    // Given again without one, it keeps the component it had.
    let mut again = script(None, json!({}), PieceType::LongText);
    again.pieces[0].description = Some("The shot's script.".to_owned());
    unit.service.set_kind(&again).unwrap();
    let kept = kind_of(&unit, "shot")
        .piece("script")
        .unwrap()
        .shown
        .unwrap();
    assert_eq!(kept.component, "text.doc");

    // One that can't show the data, or an option it doesn't take, changes
    // nothing and says what would do.
    let wrong = unit
        .service
        .set_kind(&script(Some("image"), json!({}), PieceType::LongText))
        .unwrap_err();
    assert!(
        wrong.starts_with(
            "Nothing was changed: script's component: \"image\" can't show a long text"
        ),
        "{wrong}"
    );
    let bad_option = unit
        .service
        .set_kind(&script(
            Some("text.doc"),
            json!({"format": "opera"}),
            PieceType::LongText,
        ))
        .unwrap_err();
    assert!(bad_option.contains("format is one of"), "{bad_option}");

    // What it holds changed to something its component can't show: the
    // component is let go.
    unit.service
        .set_kind(&script(None, json!({}), PieceType::ShortText))
        .unwrap();
    assert_eq!(kind_of(&unit, "shot").piece("script").unwrap().shown, None);
}

fn file(name: &str, accepts: &str, contract: &str, spec: serde_json::Value) -> PieceArg {
    PieceArg {
        accepts: vec![accepts.to_owned()],
        contract: Some(contract.to_owned()),
        spec: spec.as_object().cloned().unwrap_or_default(),
        ..piece(name, PieceType::File)
    }
}

fn level(map: PieceArg) -> SetKindArgs {
    SetKindArgs {
        name: Some("Level".to_owned()),
        pieces: vec![
            piece("name", PieceType::ShortText),
            PieceArg {
                kind: Some("tileset".to_owned()),
                ..piece("tileset", PieceType::Link)
            },
            map,
        ],
        ..on("level")
    }
}

/// The map live run 2026-11-24's level kept: any JSON with a size.
fn map_as_data() -> PieceArg {
    file(
        "map",
        "application/json",
        "data@1",
        json!({"schema": {"type": "object", "properties": {
            "width": {"type": "integer"}, "height": {"type": "integer"},
            "tiles": {"type": "array", "items": {"type": "object"}},
        }}}),
    )
}

fn map_as_tiles() -> PieceArg {
    file(
        "map",
        "application/json",
        "tile_map@1",
        json!({"width": 96, "height": 15, "tileset": "tileset",
               "entities": ["start", "goal", "enemy", "star"]}),
    )
}

fn with_tileset(unit: &Unit) {
    // A tile's size written as the frame size is, and read as its side.
    let sheet = file(
        "sheet",
        "image/*",
        "tile_sheet@1",
        json!({"tile_size": "16x16"}),
    );
    unit.service
        .set_kind(&SetKindArgs {
            name: Some("Tile set".to_owned()),
            pieces: vec![piece("name", PieceType::ShortText), sheet],
            ..on("tileset")
        })
        .unwrap();
    assert_eq!(kind_of(unit, "tileset").parts[0].spec["tile_size"], 16);
}

/// Live, a level's map was proposed as a tile map with its entities as
/// bare names (as this tool's description shows them), refused, and then
/// kept as free-form data, which its panel prints as text.
#[test]
fn a_level_s_map_is_a_tile_map_however_its_entities_are_written() {
    let unit = story();
    with_tileset(&unit);
    let error = unit.service.set_kind(&level(map_as_data())).unwrap_err();
    assert!(
        error.starts_with("Nothing was changed: The kind \"level\""),
        "{error}"
    );
    assert!(error.contains("\"contract\": \"tile_map@1\""), "{error}");
    assert!(error.contains("\"tileset\": \"tileset\""), "{error}");

    let said = unit.service.set_kind(&level(map_as_tiles())).unwrap();
    assert!(said.starts_with("Made the kind Level."), "{said}");
    let map = &kind_of(&unit, "level").parts[0];
    assert_eq!(map.contract.unwrap().to_string(), "tile_map@1");
    assert_eq!(map.spec["entities"][3], json!({"name": "star"}));
    let panel = unit.service.panel_state("level").unwrap().panel;
    assert!(panel.contains("view.tile_grid"), "{panel}");
}

/// A level a project already keeps as data is left as it is by any other
/// change, and becomes a tile map when its piece is given the contract:
/// its panel then draws the grid.
#[test]
fn a_map_kept_as_data_is_changed_to_a_tile_map_in_place() {
    let unit = story();
    with_tileset(&unit);
    let kept = super::planned(None, &level(map_as_data())).unwrap();
    let register = Mutation::RegisterType {
        kind: "level".to_owned(),
        definition: serde_json::to_value(&kept).unwrap(),
    };
    let envelope = Envelope::new(register, crate::item_tools::project_agent(), Origin::System);
    unit.service.model().apply(envelope).unwrap();
    unit.service.automatic_panel("level").unwrap();
    let panel = unit.service.panel_state("level").unwrap().panel;
    assert!(panel.contains("view.file"), "{panel}");

    let noted = SetKindArgs {
        pieces: vec![piece("notes", PieceType::LongText)],
        ..on("level")
    };
    let said = unit.service.set_kind(&noted).unwrap();
    assert!(said.starts_with("Changed the kind Level."), "{said}");

    let changed = SetKindArgs {
        pieces: vec![map_as_tiles()],
        ..on("level")
    };
    let said = unit.service.set_kind(&changed).unwrap();
    assert!(said.contains("map (application file)"), "{said}");
    let panel = unit.service.panel_state("level").unwrap().panel;
    assert!(panel.contains("view.tile_grid"), "{panel}");
    assert!(!panel.contains("view.file"), "{panel}");
}

/// A level's music declared `audio/wav` lost the MP3 its model made: a
/// picture, sound or clip a model makes takes its whole family, and a file
/// people attach, or of another type, keeps what it was given.
#[test]
fn a_file_a_model_makes_takes_its_whole_family() {
    let file = |accepts: &[&str], contract: Option<&str>| PieceArg {
        accepts: accepts.iter().map(|mime| (*mime).to_owned()).collect(),
        contract: contract.map(str::to_owned),
        ..piece("made", PieceType::File)
    };
    let accepts = |arg: &PieceArg| match super::piece_of(arg).data {
        panel_spec::piece::DataType::File { accepts, .. } => accepts,
        other => panic!("a file: {other:?}"),
    };
    assert_eq!(
        accepts(&file(
            &["audio/wav", "image/png", "video/mp4"],
            Some("audio@1")
        )),
        ["audio/*", "image/*", "video/*"]
    );
    // Not a media family, or no contract: as given.
    assert_eq!(
        accepts(&file(&["application/json", "odd"], Some("data@1"))),
        ["application/json", "odd"]
    );
    assert_eq!(accepts(&file(&["audio/wav"], None)), ["audio/wav"]);
    assert_eq!(accepts(&file(&[], None)), ["*/*"]);
}
