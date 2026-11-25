use polywright_core::kind::KindDef;
use serde_json::json;

use super::*;

/// The kind `id`, as a project's file would hold it.
pub(crate) fn kind_id(id: &str) -> KindId {
    KindId::new(id).unwrap()
}

/// A catalog of the core kinds and `kinds`, each a kind's definition.
pub(crate) fn catalog(kinds: Vec<serde_json::Value>) -> KindCatalog {
    let kinds: Vec<KindDef> = kinds
        .into_iter()
        .map(|kind| serde_json::from_value(kind).unwrap())
        .collect();
    let (catalog, problems) = KindCatalog::with_project(kinds);
    assert_eq!(problems, vec![]);
    catalog
}

/// A movie project's kinds: beats in order, each with characters and
/// locations; frames of a beat, each with a picture.
pub(crate) fn movie() -> KindCatalog {
    let reference = json!({
        "name": "reference", "accepts": ["image/*"],
        "contract": "image@1", "spec": {"width": 1536, "height": 1024},
    });
    catalog(vec![
        json!({
            "id": "beat", "name": "Story beat",
            "fields": {"type": "object", "properties": {
                "title": {"type": "string"},
                "order": {"type": "integer"},
                "summary": {"type": "string", "format": "textarea"},
                "mood": {"enum": ["calm", "tense"]},
                "final": {"type": "boolean"},
                "cues": {"type": "array", "items": {"type": "object"}},
            }},
            "parts": [
                {"name": "screenplay", "accepts": ["text/markdown"]},
                {"name": "clip", "accepts": ["video/*"]},
            ],
            "refs": [
                {"name": "characters", "kind": "character", "many": true},
                {"name": "locations", "kind": "location", "many": true},
            ],
        }),
        json!({
            "id": "character", "name": "Character",
            "fields": {"type": "object", "properties": {
                "name": {"type": "string"},
                "order": {"type": "integer"},
                "description": {"type": "string", "format": "textarea"},
                "aliases": {"type": "array", "items": {"type": "string"}},
                "traits": {"type": "object", "default": {"kind": "human"}},
            }},
            "parts": [
                reference.clone(),
                {"name": "poses", "accepts": ["image/*"], "many": true},
                {"name": "voice", "accepts": ["audio/*"]},
                {"name": "bio", "accepts": ["text/plain"]},
            ],
        }),
        json!({
            "id": "location", "name": "Location",
            "fields": {"type": "object", "properties": {
                "name": {"type": "string"},
                "mood": {"type": "string"},
            }},
            "parts": [reference],
        }),
        json!({
            "id": "frame", "name": "Storyboard frame",
            "fields": {"type": "object", "properties": {
                "title": {"type": "string"},
                "order": {"type": "integer"},
                "seconds": {"type": "number"},
                "shot": {"type": "string", "format": "textarea"},
                "notes": {"type": "string", "format": "textarea"},
            }},
            "parts": [
                {
                    "name": "picture", "accepts": ["image/*"],
                    "contract": "image@1", "spec": {"width": 1280, "height": 720},
                },
                {"name": "caption", "accepts": ["text/plain"]},
            ],
            "refs": [
                {"name": "beat", "kind": "beat"},
                {"name": "characters", "kind": "character", "many": true},
                {"name": "location", "kind": "location"},
                {"name": "related", "many": true},
            ],
        }),
    ])
}

/// A declared input.
pub(crate) fn input(name: &str, kind: InputKind, required: bool) -> InputDecl {
    InputDecl {
        name: name.to_owned(),
        kind,
        required,
        region: None,
    }
}

/// A list input's type.
pub(crate) fn list(each: InputKind) -> InputKind {
    InputKind::List(Box::new(each))
}

/// A file input's type.
pub(crate) fn file(accepts: &[&str]) -> InputKind {
    InputKind::File {
        accepts: accepts
            .iter()
            .map(|pattern| (*pattern).to_owned())
            .collect(),
    }
}

/// A choice input's type.
pub(crate) fn choice(options: &[&str]) -> InputKind {
    InputKind::Choice {
        options: options.iter().map(|option| (*option).to_owned()).collect(),
    }
}

/// A declared artifact.
pub(crate) fn artifact(name: &str, mime: &str, required: bool) -> ArtifactDecl {
    ArtifactDecl {
        name: name.to_owned(),
        mime: mime.to_owned(),
        required,
    }
}

