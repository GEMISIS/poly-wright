use super::*;
use crate::clock::Timestamp;
use crate::specialist::SPECIALIST_SCHEMA;

const FRAME_ARTIST: &str = r#"schema = 2
id = "frame-artist"
name = "Frame artist"
description = "Draws one storyboard frame from its shot notes."
blueprint = "polywright-make-image"
for = "frame"

[inputs]
context = "frame.beat.summary"
task = "frame.shot"

[with]
instructions = "Wide cinematic frames, muted palette."

[outputs]
image = "frame.image"
"#;

fn kind(id: &str) -> KindId {
    KindId::new(id).unwrap()
}

fn frame_artist() -> Hookup {
    let frame = kind("frame");
    let mut hookup = Hookup::new(
        "frame-artist",
        "Frame artist",
        "polywright-make-image",
        frame.clone(),
    );
    hookup.description = "Draws one storyboard frame from its shot notes.".to_owned();
    hookup.inputs = [
        ("task".to_owned(), PieceRef::own(&frame, "shot").into()),
        (
            "context".to_owned(),
            PieceRef::linked(&frame, "beat", "summary").into(),
        ),
    ]
    .into();
    hookup.with = [(
        "instructions".to_owned(),
        InputValue::Text("Wide cinematic frames, muted palette.".to_owned()),
    )]
    .into();
    hookup.outputs = [("image".to_owned(), PieceRef::own(&frame, "image"))].into();
    hookup
}

#[test]
fn a_hookup_is_written_and_read_as_its_file() {
    let hookup = frame_artist();
    assert_eq!(hookup.to_toml(), FRAME_ARTIST);
    assert_eq!(
        SavedAgent::parse(FRAME_ARTIST),
        Ok(SavedAgent::Hooked(hookup))
    );
}

#[test]
fn a_task_s_record_keeps_how_its_hooked_up_run_was_started() {
    let bare = HookedRun {
        agent: "frame-artist".to_owned(),
        blueprint: "polywright-make-image".to_owned(),
        ..HookedRun::default()
    };
    let written = serde_json::to_value(&bare).unwrap();
    assert_eq!(
        written,
        serde_json::json!({
            "agent": "frame-artist", "blueprint": "polywright-make-image", "continued": 0,
        })
    );
    assert_eq!(serde_json::from_value::<HookedRun>(written).unwrap(), bare);
    let full = HookedRun {
        outputs: [("image".to_owned(), "frame".to_owned())].into(),
        note_region: Some("note".to_owned()),
        continued: 2,
        items: vec!["walk-1".to_owned(), "walk-2".to_owned()],
        ..bare
    };
    let written = serde_json::to_value(&full).unwrap();
    assert_eq!(written["outputs"], serde_json::json!({ "image": "frame" }));
    assert_eq!(written["items"], serde_json::json!(["walk-1", "walk-2"]));
    assert_eq!(written["note_region"], "note");
    assert_eq!(serde_json::from_value::<HookedRun>(written).unwrap(), full);
    // A landing written before hookups reads as one with none.
    let landing: crate::task::TaskLanding = serde_json::from_str("{}").unwrap();
    assert_eq!(landing.hookup, None);
}

#[test]
fn a_bare_hookup_leaves_its_empty_tables_out() {
    let hookup = Hookup::new("writer", "Writer", "polywright-make-text", kind("beat"));
    let text = hookup.to_toml();
    assert_eq!(
        text,
        "schema = 2\nid = \"writer\"\nname = \"Writer\"\nblueprint = \"polywright-make-text\"\n\
         for = \"beat\"\n"
    );
    assert_eq!(SavedAgent::parse(&text), Ok(SavedAgent::Hooked(hookup)));
}

#[test]
fn an_agent_for_the_whole_project_picks_no_kind() {
    let mut hookup = Hookup::for_project("reviewer", "Reviewer", "polywright-make-text");
    hookup.with = [(
        "instructions".to_owned(),
        InputValue::Text("Read the levels.".to_owned()),
    )]
    .into();
    assert_eq!(hookup.for_kind, None);
    let text = hookup.to_toml();
    assert_eq!(
        text,
        "schema = 2\nid = \"reviewer\"\nname = \"Reviewer\"\nblueprint = \
         \"polywright-make-text\"\n\n[with]\ninstructions = \"Read the levels.\"\n"
    );
    assert_eq!(SavedAgent::parse(&text), Ok(SavedAgent::Hooked(hookup)));
}

