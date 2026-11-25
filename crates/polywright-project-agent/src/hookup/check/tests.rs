use polywright_core::hookup::{InputPieces, InputValue};

use super::*;
use crate::hookup::tests::{artifact, file, frame_artist, input, kind_id, list, make_image, movie};
use crate::hookup::{InputDecl, InputKind};

fn problems(hookup: &Hookup, shape: &BlueprintShape) -> Vec<String> {
    check(hookup, shape, &movie(), &MimeRegistry::builtin())
}

#[test]
fn a_sound_hookup_has_no_problems() {
    assert_eq!(
        problems(&frame_artist(), &make_image()),
        Vec::<String>::new()
    );
    let (wired, _) = resolve(
        &frame_artist(),
        &make_image(),
        &movie(),
        &MimeRegistry::builtin(),
    );
    let names: Vec<&String> = wired.inputs.keys().collect();
    assert_eq!(names, ["context", "references", "task"]);
    assert!(format!("{wired:?}").contains("references"));
}

#[test]
fn a_hookup_for_a_kind_the_project_lacks_says_only_that() {
    let mut hookup = frame_artist();
    hookup.for_kind = Some(kind_id("shot"));
    assert_eq!(
        problems(&hookup, &make_image()),
        ["this project has no kind `shot`; its kinds are beat, character, frame, location"]
    );
}

#[test]
fn every_wrong_input_is_said_with_what_is_valid() {
    let mut hookup = frame_artist();
    let wire = |text: &str| -> InputPieces { text.parse::<PieceRef>().unwrap().into() };
    hookup.inputs = [
        ("prompt".to_owned(), wire("frame.shot")),
        ("task".to_owned(), wire("frame.image")),
        ("context".to_owned(), wire("frame.beat")),
        ("references".to_owned(), wire("frame.shot")),
        ("note".to_owned(), wire("frame.characters.name")),
        ("instructions".to_owned(), wire("frame.title")),
    ]
    .into();
    hookup.with.insert("style".to_owned(), InputValue::Int(3));
    hookup.with.insert("model".to_owned(), InputValue::Int(3));
    assert_eq!(
        problems(&hookup, &make_image()),
        [
            "`frame.beat` is a link to other items, not a value for `context`: name a piece of \
             the linked items, as `frame.beat.<piece>`",
            "the input `note` takes text, and `frame.characters.name` is a list, the short text \
             of each linked item",
            "`polywright-make-image` takes no input `prompt`; it takes task, instructions, \
             context, spec, note, references, reference_paths, model",
            "the input `references` takes a list, each a file (image/*), and `frame.shot` is \
             long text",
            "`frame` has no piece `image`; it has height, notes, order, seconds, shot, title, width, beat, \
             characters, location, related, picture, caption",
            "the input `instructions` is filled twice, from `frame.title` and in [with]: keep \
             one",
            "the input `model` takes a model's name, and [with] sets it to a whole number",
            "`polywright-make-image` takes no input `style`, which [with] sets; it takes task, \
             instructions, context, spec, note, references, reference_paths, model",
        ]
    );
}

/// The pieces `texts` name, in order.
fn several(texts: &[&str]) -> InputPieces {
    let pieces = texts.iter().map(|text| text.parse().unwrap()).collect();
    InputPieces::new(pieces).unwrap()
}

#[test]
fn a_list_input_is_filled_from_several_pieces_each_of_its_item_type() {
    let mut hookup = frame_artist();
    // A link to many's pictures, then a link to one's picture: a list of
    // one, which joins them.
    hookup.inputs.insert(
        "references".to_owned(),
        several(&["frame.characters.reference", "frame.location.reference"]),
    );
    assert_eq!(problems(&hookup, &make_image()), Vec::<String>::new());
    let (wired, _) = resolve(&hookup, &make_image(), &movie(), &MimeRegistry::builtin());
    let read: Vec<(bool, &str)> = wired.inputs["references"]
        .iter()
        .map(|found| (found.listed, found.piece.name.as_str()))
        .collect();
    assert_eq!(read, [(true, "reference"), (false, "reference")]);
    // Each piece is held to the list's item type, and each is named once.
    hookup.inputs.insert(
        "references".to_owned(),
        several(&[
            "frame.characters.reference",
            "frame.shot",
            "frame.characters.reference",
            "frame.ghost",
        ]),
    );
    assert_eq!(
        problems(&hookup, &make_image()),
        [
            "the input `references` takes a list, each a file (image/*), and `frame.shot` is \
             long text",
            "the input `references` names `frame.characters.reference` twice: name each piece \
             once",
            "`frame` has no piece `ghost`; it has height, notes, order, seconds, shot, title, \
             width, beat, characters, location, related, picture, caption",
        ]
    );
    let (wired, _) = resolve(&hookup, &make_image(), &movie(), &MimeRegistry::builtin());
    assert_eq!(wired.inputs.get("references").map(Vec::len), None);
}