/// The picture block, as a hookup sees it.
pub(crate) fn make_image() -> BlueprintShape {
    BlueprintShape {
        name: "polywright-make-image".to_owned(),
        inputs: vec![
            input("task", InputKind::Text, true),
            input("instructions", InputKind::Text, false),
            input("context", InputKind::Text, false),
            input("spec", InputKind::Record, false),
            input("note", InputKind::Text, false),
            InputDecl {
                region: Some("references".to_owned()),
                ..input("references", list(file(&["image/*"])), false)
            },
            input("reference_paths", list(InputKind::Path), false),
            input("model", InputKind::Model, false),
        ],
        artifacts: vec![artifact("image", "image/png", true)],
        answer_fields: vec!["summary".to_owned()],
    }
}

/// The frame artist: a preset of the picture block for a movie's frames.
pub(crate) fn frame_artist() -> polywright_core::hookup::Hookup {
    let frame = kind_id("frame");
    let mut hookup = polywright_core::hookup::Hookup::new(
        "frame-artist",
        "Frame artist",
        "polywright-make-image",
        frame,
    );
    let wire = |text: &str| -> PieceRef { text.parse().unwrap() };
    hookup.inputs = [
        ("task".to_owned(), wire("frame.shot").into()),
        ("context".to_owned(), wire("frame.beat.summary").into()),
        (
            "references".to_owned(),
            wire("frame.characters.reference").into(),
        ),
    ]
    .into();
    hookup.with = [(
        "instructions".to_owned(),
        InputValue::Text("Wide cinematic frames, muted palette.".to_owned()),
    )]
    .into();
    hookup.outputs = [
        ("image".to_owned(), wire("frame.picture")),
        ("summary".to_owned(), wire("frame.notes")),
    ]
    .into();
    hookup
}

/// A kind with one piece of every shape, linked to itself once and many
/// times.
fn every_piece() -> KindCatalog {
    catalog(vec![json!({
        "id": "thing", "name": "Thing",
        "fields": {"type": "object", "properties": {
            "short": {"type": "string"},
            "long": {"type": "string", "format": "textarea"},
            "whole": {"type": "integer"},
            "number": {"type": "number"},
            "toggle": {"type": "boolean"},
            "choice": {"enum": ["a", "b"]},
            "tags": {"type": "array", "items": {"enum": ["x", "y"]}},
            "lines": {"type": "array", "items": {"type": "string"}},
            "rows": {"type": "array", "items": {"type": "object"}},
            "data": {"type": "object"},
        }},
        "parts": [
            {"name": "image", "accepts": ["image/*"]},
            {"name": "images", "accepts": ["image/png", "image/jpeg"], "many": true},
            {"name": "doc", "accepts": ["text/markdown", "text/*"]},
            {"name": "docs", "accepts": ["text/*"], "many": true},
            {"name": "any", "accepts": ["*/*"]},
        ],
        "refs": [
            {"name": "one", "kind": "thing"},
            {"name": "all", "kind": "thing", "many": true},
        ],
    })])
}

/// The pieces of `thing` an input of `kind` takes, by name in order:
/// its own, or those reached through `link`.
fn taken(kind: &InputKind, link: Option<&str>) -> Vec<String> {
    let catalog = every_piece();
    let registry = MimeRegistry::builtin();
    let thing = kind_id("thing");
    let mut names: Vec<String> = piece_names(catalog.get("thing").unwrap())
        .into_iter()
        .filter(|name| {
            let at = match link {
                Some(link) => PieceRef::linked(&thing, link, name),
                None => PieceRef::own(&thing, name),
            };
            let found = find(&catalog, &thing, &at).unwrap();
            takes(kind, &found, &registry)
        })
        .collect();
    names.sort();
    names
}

