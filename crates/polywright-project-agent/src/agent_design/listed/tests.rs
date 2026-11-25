//! A hooked-up agent in the shape the lists read an agent in. The Agents
//! page, an agent's own page and its removal, on the scripted backend, are
//! in `crate::tests::agent_maker`.

use polywright_core::capability::{ContentNeed, Direction};
use polywright_core::kind::{KindId, KindRef};

use super::*;
use crate::agent_design::tests::studio;

/// The clip maker: a beat's clip from its summary and its frames' pictures.
fn clip_maker() -> Hookup {
    toml::from_str(
        r#"
schema = 2
id = "clip-maker"
name = "Clip maker"
description = "Films a beat from its frames."
blueprint = "polywright-make-video"
for = "beat"

[inputs]
task = "beat.summary"
frames = "beat<frame.picture"

[with]
instructions = "Slow, steady camera."

[outputs]
video = "beat.clip"
"#,
    )
    .unwrap()
}

#[test]
fn what_it_reads_and_makes_is_read_from_its_hookup() {
    let (catalog, registry) = studio();
    let hookup = clip_maker();
    let shown = shown(&hookup, &catalog, &registry);
    let named = |kind: &str, slot: &str| KindRef {
        kind: KindId::new(kind).unwrap(),
        slot: Some(slot.to_owned()),
    };
    assert_eq!(
        (shown.id.as_str(), shown.name.as_str(), shown.read_only),
        ("clip-maker", "Clip maker", false)
    );
    // The frames it is filmed from are the frames' pictures, and a field
    // it reads is a piece of its own kind.
    assert_eq!(
        shown.consumes,
        [named("frame", "picture"), named("beat", "summary")]
    );
    assert_eq!(shown.produces, [named("beat", "clip")]);
    // What its models must handle follows from those pieces, as for any
    // agent: it reads pictures and makes video.
    assert_eq!(
        shown.needs,
        [
            ContentNeed {
                mime: "image/*".to_owned(),
                direction: Direction::Read,
                why: "it reads a frame's picture".to_owned(),
                purpose: None,
            },
            ContentNeed {
                mime: "video/*".to_owned(),
                direction: Direction::Write,
                why: "it makes a beat's clip".to_owned(),
                purpose: None,
            },
        ]
    );
    // It names no model: its block picks.
    assert_eq!(
        shown.model_reason,
        "Picked by its block, polywright-make-video, from the models you have connected."
    );
    assert_eq!(shown.graph, Value::Null);
    assert_eq!(
        models_note(&hookup),
        "Picked by its block, polywright-make-video, from the models you have connected"
    );
}

#[test]
fn every_piece_of_an_input_filled_from_several_is_listed() {
    let (catalog, registry) = studio();
    let hookup: Hookup = toml::from_str(
        r#"
schema = 2
id = "frame-artist"
name = "Frame artist"
blueprint = "polywright-make-image"
for = "frame"

[inputs]
references = ["frame.cast.portrait", "frame.lead.portrait", "frame.boards"]

[outputs]
image = "frame.picture"
"#,
    )
    .unwrap();
    let shown = shown(&hookup, &catalog, &registry);
    let named = |kind: &str, slot: &str| KindRef {
        kind: KindId::new(kind).unwrap(),
        slot: Some(slot.to_owned()),
    };
    // The cast's and the lead's portraits are one kind's piece, said once;
    // the frame's own boards after them.
    assert_eq!(
        shown.consumes,
        [named("character", "portrait"), named("frame", "boards")]
    );
}