#[test]
fn an_input_of_one_value_is_refused_several_pieces_saying_what_is_valid() {
    let mut hookup = frame_artist();
    hookup.inputs.insert(
        "context".to_owned(),
        several(&["frame.beat.summary", "frame.notes"]),
    );
    assert_eq!(
        problems(&hookup, &make_image()),
        [
            "the input `context` takes text, one value, so it is filled from one piece, and \
             `[frame.beat.summary, frame.notes]` names 2: keep one; only an input that takes a \
             list (of files, paths, text or records) is filled from several"
        ]
    );
    // The same piece alone, written as a list of one, is the one piece.
    hookup
        .inputs
        .insert("context".to_owned(), several(&["frame.beat.summary"]));
    assert_eq!(problems(&hookup, &make_image()), Vec::<String>::new());
}

#[test]
fn a_required_input_must_be_filled_unless_polywright_fills_it() {
    let mut shape = make_image();
    shape.inputs.push(input("criteria", InputKind::Text, true));
    shape.inputs.push(input("made", file(&["image/*"]), true));
    shape.inputs.push(input("seconds", InputKind::Float, true));
    shape.inputs.push(input("extra", InputKind::Text, false));
    let mut hookup = frame_artist();
    // `task` is conventional: PolyWright fills it from the request.
    hookup.inputs.remove("task");
    hookup
        .inputs
        .insert("made".to_owned(), several(&["frame.picture"]));
    hookup.with.insert("seconds".to_owned(), InputValue::Int(8));
    assert_eq!(
        problems(&hookup, &shape),
        [
            "the required input `criteria` (text) is not filled: name a piece for it in [inputs], \
          or set it in [with]"
        ]
    );
    let none = BlueprintShape {
        name: "bare".to_owned(),
        ..BlueprintShape::default()
    };
    let mut hookup = Hookup::new("a", "A", "bare", kind_id("frame"));
    hookup
        .inputs
        .insert("task".to_owned(), several(&["frame.shot"]));
    hookup
        .with
        .insert("note".to_owned(), InputValue::Bool(true));
    assert_eq!(
        problems(&hookup, &none),
        [
            "`bare` takes no input `task`; it takes none",
            "`bare` takes no input `note`, which [with] sets; it takes none",
        ]
    );
}

#[test]
fn every_wrong_output_is_said_with_what_is_valid() {
    let mut shape = make_image();
    shape.artifacts.push(artifact("clip", "video/mp4", true));
    shape
        .artifacts
        .push(artifact("document", "text/markdown", false));
    let wire = |text: &str| -> PieceRef { text.parse().unwrap() };
    let mut hookup = frame_artist();
    hookup.outputs = [
        ("image".to_owned(), wire("frame.shot")),
        ("summary".to_owned(), wire("frame.picture")),
        ("answer".to_owned(), wire("frame.beat")),
        ("document".to_owned(), wire("frame.beat.screenplay")),
        ("thumbnail".to_owned(), wire("frame.picture")),
        ("clip".to_owned(), wire("frame.clip")),
    ]
    .into();
    assert_eq!(
        problems(&hookup, &shape),
        [
            "`answer` is text or data from the answer, and `frame.beat` is link: land it on a \
             text or data piece, or a text file",
            "`frame` has no piece `clip`; it has height, notes, order, seconds, shot, title, width, beat, \
             characters, location, related, picture, caption",
            "the output `document` can't land on `frame.beat.screenplay`: an output lands on a \
             piece of the picked item, written `frame.<piece>`",
            "the artifact `image` is image/png, and `frame.shot` is long text: land it on a \
             file piece that accepts its type",
            "`summary` is text or data from the answer, and `frame.picture` is image file: \
             land it on a text or data piece, or a text file",
            "`polywright-make-image` hands back no `thumbnail`; its artifacts are image, clip, \
             document, its answer's fields are summary, and `answer` is its whole answer",
        ]
    );
    // Two outputs on one piece, and required artifacts that land nowhere.
    hookup.outputs = [
        ("answer".to_owned(), wire("frame.caption")),
        ("summary".to_owned(), wire("frame.caption")),
    ]
    .into();
    assert_eq!(
        problems(&hookup, &shape),
        [
            "the outputs `answer` and `summary` both land on `frame.caption`: a piece takes one \
             output",
            "the artifact `image` (image/png) lands on no piece: name a file piece of `frame` \
             for it in [outputs]",
            "the artifact `clip` (video/mp4) lands on no piece: name a file piece of `frame` \
             for it in [outputs]",
        ]
    );
    let silent = BlueprintShape {
        name: "silent".to_owned(),
        ..BlueprintShape::default()
    };
    hookup.inputs.clear();
    hookup.with.clear();
    hookup.outputs = [("image".to_owned(), wire("frame.picture"))].into();
    assert_eq!(
        problems(&hookup, &silent),
        [
            "`silent` hands back no `image`; its artifacts are none, its answer's fields are none, \
          and `answer` is its whole answer"
        ]
    );
}