#[test]
fn each_input_type_takes_the_pieces_its_row_names() {
    let text = [
        "choice", "doc", "long", "number", "short", "toggle", "whole",
    ];
    let rows: Vec<(InputKind, Vec<&str>)> = vec![
        (InputKind::Text, text.to_vec()),
        (InputKind::Bool, vec!["toggle"]),
        (InputKind::Int, vec!["whole"]),
        (InputKind::Float, vec!["number", "whole"]),
        (choice(&["a", "b", "c"]), vec!["choice"]),
        (choice(&["a"]), vec![]),
        (InputKind::Record, vec!["data"]),
        (file(&["image/png"]), vec!["any", "image"]),
        (file(&["audio/*"]), vec!["any"]),
        (file(&[]), vec!["any", "doc", "image"]),
        (InputKind::Path, vec!["any", "doc", "image"]),
        (InputKind::Model, vec![]),
        (InputKind::Blueprint, vec![]),
        (InputKind::Duration, vec!["short"]),
        (InputKind::Url, vec!["short"]),
        // A list takes a piece that is a list of its item type, or one
        // value of it, a list of one.
        (
            list(InputKind::Text),
            vec![
                "choice", "doc", "lines", "long", "number", "short", "tags", "toggle", "whole",
            ],
        ),
        (list(InputKind::Record), vec!["data", "rows"]),
        (list(file(&["image/*"])), vec!["any", "image", "images"]),
        (list(file(&["text/plain"])), vec!["any", "doc", "docs"]),
        (
            list(InputKind::Path),
            vec!["any", "doc", "docs", "image", "images"],
        ),
        (list(InputKind::Int), vec!["whole"]),
        (list(list(InputKind::Text)), vec![]),
    ];
    for (kind, expected) in rows {
        assert_eq!(taken(&kind, None), expected, "{}", kind.said());
        // One link away, to one item, is the same as the item's own.
        assert_eq!(taken(&kind, Some("one")), expected, "{}", kind.said());
    }
}

#[test]
fn a_link_to_many_gives_a_list_of_what_each_item_holds() {
    let mut text = vec![
        "choice", "doc", "lines", "long", "number", "short", "tags", "toggle", "whole",
    ];
    assert_eq!(taken(&list(InputKind::Text), Some("all")), text);
    text.clear();
    assert_eq!(taken(&InputKind::Text, Some("all")), text);
    assert_eq!(taken(&list(InputKind::Int), Some("all")), ["whole"]);
    assert_eq!(
        taken(&list(InputKind::Record), Some("all")),
        ["data", "rows"]
    );
    assert_eq!(
        taken(&list(file(&["image/*"])), Some("all")),
        ["any", "image", "images"]
    );
    assert_eq!(
        taken(&list(InputKind::Path), Some("all")),
        ["any", "doc", "docs", "image", "images"]
    );
    assert_eq!(taken(&InputKind::Path, Some("all")), text);
    // A link is never a value, its own or one link away.
    for link in [None, Some("one"), Some("all")] {
        let all = taken(&list(InputKind::Text), link);
        assert!(!all.iter().any(|name| name == "one" || name == "all"));
    }
}

#[test]
fn a_piece_is_found_or_the_refusal_says_what_there_is() {
    let catalog = movie();
    let frame = kind_id("frame");
    let found = |text: &str| find(&catalog, &frame, &text.parse().unwrap());
    let said = |text: &str| found(text).map(|found| found.said());
    assert_eq!(said("frame.shot"), Ok("long text".to_owned()));
    assert_eq!(said("frame.picture"), Ok("image file".to_owned()));
    assert_eq!(said("frame.beat.summary"), Ok("long text".to_owned()));
    assert_eq!(
        said("frame.characters.reference"),
        Ok("a list, the image file of each linked item".to_owned())
    );
    assert_eq!(said("frame.beat"), Ok("link".to_owned()));
    let refused = |text: &str| said(text).unwrap_err();
    assert_eq!(
        refused("beat.summary"),
        "`beat.summary` starts at `beat`, but this agent is for `frame`: start it with `frame.`"
    );
    assert_eq!(
        refused("frame.image"),
        "`frame` has no piece `image`; it has height, notes, order, seconds, shot, title, width, beat, \
         characters, location, related, picture, caption"
    );
    assert_eq!(
        refused("frame.shot.summary"),
        "`frame` has no link `shot` for `frame.shot.summary` to follow; its links are beat, \
         characters, location, related"
    );
    assert_eq!(
        refused("frame.beat.picture"),
        "`beat` has no piece `picture`; it has cues, final, mood, order, summary, title, characters, \
         locations, screenplay, clip"
    );
    assert_eq!(
        refused("frame.related.name"),
        "`frame.related` links to items of any kind, so `frame.related.name` names no piece \
         that is known: use a link to one kind"
    );
    let location = kind_id("location");
    assert_eq!(
        find(&catalog, &location, &"location.where.name".parse().unwrap()).unwrap_err(),
        "`location` has no link `where` for `location.where.name` to follow; its links are none"
    );
    let shot = kind_id("shot");
    assert_eq!(
        find(&catalog, &shot, &"shot.frame".parse().unwrap()).unwrap_err(),
        "this project has no kind `shot`; its kinds are beat, character, frame, location"
    );
    let bare = KindCatalog::core();
    assert_eq!(
        picked(&bare, &shot).unwrap_err(),
        "this project has no kind `shot`; its kinds are only the built-in ones"
    );
    let empty = self::catalog(vec![json!({"id": "empty", "name": "Empty"})]);
    assert_eq!(
        find(&empty, &kind_id("empty"), &"empty.x".parse().unwrap()).unwrap_err(),
        "`empty` has no piece `x`; it has no pieces"
    );
}

