//! Tests for a kind's pieces and the edits that change them.

use panel_spec::piece::{DataType, Note, Piece, PieceSource, Shown};
use serde_json::json;

use super::super::{KindCatalog, KindDef, KindId, Layout, PartSlot, RefDef};

fn beat() -> KindDef {
    let mut kind = KindDef::new(KindId::new("beat").unwrap(), "Beat");
    kind.fields = Some(json!({
        "type": "object",
        "required": ["name"],
        "properties": {
            "name": {"type": "string"},
            "summary": {"type": "string", "format": "textarea"},
        },
    }));
    kind
}

fn frame() -> KindDef {
    let mut kind = KindDef::new(KindId::new("frame").unwrap(), "Frame");
    kind.fields = Some(json!({
        "type": "object",
        "properties": {
            "shot": {"type": "string", "format": "textarea"},
            "order": {"type": "integer"},
        },
        "x-order": ["image", "gone", "beat", "shot"],
        "x-pieces": {"image": {"hint": "Draw the shot."}},
    }));
    kind.refs = vec![RefDef {
        name: "beat".to_owned(),
        kind: Some(KindId::new("beat").unwrap()),
        many: false,
        description: "The beat it belongs to.".to_owned(),
        filter: Default::default(),
    }];
    kind.parts = vec![PartSlot {
        name: "image".to_owned(),
        accepts: vec!["image/*".to_owned()],
        many: false,
        description: "The drawn frame.".to_owned(),
        purpose: Some("illustration".to_owned()),
        contract: None,
        spec: Default::default(),
    }];
    kind.layout = Some(Layout::new("frames", "{id}.{ext}"));
    kind
}

fn image(name: &str) -> Piece {
    Piece::new(
        name,
        DataType::File {
            accepts: vec!["image/*".to_owned()],
            many: false,
            contract: Some("image@1".to_owned()),
            spec: json!({"width": 1024, "height": 576})
                .as_object()
                .unwrap()
                .clone(),
        },
        PieceSource::Part,
    )
}

fn names(kind: &KindDef) -> Vec<String> {
    kind.pieces().into_iter().map(|piece| piece.name).collect()
}

fn registers(kinds: Vec<KindDef>) {
    let (_, problems) = KindCatalog::with_project(kinds);
    assert_eq!(problems, [], "{problems:?}");
}

#[test]
fn a_kind_is_one_list_of_its_fields_links_and_files_in_its_order() {
    let frame = frame();
    assert_eq!(names(&frame), ["image", "beat", "shot", "order"]);
    let image = frame.piece("image").unwrap();
    assert_eq!(image.source, PieceSource::Part);
    assert_eq!(image.description, "The drawn frame.");
    assert_eq!(image.hint.as_deref(), Some("Draw the shot."));
    assert_eq!(image.data.said(), "image file");
    let beat = frame.piece("beat").unwrap();
    assert_eq!(
        beat.data,
        DataType::Link {
            kind: Some("beat".to_owned()),
            many: false
        }
    );
    assert_eq!(beat.source, PieceSource::Link);
    assert_eq!(frame.piece("missing"), None);
    assert!(
        KindDef::new(KindId::new("empty").unwrap(), "Empty")
            .pieces()
            .is_empty()
    );
}

#[test]
fn a_file_piece_is_added_to_a_kind_that_had_only_text() {
    let beat = beat().with_piece(&image("mood_board")).unwrap();
    assert_eq!(names(&beat), ["name", "summary", "mood_board"]);
    let slot = &beat.parts[0];
    assert_eq!(slot.accepts, ["image/*"]);
    assert_eq!(slot.contract.unwrap().to_string(), "image@1");
    assert_eq!(slot.spec["width"], 1024);
    registers(vec![beat]);
}

#[test]
fn a_file_piece_put_in_again_keeps_what_its_slot_knew() {
    let mut again = image("image").described("The frame, redrawn.");
    again.hint = Some("Sketch it.".to_owned());
    let frame = frame().with_piece(&again).unwrap();
    assert_eq!(frame.parts.len(), 1);
    assert_eq!(frame.parts[0].purpose.as_deref(), Some("illustration"));
    assert_eq!(frame.parts[0].description, "The frame, redrawn.");
    assert_eq!(frame.parts[0].spec["height"], 576);
    let mut bare = again.clone();
    bare.data = DataType::File {
        accepts: vec!["image/*".to_owned()],
        many: false,
        contract: Some("image@1".to_owned()),
        spec: Default::default(),
    };
    let kept = frame.with_piece(&bare).unwrap();
    assert_eq!(
        kept.parts[0].spec["height"], 576,
        "an empty spec keeps the slot's"
    );
    assert_eq!(names(&frame), ["image", "beat", "shot", "order"]);
    assert_eq!(
        frame.piece("image").unwrap().hint.as_deref(),
        Some("Sketch it.")
    );
}