#[test]
fn fixed_inputs_keep_their_types() {
    let mut hookup = frame_artist();
    let extra = InputValue::Record(
        [
            ("seconds".to_owned(), InputValue::Int(8)),
            ("ratio".to_owned(), InputValue::Float(1.5)),
            ("loop".to_owned(), InputValue::Bool(true)),
            (
                "tags".to_owned(),
                InputValue::List(vec![
                    InputValue::Text("a".to_owned()),
                    InputValue::Text("b".to_owned()),
                ]),
            ),
        ]
        .into(),
    );
    hookup.with.insert("extra".to_owned(), extra);
    let text = hookup.to_toml();
    assert!(
        text.contains("[with.extra]\nloop = true\nratio = 1.5\nseconds = 8\n"),
        "{text}"
    );
    assert_eq!(SavedAgent::parse(&text), Ok(SavedAgent::Hooked(hookup)));
}

#[test]
fn a_hookup_that_does_not_fit_says_why() {
    let unknown = format!("{FRAME_ARTIST}\n[extra]\na = 1\n");
    let error = SavedAgent::parse(&unknown).unwrap_err();
    assert!(error.contains("unknown field `extra`"), "{error}");
    // With no kind it reads as an agent for the whole project; whether it
    // may wire pieces then is the check's to say.
    let no_kind = FRAME_ARTIST.replace("for = \"frame\"\n", "");
    let Ok(SavedAgent::Hooked(whole)) = SavedAgent::parse(&no_kind) else {
        unreachable!("it reads")
    };
    assert_eq!(whole.for_kind, None);
    let deep = FRAME_ARTIST.replace("frame.beat.summary", "frame.beat.act.summary");
    let error = SavedAgent::parse(&deep).unwrap_err();
    assert!(
        error.contains("`frame.beat.act.summary` doesn't name a piece: write kind.piece"),
        "{error}"
    );
}

#[test]
fn any_other_schema_is_the_whole_graph_format() {
    let old = "schema = 1\nid = \"x\"\nname = \"X\"\ndescription = \"Old\"\ngraph = \"null\"\n\
               created_at = \"2026-10-18T09:00:00Z\"\n";
    let agent = SavedAgent::parse(old).unwrap();
    let specialist: ProjectSpecialist = toml::from_str(old).unwrap();
    assert_eq!(specialist.schema, SPECIALIST_SCHEMA);
    assert_eq!(
        specialist.created_at,
        Timestamp::from_unix(1_792_314_000, 0).unwrap()
    );
    assert_eq!(agent, SavedAgent::Graph(Box::new(specialist)));
    assert_eq!(
        (agent.id(), agent.name(), agent.description()),
        ("x", "X", "Old")
    );
    let hooked = SavedAgent::Hooked(frame_artist());
    assert_eq!(
        (hooked.id(), hooked.name(), hooked.description()),
        (
            "frame-artist",
            "Frame artist",
            "Draws one storyboard frame from its shot notes."
        )
    );
    // A file with no schema, one that is not TOML, or one of a version this
    // PolyWright has not heard of is refused as the old format refuses it.
    for text in ["id = \"x\"\n", "schema = ", "schema = 3\nid = \"x\"\n"] {
        let expected = toml::from_str::<ProjectSpecialist>(text)
            .unwrap_err()
            .to_string();
        assert_eq!(SavedAgent::parse(text), Err(expected));
    }
}

#[test]
fn a_piece_is_named_by_its_kind_and_at_most_one_link() {
    let frame = kind("frame");
    let own: PieceRef = "frame.shot".parse().unwrap();
    assert_eq!(own, PieceRef::own(&frame, "shot"));
    assert_eq!(own.to_string(), "frame.shot");
    let linked: PieceRef = "frame.beat.summary".parse().unwrap();
    assert_eq!(linked, PieceRef::linked(&frame, "beat", "summary"));
    assert_eq!(String::from(linked), "frame.beat.summary");
    for bad in [
        "",
        "frame",
        "frame.",
        ".shot",
        "frame..shot",
        "frame. shot",
        "Frame.shot",
        "a.b.c.d",
        // The reverse form: a kind on each side of one `<`, then a piece.
        "beat<",
        "<frame.image",
        "beat<frame",
        "beat<frame.a.b.c",
        "beat<frame<shot.image",
        "act.beat<frame.image",
        "Beat<frame.image",
        "beat<Frame.image",
        "beat <frame.image",
        // The file mark ends a piece, once, and nothing else.
        ":file",
        "frame:file",
        "frame.shot:file:file",
        "frame.shot:files",
        "frame:file.shot",
    ] {
        let error = bad.parse::<PieceRef>().unwrap_err();
        assert_eq!(
            error,
            format!(
                "`{bad}` doesn't name a piece: write kind.piece, such as frame.shot; \
                 kind.link.piece for a piece one link away, such as frame.beat.summary; or \
                 kind<other.piece for that piece of every item of another kind that links to \
                 this one, such as beat<frame.image; end any of them in :file to name the file \
                 piece where a field of its kind has the same name, such as tileset.tiles:file"
            )
        );
    }
    assert!(PieceRef::try_from("nope".to_owned()).is_err());
}