#[test]
fn file_types_overlap_when_they_can_name_the_same_file() {
    let patterns =
        |list: &[&str]| -> Vec<String> { list.iter().map(|p| (*p).to_owned()).collect() };
    let overlaps = |a: &[&str], b: &[&str]| overlap(&patterns(a), &patterns(b));
    assert!(overlaps(&["image/png"], &["image/*"]));
    assert!(overlaps(&["image/*"], &["IMAGE/PNG"]));
    assert!(overlaps(&["audio/wav", "image/png"], &["image/png"]));
    assert!(overlaps(&["*/*"], &["video/mp4"]));
    assert!(overlaps(&[], &["video/mp4"]));
    assert!(!overlaps(&["image/png"], &["image/jpeg"]));
    assert!(!overlaps(&["image/*"], &["audio/*"]));
    assert!(!overlaps(&["image"], &["image/png"]));
    assert!(!overlaps(&["image/png"], &["png"]));
    let registry = MimeRegistry::builtin();
    assert!(text_file(
        &patterns(&["text/*", "text/markdown"]),
        &registry
    ));
    assert!(text_file(&patterns(&["application/json"]), &registry));
    assert!(!text_file(
        &patterns(&["text/plain", "image/png"]),
        &registry
    ));
    assert!(!text_file(&patterns(&["*/*"]), &registry));
    assert!(!text_file(&patterns(&["image/*"]), &registry));
}

#[test]
fn a_fixed_value_is_held_to_its_inputs_type() {
    let text = InputValue::Text("a".to_owned());
    let texts = InputValue::List(vec![text.clone(), text.clone()]);
    let mixed = InputValue::List(vec![text.clone(), InputValue::Int(1)]);
    let record = InputValue::Record(Default::default());
    let fits: Vec<(InputKind, &InputValue)> = vec![
        (InputKind::Text, &text),
        (InputKind::Path, &text),
        (InputKind::Model, &text),
        (InputKind::Blueprint, &text),
        (InputKind::Duration, &text),
        (InputKind::Url, &text),
        (choice(&["a", "b"]), &text),
        (list(InputKind::Text), &texts),
        (InputKind::Record, &record),
    ];
    for (kind, value) in fits {
        assert!(takes_fixed(&kind, value), "{}", kind.said());
    }
    assert!(takes_fixed(&InputKind::Bool, &InputValue::Bool(true)));
    assert!(takes_fixed(&InputKind::Int, &InputValue::Int(1)));
    assert!(takes_fixed(&InputKind::Float, &InputValue::Int(1)));
    assert!(takes_fixed(&InputKind::Float, &InputValue::Float(1.5)));
    let misfits: Vec<(InputKind, &InputValue)> = vec![
        (InputKind::Int, &text),
        (InputKind::Bool, &text),
        (choice(&["b"]), &text),
        (list(InputKind::Text), &mixed),
        (list(InputKind::Text), &text),
        (InputKind::Record, &texts),
        (file(&[]), &text),
        (InputKind::Text, &record),
    ];
    for (kind, value) in misfits {
        assert!(!takes_fixed(&kind, value), "{}", kind.said());
    }
    assert!(!takes_fixed(&InputKind::Int, &InputValue::Float(1.5)));
}

#[test]
fn each_input_type_says_what_it_takes() {
    let said: Vec<String> = [
        InputKind::Text,
        InputKind::Bool,
        InputKind::Int,
        InputKind::Float,
        choice(&["a", "b"]),
        list(file(&["image/*", "image/png"])),
        InputKind::Record,
        file(&[]),
        InputKind::Path,
        InputKind::Model,
        InputKind::Blueprint,
        InputKind::Duration,
        InputKind::Url,
    ]
    .iter()
    .map(InputKind::said)
    .collect();
    assert_eq!(
        said,
        [
            "text",
            "true or false",
            "a whole number",
            "a number",
            "one of a, b",
            "a list, each a file (image/*, image/png)",
            "a record",
            "a file",
            "a file's path",
            "a model's name",
            "a blueprint's name",
            "a length of time",
            "a URL",
        ]
    );
}