#[test]
fn a_file_piece_keeps_its_spec_in_the_form_its_contract_takes() {
    let map = Piece::new(
        "map",
        DataType::File {
            accepts: vec!["application/json".to_owned()],
            many: false,
            contract: Some("tile_map@1".to_owned()),
            spec: serde_json::from_value(json!({
                "width": 8, "height": 4, "tileset": "tileset", "entities": ["start", "goal"],
            }))
            .unwrap(),
        },
        PieceSource::Part,
    );
    let level = beat().with_piece(&map).unwrap();
    assert_eq!(
        level.parts[0].spec["entities"],
        json!([{"name": "start"}, {"name": "goal"}])
    );
    // A file with no contract keeps what it was given.
    let mut loose = map.clone();
    loose.data = DataType::File {
        accepts: vec!["application/json".to_owned()],
        many: false,
        contract: None,
        spec: serde_json::from_value(json!({"entities": ["start"]})).unwrap(),
    };
    let level = beat().with_piece(&loose).unwrap();
    assert_eq!(level.parts[0].spec["entities"], json!(["start"]));
}

#[test]
fn a_file_piece_names_a_contract_there_is() {
    let mut bad = image("picture");
    bad.data = DataType::File {
        accepts: vec!["image/*".to_owned()],
        many: false,
        contract: Some("painting@1".to_owned()),
        spec: Default::default(),
    };
    let error = beat().with_piece(&bad).unwrap_err();
    assert!(error.contains("is not a contract"), "{error}");
}

#[test]
fn a_link_piece_is_added_and_changed() {
    let link = |many| {
        Piece::new(
            "beat",
            DataType::Link {
                kind: Some("beat".to_owned()),
                many,
            },
            PieceSource::Link,
        )
    };
    let mut shot = KindDef::new(KindId::new("shot").unwrap(), "Shot");
    shot = shot.with_piece(&link(false)).unwrap();
    assert_eq!(shot.refs.len(), 1);
    assert_eq!(shot.fields, None, "a link alone needs no schema");
    shot = shot.with_piece(&link(true)).unwrap();
    assert_eq!(shot.refs.len(), 1);
    assert!(shot.refs[0].many);
    registers(vec![beat(), shot.clone()]);

    let any = Piece::new(
        "about",
        DataType::Link {
            kind: None,
            many: false,
        },
        PieceSource::Link,
    );
    assert_eq!(shot.with_piece(&any).unwrap().refs[1].kind, None);

    let bad = Piece::new(
        "to",
        DataType::Link {
            kind: Some("Not A Kind".to_owned()),
            many: false,
        },
        PieceSource::Link,
    );
    assert!(shot.with_piece(&bad).is_err());
}

#[test]
fn every_field_shape_is_added_as_a_field_and_read_back_the_same() {
    let shapes = [
        DataType::ShortText,
        DataType::LongText,
        DataType::Number { whole: true },
        DataType::Number { whole: false },
        DataType::Toggle,
        DataType::Choice {
            values: vec!["idea".to_owned(), "final".to_owned()],
        },
        DataType::Tags {
            values: vec!["dark".to_owned()],
        },
        DataType::TextList,
        DataType::Rows,
        DataType::Data,
        DataType::Date { time: false },
        DataType::Date { time: true },
        DataType::Color,
        DataType::Url,
    ];
    let mut kind = KindDef::new(KindId::new("thing").unwrap(), "Thing");
    for (at, data) in shapes.iter().enumerate() {
        let piece = Piece::new(&format!("p{at}"), data.clone(), PieceSource::Field);
        kind = kind.with_piece(&piece).unwrap();
    }
    for (at, data) in shapes.iter().enumerate() {
        let piece = kind.piece(&format!("p{at}")).unwrap();
        assert_eq!(&piece.data, data);
        assert_eq!(piece.source, PieceSource::Field);
    }
    // A day, a color and a web address are text, told apart by a format.
    let property =
        |at: usize| kind.fields.as_ref().unwrap()["properties"][format!("p{at}")].clone();
    assert_eq!(property(10), json!({"type": "string", "format": "date"}));
    assert_eq!(
        property(11),
        json!({"type": "string", "format": "date-time"})
    );
    assert_eq!(property(12), json!({"type": "string", "format": "color"}));
    assert_eq!(property(13), json!({"type": "string", "format": "uri"}));
    registers(vec![kind]);
}

