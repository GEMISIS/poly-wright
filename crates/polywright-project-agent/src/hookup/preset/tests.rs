//! Tests for working an agent out of a block, a kind and a piece.

use polywright_core::hookup::SavedAgent;

use super::*;
use crate::hookup::tests::{make_image, movie};

fn frame_artist() -> Preset<'static> {
    Preset {
        id: "frame-artist",
        name: "Frame artist",
        description: "Draws one storyboard frame.",
        kind: "frame",
        piece: Some("picture"),
        instructions: Some("Wide cinematic frames, muted palette."),
    }
}

fn made(asked: &Preset<'_>) -> Result<Hookup, Vec<String>> {
    preset(asked, &make_image(), &movie(), &MimeRegistry::builtin())
}

#[test]
fn a_block_a_kind_and_a_piece_make_an_agent_ready_to_save() {
    let hookup = made(&frame_artist()).unwrap();
    let text = hookup.to_toml();
    assert_eq!(
        text,
        "schema = 2\nid = \"frame-artist\"\nname = \"Frame artist\"\n\
         description = \"Draws one storyboard frame.\"\nblueprint = \"polywright-make-image\"\n\
         for = \"frame\"\n\n[with]\ninstructions = \"Wide cinematic frames, muted palette.\"\n\n\
         [outputs]\nimage = \"frame.picture\"\n"
    );
    assert_eq!(SavedAgent::parse(&text), Ok(SavedAgent::Hooked(hookup)));
}

#[test]
fn what_is_left_out_is_wired_by_names_and_types() {
    // A location keeps one picture: the block's file lands there, and no
    // instructions are fixed where none were given.
    let asked = Preset {
        kind: "location",
        piece: None,
        instructions: Some("  "),
        ..frame_artist()
    };
    let hookup = made(&asked).unwrap();
    assert_eq!(
        hookup.outputs.get("image").map(ToString::to_string),
        Some("location.reference".to_owned())
    );
    assert_eq!(hookup.with.len(), 0);
}

#[test]
fn what_cant_be_an_agent_is_refused_saying_what_is_valid() {
    let refused = |asked: Preset<'_>| made(&asked).unwrap_err();
    for id in ["", "frame artist", "art/frames"] {
        let asked = Preset {
            id,
            ..frame_artist()
        };
        assert_eq!(
            refused(asked),
            [format!(
                "`{id}` can't be an agent's id, which names its file: use ASCII letters, \
                 digits, `-` and `_`"
            )]
        );
    }
    let unnamed = refused(Preset {
        kind: "Frame!",
        ..frame_artist()
    });
    assert!(
        unnamed[0].starts_with("\"Frame!\" can't name a kind"),
        "{unnamed:?}"
    );
    let unknown = refused(Preset {
        kind: "ghost",
        ..frame_artist()
    });
    assert!(
        unknown[0].starts_with("this project has no kind `ghost`"),
        "{unknown:?}"
    );
    // A piece that takes no picture, and a kind with none to land on.
    let wrong = refused(Preset {
        piece: Some("caption"),
        ..frame_artist()
    });
    assert!(
        wrong[0].starts_with("the artifact `image` is image/png, and `frame.caption` is "),
        "{wrong:?}"
    );
    let nowhere = refused(Preset {
        kind: "beat",
        piece: None,
        ..frame_artist()
    });
    assert_eq!(
        nowhere,
        [
            "the artifact `image` (image/png) lands on no piece: name a file piece of `beat` for \
          it in [outputs]"
        ]
    );
    // A blueprint that hands back no file has nothing to land, and one
    // that takes no instructions can't be given any.
    let judge = BlueprintShape {
        name: "polywright-check".to_owned(),
        ..BlueprintShape::default()
    };
    let (kinds, registry) = (movie(), MimeRegistry::builtin());
    assert_eq!(
        preset(&frame_artist(), &judge, &kinds, &registry),
        Err(vec![
            "`polywright-check` hands back no file, so nothing of it lands on `picture`: leave \
             the piece out"
                .to_owned()
        ])
    );
    let told = Preset {
        piece: None,
        ..frame_artist()
    };
    let problems = preset(&told, &judge, &kinds, &registry).unwrap_err();
    assert!(
        problems[0]
            .starts_with("`polywright-check` takes no input `instructions`, which [with] sets"),
        "{problems:?}"
    );
}