#[test]
fn a_shape_finds_its_inputs_and_artifacts_by_name() {
    let shape = make_image();
    assert_eq!(shape.input("task").map(|input| input.required), Some(true));
    assert_eq!(shape.input("nope"), None);
    assert_eq!(
        shape
            .artifact("image")
            .map(|artifact| artifact.mime.as_str()),
        Some("image/png")
    );
    assert_eq!(shape.artifact("nope"), None);
    assert_eq!(BlueprintShape::default().inputs, vec![]);
}

#[test]
fn a_shape_is_read_from_a_blueprint_s_graph() {
    let graph = json!({
        "inputs": [
            {"name": "task", "required": true, "binds": [{"region": "task"}]},
            {"name": "sure", "type": "bool"},
            {"name": "count", "type": "int"},
            {"name": "ratio", "type": "float"},
            {"name": "mood", "type": {"kind": "choice", "options": ["calm", "tense"]}},
            {"name": "references", "binds": [{"region": "references"}],
             "type": {"kind": "list", "item": {"kind": "file", "accepts": ["image/*"]}}},
            {"name": "spec", "type": {"kind": "record", "fields": []}},
            {"name": "sheet", "type": {"kind": "path", "names": "file"}},
            {"name": "model", "type": "model", "binds": [{"stage_model": "draw"}]},
            {"name": "worker", "type": "blueprint"},
            {"name": "length", "type": "duration"},
            {"name": "source", "type": "url"},
            {"name": "odd", "type": "something-new"},
        ],
        "stages": [
            {"name": "draw"},
            {"name": "hand_back", "output": {
                "artifacts": [{"name": "image", "mime_type": "image/*", "required": true}],
                "schema": {"type": "object", "properties": {"report": {}, "verdict": {}}},
            }},
            // A second stage that hands the same file back, with a schema
            // of its own: the first of each is the blueprint's.
            {"name": "retry", "output": {
                "artifacts": [{"name": "image", "mime_type": "image/png"}, {"name": "notes"}],
                "schema": {"type": "object", "properties": {"other": {}}},
            }},
        ],
    });
    let shape = BlueprintShape::of_graph("polywright-probe", &graph);
    assert_eq!(shape.name, "polywright-probe");
    let kinds: Vec<(&str, InputKind)> = shape
        .inputs
        .iter()
        .map(|input| (input.name.as_str(), input.kind.clone()))
        .collect();
    assert_eq!(
        kinds,
        vec![
            ("task", InputKind::Text),
            ("sure", InputKind::Bool),
            ("count", InputKind::Int),
            ("ratio", InputKind::Float),
            ("mood", choice(&["calm", "tense"])),
            ("references", list(file(&["image/*"]))),
            ("spec", InputKind::Record),
            ("sheet", InputKind::Path),
            ("model", InputKind::Model),
            ("worker", InputKind::Blueprint),
            ("length", InputKind::Duration),
            ("source", InputKind::Url),
            ("odd", InputKind::Text),
        ]
    );
    let task = shape.input("task").unwrap();
    assert_eq!(
        (task.required, task.region.as_deref()),
        (true, Some("task"))
    );
    let model = shape.input("model").unwrap();
    assert_eq!((model.required, model.region.as_deref()), (false, None));
    assert_eq!(
        shape.artifacts,
        vec![
            artifact("image", "image/*", true),
            artifact("notes", "", false)
        ]
    );
    assert_eq!(shape.answer_fields, ["report", "verdict"]);
    // A graph that declares nothing has an empty shape.
    let bare = BlueprintShape::of_graph("bare", &json!({}));
    assert_eq!(
        bare,
        BlueprintShape {
            name: "bare".to_owned(),
            ..BlueprintShape::default()
        }
    );
}