#[test]
fn a_field_piece_keeps_its_label_description_hint_and_component() {
    let mut screenplay = Piece::new("screenplay", DataType::LongText, PieceSource::Field)
        .described("The beat's scene in script format.");
    screenplay.label = "Script".to_owned();
    screenplay.hint = Some("Write the scene.".to_owned());
    screenplay.shown = Some(Shown {
        component: "text.doc".to_owned(),
        options: json!({"format": "screenplay"}).as_object().unwrap().clone(),
    });
    let beat = beat().with_piece(&screenplay).unwrap();
    assert_eq!(beat.piece("screenplay").unwrap(), screenplay);
    registers(vec![beat.clone()]);

    let plain = Piece::new("screenplay", DataType::LongText, PieceSource::Field);
    let beat = beat.with_piece(&plain).unwrap();
    assert_eq!(beat.piece("screenplay").unwrap(), plain);
}

#[test]
fn a_new_piece_joins_a_listed_order_at_its_end() {
    let frame = frame().with_piece(&image("reference")).unwrap();
    assert_eq!(
        names(&frame),
        ["image", "beat", "shot", "reference", "order"]
    );
}

#[test]
fn a_piece_cannot_take_the_name_of_one_kept_elsewhere_or_a_bad_name() {
    let error = frame().with_piece(&image("shot")).unwrap_err();
    assert!(
        error.contains("already has a piece named \"shot\" that holds a long text"),
        "{error}"
    );
    for name in ["", "Shot", "9lives", "shot notes"] {
        let error = frame().with_piece(&image(name)).unwrap_err();
        assert!(error.contains("a piece's name is"), "{error}");
    }
}

#[test]
fn a_piece_is_taken_out_of_wherever_it_is_kept() {
    let mut frame = frame();
    frame.identity = vec!["shot".to_owned()];
    frame.layout.as_mut().unwrap().parts = [("image".to_owned(), "*.png".to_owned())].into();
    frame.fields.as_mut().unwrap()["required"] = json!(["shot"]);

    let no_image = frame.without_piece("image").unwrap();
    assert!(no_image.parts.is_empty());
    assert!(no_image.layout.as_ref().unwrap().parts.is_empty());
    assert_eq!(names(&no_image), ["beat", "shot", "order"]);
    assert_eq!(no_image.fields.as_ref().unwrap().get("x-pieces"), None);

    let no_link = frame.without_piece("beat").unwrap();
    assert!(no_link.refs.is_empty());

    let no_shot = frame.without_piece("shot").unwrap();
    assert!(no_shot.identity.is_empty());
    assert_eq!(no_shot.fields.as_ref().unwrap()["required"], json!([]));
    assert_eq!(names(&no_shot), ["image", "beat", "order"]);

    let mut bare = KindDef::new(KindId::new("clip").unwrap(), "Clip");
    bare.parts = frame.parts.clone();
    let none = bare.without_piece("image").unwrap();
    assert!(none.parts.is_empty());
    assert_eq!(none.fields, None);
}

#[test]
fn taking_out_a_piece_there_is_not_says_which_there_are() {
    let error = frame().without_piece("picture").unwrap_err();
    assert_eq!(
        error,
        "Frame has no piece named \"picture\"; it has image, beat, shot, order"
    );
    let empty = KindDef::new(KindId::new("empty").unwrap(), "Empty");
    assert_eq!(
        empty.without_piece("x").unwrap_err(),
        "Empty has no pieces yet"
    );
}

#[test]
fn a_note_is_kept_for_any_piece_and_only_for_one_there_is() {
    let note = Note {
        hint: Some("Which beat?".to_owned()),
        shown: None,
    };
    let frame = frame().with_note("beat", &note).unwrap();
    assert_eq!(
        frame.piece("beat").unwrap().hint.as_deref(),
        Some("Which beat?")
    );
    assert!(frame.with_note("nothing", &note).is_err());

    let mut clip = KindDef::new(KindId::new("clip").unwrap(), "Clip");
    clip.parts = frame.parts.clone();
    let noted = clip.with_note("image", &note).unwrap();
    assert_eq!(
        noted.piece("image").unwrap().hint.as_deref(),
        Some("Which beat?")
    );
    registers(vec![noted]);
}

#[test]
fn the_order_is_set_over_fields_links_and_files() {
    let order = ["order".to_owned(), "image".to_owned()];
    let frame = frame().with_order(&order).unwrap();
    assert_eq!(names(&frame), ["order", "image", "shot", "beat"]);
    assert!(frame.with_order(&["nothing".to_owned()]).is_err());

    let mut odd = beat();
    odd.fields = Some(json!("not a schema"));
    assert!(odd.pieces().is_empty());
    let fixed = odd.with_piece(&image("cover")).unwrap();
    assert_eq!(fixed.fields, Some(json!({"type": "object"})));
}