#[test]
fn a_file_piece_a_field_shares_its_name_with_is_written_with_its_mark() {
    let (tileset, level) = (kind("tileset"), kind("level"));
    let sheet: PieceRef = "tileset.tiles:file".parse().unwrap();
    assert_eq!(sheet, PieceRef::own(&tileset, "tiles").as_file(true));
    assert!(sheet.file);
    assert_eq!(sheet.to_string(), "tileset.tiles:file");
    // Unmarked, the same name is the field's, as it always was.
    let field: PieceRef = "tileset.tiles".parse().unwrap();
    assert_eq!(field, sheet.clone().as_file(false));
    assert_ne!(field, sheet);
    // One link away, and from the items that link back, too.
    let linked: PieceRef = "level.tileset.tiles:file".parse().unwrap();
    assert_eq!(
        linked,
        PieceRef::linked(&level, "tileset", "tiles").as_file(true)
    );
    assert_eq!(String::from(linked), "level.tileset.tiles:file");
    let back: PieceRef = "tileset<level.map:file".parse().unwrap();
    assert_eq!(
        back,
        PieceRef::linking(&tileset, &level, None, "map").as_file(true)
    );
    assert_eq!(back.to_string(), "tileset<level.map:file");
    // It is kept in a hookup's file as it is written.
    let mut hookup = Hookup::new("tiler", "Tiler", "polywright-make-pieces", tileset);
    hookup.outputs = [("image".to_owned(), sheet)].into();
    let text = hookup.to_toml();
    assert!(text.contains("image = \"tileset.tiles:file\"\n"), "{text}");
    assert_eq!(SavedAgent::parse(&text), Ok(SavedAgent::Hooked(hookup)));
}

#[test]
fn a_piece_of_the_items_that_link_to_the_picked_one_is_written_with_an_arrow() {
    let (beat, frame) = (kind("beat"), kind("frame"));
    let frames: PieceRef = "beat<frame.image".parse().unwrap();
    assert_eq!(frames, PieceRef::linking(&beat, &frame, None, "image"));
    assert_eq!(
        (
            frames.kind.as_str(),
            frames.back.as_ref(),
            frames.link.as_deref()
        ),
        ("beat", Some(&frame), None)
    );
    assert_eq!(frames.to_string(), "beat<frame.image");
    // With the link of theirs that leads here said, when they have several.
    let through: PieceRef = "beat<frame.scene.image".parse().unwrap();
    assert_eq!(
        through,
        PieceRef::linking(&beat, &frame, Some("scene"), "image")
    );
    assert_eq!(String::from(through), "beat<frame.scene.image");
    // It is kept in a hookup's file as it is written.
    let mut hookup = Hookup::new("clip-maker", "Clip maker", "polywright-make-video", beat);
    hookup.inputs = [("frames".to_owned(), frames.into())].into();
    let text = hookup.to_toml();
    assert!(text.contains("frames = \"beat<frame.image\"\n"), "{text}");
    assert_eq!(SavedAgent::parse(&text), Ok(SavedAgent::Hooked(hookup)));
}