#[test]
fn a_piece_of_the_items_that_link_here_is_found_checked_and_derived() {
    let kinds = movie();
    let (beat, frame) = (kind_id("beat"), kind_id("frame"));
    let at = |text: &str| -> PieceRef { text.parse().unwrap() };
    // A beat's frames: the frames link to their beat, the beat to none.
    let found = find(&kinds, &beat, &at("beat<frame.picture")).unwrap();
    let through = Some((frame.clone(), "beat".to_owned()));
    assert_eq!((found.listed, &found.back), (true, &through));
    let said = found.said();
    assert!(
        said.starts_with("a list, the ") && said.ends_with(" of each `frame` that links here"),
        "{said}"
    );
    // The link of theirs that leads here may be said.
    let named = find(&kinds, &beat, &at("beat<frame.beat.picture")).unwrap();
    assert_eq!(named.back, through);
    // What is wrong says what is valid.
    let refusal = |text: &str| find(&kinds, &beat, &at(text)).unwrap_err();
    let unknown = refusal("beat<ghost.picture");
    assert!(
        unknown.starts_with("this project has no kind `ghost`; its kinds are "),
        "{unknown}"
    );
    assert_eq!(
        refusal("beat<character.reference"),
        "`character` has no link to `beat`, so no `character` links to the picked `beat` and \
         `beat<character.reference` reads nothing: name a kind that links to `beat`"
    );
    assert_eq!(
        refusal("beat<frame.location.picture"),
        "`frame` has no link `location` to `beat` for `beat<frame.location.picture` to follow \
         back; its links to `beat` are beat"
    );
    let pieceless = refusal("beat<frame.nope");
    assert!(
        pieceless.starts_with("`frame` has no piece `nope`; it has "),
        "{pieceless}"
    );
    // A kind with two links here has to say which.
    let twice = catalog(vec![
        json!({"id": "beat", "name": "Beat"}),
        json!({
            "id": "frame", "name": "Frame",
            "parts": [{"name": "picture", "accepts": ["image/*"]}],
            "refs": [
                {"name": "beat", "kind": "beat"},
                {"name": "echoes", "kind": "beat", "many": true},
            ],
        }),
    ]);
    assert_eq!(
        find(&twice, &beat, &at("beat<frame.picture")).unwrap_err(),
        "`frame` links to `beat` through beat, echoes: say which, as \
         `beat<frame.<link>.picture`"
    );
    let echoes = find(&twice, &beat, &at("beat<frame.echoes.picture")).unwrap();
    assert_eq!(echoes.back, Some((frame, "echoes".to_owned())));

    // It fills a list input, never a single one, and nothing lands there.
    let registry = MimeRegistry::builtin();
    let shape = BlueprintShape {
        name: "clip".to_owned(),
        inputs: vec![
            input("frames", list(file(&["image/*"])), true),
            input("cover", file(&["image/*"]), false),
        ],
        artifacts: vec![artifact("clip", "video/mp4", true)],
        answer_fields: Vec::new(),
    };
    let mut hookup =
        polywright_core::hookup::Hookup::new("clip-maker", "Clip maker", "clip", beat.clone());
    hookup.inputs = [("frames".to_owned(), at("beat<frame.picture").into())].into();
    hookup.outputs = [("clip".to_owned(), at("beat.clip"))].into();
    assert_eq!(
        check(&hookup, &shape, &kinds, &registry),
        Vec::<String>::new()
    );
    hookup
        .inputs
        .insert("cover".to_owned(), at("beat<frame.picture").into());
    hookup
        .outputs
        .insert("clip".to_owned(), at("beat<frame.picture"));
    let problems = check(&hookup, &shape, &kinds, &registry);
    assert_eq!(problems.len(), 2, "{problems:?}");
    assert!(
        problems[0].starts_with(
            "the input `cover` takes a file (image/*), and `beat<frame.picture` is a list, the "
        ),
        "{problems:?}"
    );
    assert_eq!(
        problems[1],
        "the output `clip` can't land on `beat<frame.picture`: an output lands on a piece of \
         the picked item, written `beat.<piece>`"
    );

    // An input named as a piece of the one kind whose items link here is
    // wired to it; with two such kinds, neither is taken.
    let shape = BlueprintShape {
        name: "clip".to_owned(),
        inputs: vec![input("picture", list(file(&["image/*"])), false)],
        ..BlueprintShape::default()
    };
    let derived = derive("clip-maker", "Clip maker", &shape, &beat, &kinds, &registry);
    assert_eq!(
        derived.inputs.get("picture"),
        Some(&at("beat<frame.picture").into())
    );
    let picture = json!({"name": "picture", "accepts": ["image/*"]});
    let link = json!({"name": "beat", "kind": "beat"});
    let two = catalog(vec![
        json!({"id": "beat", "name": "Beat"}),
        json!({"id": "frame", "name": "Frame", "parts": [picture], "refs": [link]}),
        json!({"id": "still", "name": "Still", "parts": [picture], "refs": [link]}),
    ]);
    let derived = derive("clip-maker", "Clip maker", &shape, &beat, &two, &registry);
    assert_eq!(derived.inputs.get("picture"), None);
}
