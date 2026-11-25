use std::collections::BTreeMap;

use polywright_core::hookup::InputValue;
use serde_json::json;

use super::*;
use crate::hookup::InputKind;
use crate::hookup::check;
use crate::hookup::tests::{artifact, catalog, file, input, kind_id, list, make_image, movie};

fn wires<T: From<PieceRef>>(pairs: &[(&str, &str)]) -> BTreeMap<String, T> {
    pairs
        .iter()
        .map(|(name, at)| ((*name).to_owned(), at.parse::<PieceRef>().unwrap().into()))
        .collect()
}

#[test]
fn inputs_and_artifacts_take_the_pieces_their_names_and_types_settle() {
    let registry = MimeRegistry::builtin();
    let shape = BlueprintShape {
        name: "frame-maker".to_owned(),
        inputs: vec![
            // The kind's own piece of that name.
            input("shot", InputKind::Text, true),
            // One link away, through the only link that has one.
            input("summary", InputKind::Text, false),
            // A list of pictures: the cast's and the location's are
            // both taken, in the links' order. Taking every one is no
            // guess between them.
            input("reference", list(file(&["image/*"])), false),
            // Two links have a `mood`: neither is taken.
            input("mood", InputKind::Text, false),
            // Its own piece of that name is the wrong type.
            input("order", InputKind::Bool, false),
            // No piece has the name; PolyWright fills it.
            input("task", InputKind::Text, true),
            input("criteria", InputKind::Text, true),
        ],
        artifacts: vec![
            artifact("image", "image/png", true),
            artifact("caption", "text/plain", false),
            artifact("sound", "audio/wav", false),
        ],
        answer_fields: Vec::new(),
    };
    let frame = kind_id("frame");
    let derived = derive(
        "frame-maker",
        "Frame maker",
        &shape,
        &frame,
        &movie(),
        &registry,
    );
    let mut expected = Hookup::new("frame-maker", "Frame maker", "frame-maker", frame);
    expected.inputs = wires(&[("shot", "frame.shot"), ("summary", "frame.beat.summary")]);
    let both = ["frame.characters.reference", "frame.location.reference"];
    let both = both.iter().map(|at| at.parse().unwrap()).collect();
    expected
        .inputs
        .insert("reference".to_owned(), InputPieces::new(both).unwrap());
    // `image` has no piece of its name and takes the one picture slot;
    // `caption` takes its own.
    expected.outputs = wires(&[("image", "frame.picture"), ("caption", "frame.caption")]);
    assert_eq!(derived, expected);
    assert_eq!(
        check(&derived, &shape, &movie(), &registry),
        [
            "the required input `criteria` (text) is not filled: name a piece for it in [inputs], \
          or set it in [with]"
        ]
    );
}

#[test]
fn what_a_hookup_already_says_is_kept() {
    let registry = MimeRegistry::builtin();
    let shape = BlueprintShape {
        inputs: vec![
            input("shot", InputKind::Text, true),
            input("title", InputKind::Text, false),
            input("seconds", InputKind::Float, false),
        ],
        artifacts: vec![
            artifact("picture", "image/png", true),
            artifact("image", "image/png", false),
        ],
        ..make_image()
    };
    let mut proposed = Hookup::new("a", "A", &shape.name, kind_id("frame"));
    proposed.inputs = wires(&[("shot", "frame.notes")]);
    proposed
        .with
        .insert("title".to_owned(), InputValue::Text("Fixed".to_owned()));
    let completed = complete(&proposed, &shape, &movie(), &registry);
    let mut expected = proposed.clone();
    expected.inputs = wires(&[("shot", "frame.notes"), ("seconds", "frame.seconds")]);
    // `picture` takes its own piece, which leaves no free slot for `image`.
    expected.outputs = wires(&[("picture", "frame.picture")]);
    assert_eq!(completed, expected);
    // An output already on the only fitting piece leaves the artifact of
    // that piece's name unwired too.
    proposed.outputs = wires(&[("image", "frame.picture")]);
    let completed = complete(&proposed, &shape, &movie(), &registry);
    assert_eq!(completed.outputs, wires(&[("image", "frame.picture")]));
}

#[test]
fn nothing_is_guessed_between_two_pieces_or_for_a_missing_kind() {
    let registry = MimeRegistry::builtin();
    let kinds = catalog(vec![json!({
        "id": "card", "name": "Card",
        "parts": [
            {"name": "front", "accepts": ["image/*"]},
            {"name": "back", "accepts": ["image/png"]},
            {"name": "rules", "accepts": ["text/markdown"]},
        ],
    })]);
    let shape = BlueprintShape {
        name: "card-maker".to_owned(),
        inputs: vec![input("front", InputKind::Path, false)],
        artifacts: vec![
            artifact("image", "image/png", true),
            artifact("text", "text/markdown", true),
        ],
        answer_fields: Vec::new(),
    };
    let card = kind_id("card");
    let derived = derive("c", "C", &shape, &card, &kinds, &registry);
    assert_eq!(derived.inputs, wires(&[("front", "card.front")]));
    assert_eq!(derived.outputs, wires(&[("text", "card.rules")]));
    let lost = derive("c", "C", &shape, &kind_id("deck"), &kinds, &registry);
    assert_eq!(lost, Hookup::new("c", "C", "card-maker", kind_id("deck")));
}