#[test]
fn an_answer_lands_on_a_field_or_a_text_file_and_an_artifact_on_a_file_that_takes_it() {
    let shape = BlueprintShape {
        name: "writer".to_owned(),
        inputs: vec![InputDecl {
            region: None,
            ..input("references", list(file(&[])), false)
        }],
        artifacts: vec![
            artifact("document", "text/markdown", false),
            artifact("sound", "audio/*", false),
        ],
        answer_fields: vec!["title".to_owned(), "cues".to_owned()],
    };
    let wire = |text: &str| -> PieceRef { text.parse().unwrap() };
    let mut hookup = Hookup::new("writer", "Writer", "writer", kind_id("beat"));
    hookup.outputs = [
        ("answer".to_owned(), wire("beat.summary")),
        ("title".to_owned(), wire("beat.title")),
        ("cues".to_owned(), wire("beat.cues")),
        ("document".to_owned(), wire("beat.screenplay")),
    ]
    .into();
    assert_eq!(problems(&hookup, &shape), Vec::<String>::new());
    hookup.outputs = [
        ("answer".to_owned(), wire("beat.screenplay")),
        ("document".to_owned(), wire("beat.clip")),
        ("sound".to_owned(), wire("beat.summary")),
    ]
    .into();
    assert_eq!(
        problems(&hookup, &shape),
        [
            "the artifact `document` is text/markdown, and `beat.clip` is video file: land it \
             on a file piece that accepts its type",
            "the artifact `sound` is audio/*, and `beat.summary` is long text: land it on a \
             file piece that accepts its type",
        ]
    );
    let mut character = Hookup::new("voice", "Voice", "writer", kind_id("character"));
    character.outputs = [
        ("sound".to_owned(), wire("character.voice")),
        ("answer".to_owned(), wire("character.poses")),
    ]
    .into();
    assert_eq!(
        problems(&character, &shape),
        [
            "`answer` is text or data from the answer, and `character.poses` is image files: land \
          it on a text or data piece, or a text file"
        ]
    );
}

#[test]
fn an_agent_for_the_whole_project_reads_and_lands_no_piece() {
    let mut whole = Hookup::for_project("reviewer", "Reviewer", "polywright-make-image");
    // Nothing wired: only the picture block's file it can't land is wrong.
    assert_eq!(
        problems(&whole, &make_image()),
        [
            "`polywright-make-image` must hand back the file `image`, and an agent for the \
             whole project lands no file: hook up a block that hands back none, or give the \
             agent a kind in `for`"
        ]
    );
    let shot: PieceRef = "frame.shot".parse().unwrap();
    whole.inputs.insert("task".to_owned(), shot.clone().into());
    whole.outputs.insert("summary".to_owned(), shot);
    whole
        .with
        .insert("model".to_owned(), InputValue::Bool(true));
    let mut shape = make_image();
    shape.artifacts.clear();
    assert_eq!(
        problems(&whole, &shape),
        [
            "the input `task` reads `frame.shot`, and an agent for the whole project picks no \
             item to read a piece of: leave it out, or set it in [with]",
            "the output `summary` lands on `frame.shot`, and an agent for the whole project \
             picks no item to land on: leave it out, or give the agent a kind in `for`",
            "the input `model` takes a model's name, and [with] sets it to true or false",
        ]
    );
}

#[test]
fn a_field_that_shares_a_file_piece_s_name_is_said_with_the_file_s_mark() {
    let (catalog, registry) = crate::agent_design::tests::studio();
    let tileset = kind_id("tileset");
    let mut hookup = Hookup::new("tiler", "Tiler", "polywright-make-image", tileset.clone());
    hookup
        .outputs
        .insert("image".to_owned(), PieceRef::own(&tileset, "tiles"));
    let mut shape = make_image();
    shape.inputs.retain(|input| !input.required);
    let found = check(&hookup, &shape, &catalog, &registry);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(
        found[0].ends_with(
            "(`tileset.tiles` names a field; the file piece of that name is `tileset.tiles:file`)"
        ),
        "{found:?}"
    );
    let sheet = PieceRef::own(&tileset, "tiles").as_file(true);
    hookup.outputs.insert("image".to_owned(), sheet);
    assert_eq!(
        check(&hookup, &shape, &catalog, &registry),
        Vec::<String>::new()
    );
    // A file piece of a name no file piece has is said so.
    let none = PieceRef::own(&tileset, "tile_size").as_file(true);
    hookup.outputs.insert("image".to_owned(), none);
    assert_eq!(
        check(&hookup, &shape, &catalog, &registry),
        ["`tileset` has no file piece `tile_size`; its file pieces are tiles"]
    );
}
