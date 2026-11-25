//! The pure parts of setting an agent up as a hookup, and the fixtures the
//! tests of its parts share: a small studio's kinds, and an ask for an
//! agent that makes some of their pieces. The whole flow, on the scripted
//! backend, is in `crate::tests::agent_maker`.

use leviath_core::mime::MimeRegistry;
use polywright_backend::tools::CreateSpecialistArgs;
use polywright_core::kind::{KindCatalog, KindDef, KindId, KindRef};
use polywright_core::task::TaskStatus;

use super::*;

/// A studio's kinds: a character with a portrait; a beat with a clip, a
/// theme and a script; a frame of a beat with its picture, a sketch, an
/// attachment and a set of boards, its cast and its lead; a spoken line;
/// and the kinds whose pieces no one block makes: a creature's sprite
/// sheet, a tile set, a level's map, and a note that keeps only fields.
pub(crate) const STUDIO: [&str; 8] = [
    r#"
id = "character"
name = "Character"
description = "Someone in the story"
fields = { type = "object", properties = { look = { type = "string" } } }
[[parts]]
name = "portrait"
accepts = ["image/*"]
description = "How they look, head to toe"
contract = "image@1"
purpose = "illustration"
spec = { width = 512, height = 512 }
"#,
    r#"
id = "beat"
name = "Beat"
description = "One moment of the story."
fields = { type = "object", properties = { summary = { type = "string" } } }
[[parts]]
name = "clip"
accepts = ["video/*"]
description = "The filmed beat"
contract = "video@1"
spec = { seconds = 6, width = 1280, height = 720 }
[[parts]]
name = "theme"
accepts = ["audio/*"]
description = "The music under it"
contract = "audio@1"
purpose = "music"
spec = { seconds = 20 }
[[parts]]
name = "script"
accepts = ["text/markdown"]
contract = "text@1"
"#,
    r#"
id = "frame"
name = "Frame"
description = "One drawn frame of a beat"
fields = { type = "object", properties = { shot = { type = "string" }, order = { type = "integer" } } }
[[parts]]
name = "picture"
accepts = ["image/*"]
description = "The drawn frame"
contract = "image@1"
purpose = "illustration"
spec = { width = 1280, height = 720 }
[[parts]]
name = "sketch"
accepts = ["image/png", "image/jpeg"]
[[parts]]
name = "attachment"
accepts = ["*/*"]
[[parts]]
name = "boards"
accepts = ["image/*"]
many = true
[[refs]]
name = "beat"
kind = "beat"
[[refs]]
name = "cast"
kind = "character"
many = true
[[refs]]
name = "lead"
kind = "character"
"#,
    r#"
id = "line"
name = "Line"
description = "One spoken line"
fields = { type = "object", properties = { words = { type = "string" } } }
[[parts]]
name = "voice"
accepts = ["audio/*"]
contract = "audio@1"
purpose = "speech"
[[refs]]
name = "speaker"
kind = "character"
"#,
    r#"
id = "creature"
name = "Creature"
[[parts]]
name = "sprite"
accepts = ["image/*", "application/json"]
contract = "sprite_animation@1"
[parts.spec]
frame_size = "16x16"
states = [{ name = "hop", frames = 6 }]
"#,
    r#"
id = "tileset"
name = "Tile set"
[[parts]]
name = "tiles"
accepts = ["image/*"]
contract = "tile_sheet@1"
spec = { tile_size = 16 }
"#,
    r#"
id = "level"
name = "Level"
[[parts]]
name = "map"
accepts = ["application/json"]
contract = "tile_map@1"
spec = { width = 3, height = 1, tileset = "tileset" }
[[refs]]
name = "tileset"
kind = "tileset"
"#,
    r#"
id = "note"
name = "Note"
fields = { type = "object", properties = { text = { type = "string" } } }
"#,
];

/// The studio's kinds, as they are saved.
pub(crate) fn studio_kinds() -> Vec<KindDef> {
    let read = |text: &&str| toml::from_str::<KindDef>(text).unwrap();
    STUDIO.iter().map(read).collect()
}

/// The studio's kinds as a catalog, every one kept, and the mime types a
/// project knows.
pub(crate) fn studio() -> (KindCatalog, MimeRegistry) {
    let (catalog, problems) = KindCatalog::with_project(studio_kinds());
    assert_eq!(problems, Vec::new());
    (catalog, MimeRegistry::builtin())
}

/// An ask for an agent that makes `produces`, each `kind` or `kind.piece`.
pub(crate) fn asking(produces: &[&str]) -> CreateSpecialistArgs {
    let named = |said: &&str| {
        let (kind, slot) = match said.split_once('.') {
            Some((kind, slot)) => (kind, Some(slot.to_owned())),
            None => (*said, None),
        };
        KindRef {
            kind: KindId::new(kind).unwrap(),
            slot,
        }
    };
    CreateSpecialistArgs {
        purpose: "Draw each frame from its shot, in the film's look.".to_owned(),
        needs: Vec::new(),
        read_only: false,
        consumes: Vec::new(),
        produces: produces.iter().map(named).collect(),
        focus: None,
    }
}

#[test]
fn what_ended_a_makers_run_is_said_in_words() {
    let failed = TaskStatus::Failed {
        message: "The model refused.".to_owned(),
    };
    assert_eq!(
        unfinished(&failed, false),
        "The agent maker's run failed: The model refused"
    );
    assert_eq!(unfinished(&failed, true), unfinished(&failed, false));
    assert_eq!(
        unfinished(&TaskStatus::Cancelled, true),
        "The agent maker's run was stopped before it gave a hookup (you or the Project Agent \
         stopped it)"
    );
    assert_eq!(
        unfinished(&TaskStatus::Cancelled, false),
        "The agent maker's run ended without a hookup (cancelled)"
    );
}

#[test]
fn a_saved_hookup_says_how_it_is_run_and_what_it_reads_and_makes() {
    let mut hookup: Hookup = toml::from_str(
        r#"
schema = 2
id = "frame-artist"
name = "Frame artist"
blueprint = "polywright-make-image"
for = "frame"

[inputs]
task = "frame.shot"
references = "frame.cast.portrait"

[outputs]
image = "frame.picture"
"#,
    )
    .unwrap();
    assert_eq!(
        hooked_words(&hookup),
        "It is a hookup of the block polywright-make-image: give it frame items in `items`, \
         and it reads frame.cast.portrait, frame.shot and lands what it makes on frame.picture."
    );
    // Each piece of an input filled from several is said.
    let pieces = ["frame.cast.portrait", "frame.lead.portrait"];
    let pieces = pieces.iter().map(|at| at.parse().unwrap()).collect();
    let pieces = polywright_core::hookup::InputPieces::new(pieces).unwrap();
    hookup.inputs.insert("references".to_owned(), pieces);
    assert_eq!(
        hooked_words(&hookup),
        "It is a hookup of the block polywright-make-image: give it frame items in `items`, \
         and it reads frame.cast.portrait, frame.lead.portrait, frame.shot and lands what it \
         makes on frame.picture."
    );
    hookup.inputs.clear();
    assert_eq!(
        hooked_words(&hookup),
        "It is a hookup of the block polywright-make-image: give it frame items in `items`, \
         and it reads the words it is started with and lands what it makes on frame.picture."
    );
    // An agent for the whole project is run with no target.
    let whole = Hookup::for_project("reviewer", "Reviewer", "polywright-make-text");
    assert_eq!(
        hooked_words(&whole),
        "It is a hookup of the block polywright-make-text: it works on the project as a whole, \
         so run it with no target, saying what to do in the task; any items you name are told \
         to it in words."
    );
}
