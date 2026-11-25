//! What the agent maker is told: the project's kinds as pieces a hookup
//! names, its agents, and the agent to set up.

use polywright_core::kind::KindCatalog;

use super::*;
use crate::agent_design::tests::{asking, studio};
use crate::run::as_specialist;

/// The studio's kinds, word for word as the maker reads them: a change to
/// how a piece or a link is said shows here.
#[test]
fn the_kinds_are_told_as_pieces_a_hookup_names() {
    let (catalog, _) = studio();
    let text = kinds_text(&catalog);
    assert_eq!(text, include_str!("kinds.txt").trim_end());
    // Only the project's own kinds, each piece once under its own name.
    assert!(
        !text.lines().any(|line| line.starts_with("attachment:")),
        "{text}"
    );
    for line in [
        "frame: One drawn frame of a beat.",
        "- shot: short text.",
        "- cast: links to many character.",
        "- lead: link to one character.",
        "- picture: one image file (image/*), kept as image@1, made for illustration. The \
         drawn frame.",
        "- boards: many image files (image/*).",
        "- attachment: one file (*/*).",
        "- theme: one audio file (audio/*), kept as audio@1, made for music. The music under it.",
        "  Each frame links here through its `beat`: `beat<frame.<piece>` is that piece of \
         every one that does.",
        "  Each frame links here through its `cast` or `lead`: \
         `character<frame.<link>.<piece>` is that piece of every one that does through the \
         link named.",
    ] {
        assert!(text.lines().any(|said| said == line), "{line}\n{text}");
    }
}

#[test]
fn a_project_with_no_kind_or_agent_of_its_own_says_so() {
    let (bare, _) = KindCatalog::with_project(Vec::new());
    assert_eq!(kinds_text(&bare), NO_KINDS);
    assert_eq!(agents_text(&[]), NO_AGENTS);
    // A kind with nothing in it, and a link to items of any kind.
    let kinds = [
        "id = \"thing\"\nname = \"Thing\"\n",
        "id = \"pin\"\nname = \"Pin\"\n[[refs]]\nname = \"on\"\n",
    ];
    let kinds = kinds.iter().map(|text| toml::from_str(text).unwrap());
    let (catalog, problems) = KindCatalog::with_project(kinds.collect());
    assert_eq!(problems, Vec::new());
    assert_eq!(
        kinds_text(&catalog),
        "pin:\n- on: link to items of any kind.\nthing:\n  (no pieces)"
    );
}

#[test]
fn the_agents_are_told_with_what_each_makes_from_what() {
    let (catalog, _) = studio();
    let hookup = toml::from_str(
        r#"
schema = 2
id = "frame-artist"
name = "Frame artist"
description = "Draws a frame from its shot"
blueprint = "polywright-make-image"
for = "frame"

[inputs]
references = "frame.cast.portrait"

[outputs]
image = "frame.picture"
"#,
    )
    .unwrap();
    let mut reader = as_specialist(&hookup, &catalog);
    let artist = reader.clone();
    reader.id = "reader".to_owned();
    reader.name = "Reader".to_owned();
    reader.description = String::new();
    reader.produces.clear();
    assert_eq!(
        agents_text(&[artist, reader]),
        "- frame-artist (Frame artist): makes frame (its picture) from character (its \
         portrait). Draws a frame from its shot.\n\
         - reader (Reader): makes none named from character (its portrait)."
    );
}

#[test]
fn the_request_says_the_purpose_the_piece_and_what_it_works_from() {
    let (catalog, _) = studio();
    let routed = crate::agent_design::route::route(&asking(&["frame.picture"]), &catalog, &[]);
    let Ok(crate::agent_design::route::Routed::Piece(aim)) = routed else {
        unreachable!("a picture is one block's")
    };
    let mut args = asking(&["frame.picture"]);
    assert_eq!(
        request_for(&args, std::slice::from_ref(&aim), None),
        "Set up an agent for this purpose:\nDraw each frame from its shot, in the film's \
         look.\n\nIt makes: frame.picture, on the item it is started on.\nIt works from: \
         nothing was named: wire the pieces of `kinds` its work needs."
    );
    args.consumes = asking(&["character.portrait", "beat"]).produces;
    args.focus = Some(" the storyboard, not the edit. ".to_owned());
    let named = Some(("frame-artist", "Frame artist"));
    assert_eq!(
        request_for(&args, std::slice::from_ref(&aim), named),
        "Set up an agent for this purpose:\nDraw each frame from its shot, in the film's \
         look.\n\nIt makes: frame.picture, on the item it is started on.\nIt works from: \
         character (its portrait), beat. Wire what it needs of these, and any other piece its \
         work needs.\nIts focus, in words: the storyboard, not the edit.\n\nIts id is \
         \"frame-artist\" and its name \"Frame artist\": the project's panels and plans name \
         it so. Use both exactly."
    );
    // A focus of spaces is none.
    args.focus = Some("  ".to_owned());
    assert!(!request_for(&args, std::slice::from_ref(&aim), None).contains("focus"));
}

#[test]
fn a_description_reads_as_one_sentence() {
    assert_eq!(sentence("  "), "");
    assert_eq!(sentence(" The drawn frame "), " The drawn frame.");
    assert_eq!(sentence("Is it drawn?"), " Is it drawn?");
}

/// Writes the snapshot the first test reads.
#[test]
#[ignore = "writes the snapshot; set POLYWRIGHT_KINDS_OUT"]
fn write_the_kinds_region() {
    let out = std::path::PathBuf::from(std::env::var("POLYWRIGHT_KINDS_OUT").unwrap());
    std::fs::write(out.join("kinds.txt"), kinds_text(&studio().0) + "\n").unwrap();
}