#[test]
fn an_input_is_filled_from_one_piece_or_several_in_order() {
    let frame = kind("frame");
    let (cast, place) = (
        PieceRef::linked(&frame, "characters", "reference"),
        PieceRef::linked(&frame, "location", "reference"),
    );
    // One piece is written and read as it always was.
    let one = InputPieces::from(cast.clone());
    assert_eq!(
        (one.pieces(), one.first(), one.is_many()),
        (std::slice::from_ref(&cast), &cast, false)
    );
    assert_eq!(one.to_string(), "frame.characters.reference");
    let mut hookup = frame_artist();
    hookup.inputs.insert("references".to_owned(), one.clone());
    let text = hookup.to_toml();
    assert!(
        text.contains("references = \"frame.characters.reference\"\n"),
        "{text}"
    );
    assert_eq!(SavedAgent::parse(&text), Ok(SavedAgent::Hooked(hookup)));
    // Several are a list, kept in the order written.
    let both = InputPieces::new(vec![place.clone(), cast.clone()]).unwrap();
    assert_eq!(
        (both.pieces(), both.first(), both.is_many()),
        (&[place.clone(), cast.clone()][..], &place, true)
    );
    assert_eq!(
        both.to_string(),
        "[frame.location.reference, frame.characters.reference]"
    );
    let mut hookup = frame_artist();
    hookup.inputs.insert("references".to_owned(), both);
    let text = hookup.to_toml();
    assert!(
        text.contains(
            "references = [\n    \"frame.location.reference\",\n    \
             \"frame.characters.reference\",\n]\n"
        ),
        "{text}"
    );
    assert_eq!(SavedAgent::parse(&text), Ok(SavedAgent::Hooked(hookup)));
    // A list of one reads as the one piece, and is written so.
    let listed = FRAME_ARTIST.replace("task = \"frame.shot\"", "task = [\"frame.shot\"]");
    assert_eq!(
        SavedAgent::parse(&listed),
        Ok(SavedAgent::Hooked(frame_artist()))
    );
}

#[test]
fn an_input_s_pieces_that_name_nothing_are_refused_saying_what_is_valid() {
    let empty = FRAME_ARTIST.replace("task = \"frame.shot\"", "task = []");
    let error = SavedAgent::parse(&empty).unwrap_err();
    assert!(
        error.contains(
            "an input's list of pieces is empty: name at least one piece, such as frame.shot, \
             or leave the input out"
        ),
        "{error}"
    );
    let bad = FRAME_ARTIST.replace(
        "task = \"frame.shot\"",
        "task = [\"frame.shot\", \"frame..shot\"]",
    );
    let error = SavedAgent::parse(&bad).unwrap_err();
    assert!(
        error.contains("`frame..shot` doesn't name a piece"),
        "{error}"
    );
    assert_eq!(
        WrittenPieces::Many(Vec::new()).read(),
        InputPieces::new(Vec::new())
    );
    assert_eq!(
        WrittenPieces::One("frame.shot".to_owned()).read(),
        Ok(InputPieces::from(PieceRef::own(&kind("frame"), "shot")))
    );
}

#[test]
fn a_json_value_becomes_an_input_value_without_its_nulls() {
    use serde_json::json;
    let value = json!({"n": 3, "x": 0.5, "on": false, "list": ["a", {"b": 1}]});
    let expected = InputValue::Record(
        [
            ("n".to_owned(), InputValue::Int(3)),
            ("x".to_owned(), InputValue::Float(0.5)),
            ("on".to_owned(), InputValue::Bool(false)),
            (
                "list".to_owned(),
                InputValue::List(vec![
                    InputValue::Text("a".to_owned()),
                    InputValue::Record([("b".to_owned(), InputValue::Int(1))].into()),
                ]),
            ),
        ]
        .into(),
    );
    assert_eq!(InputValue::from_json(&value), Some(expected));
    assert_eq!(InputValue::from_json(&json!(null)), None);
    assert_eq!(
        InputValue::from_json(&json!([1, null])),
        Some(InputValue::List(vec![InputValue::Int(1)]))
    );
    assert_eq!(
        InputValue::from_json(&json!({"a": null})),
        Some(InputValue::Record(BTreeMap::new()))
    );
    // A whole number past what an input carries goes as a number.
    assert_eq!(
        InputValue::from_json(&json!(u64::MAX)),
        Some(InputValue::Float(u64::MAX as f64))
    );
}

#[test]
fn each_value_says_what_it_is() {
    let said: Vec<&str> = [
        InputValue::Bool(true),
        InputValue::Int(1),
        InputValue::Float(1.5),
        InputValue::Text(String::new()),
        InputValue::List(Vec::new()),
        InputValue::Record(BTreeMap::new()),
    ]
    .iter()
    .map(InputValue::said)
    .collect();
    assert_eq!(
        said,
        [
            "true or false",
            "a whole number",
            "a number",
            "text",
            "a list",
            "a record"
        ]
    );
}
