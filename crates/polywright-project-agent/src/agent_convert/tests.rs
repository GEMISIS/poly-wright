//! Converting saved whole-graph agents by code: the agents two live runs
//! designed and the five of run 15's hop game, each to the hookup it
//! becomes, or to Recreate, or left as it is; and each rule of the table
//! on kinds made for it.

use std::path::Path;

use polywright_context::{FsItems, ItemStore};
use polywright_core::capability::ContentNeed;
use polywright_core::clock::Timestamp;
use polywright_core::kind::KindId;
use polywright_core::specialist::SPECIALIST_SCHEMA;
use polywright_core::store::{FsStateStore, StateStore};
use polywright_testkit::projects::{SAVED_AGENT_PROJECTS, hop_run15, saved_agents_project};

use super::*;

/// The kinds and saved agents of the project at `root`.
fn read(root: &Path) -> ((KindCatalog, MimeRegistry), Vec<ProjectSpecialist>) {
    let (catalog, problems) = KindCatalog::with_project(FsItems::new(root).load_kinds().unwrap());
    assert_eq!(problems, Vec::new());
    let agents = FsStateStore::new(root).load_specialists().unwrap();
    ((catalog, MimeRegistry::builtin()), agents)
}

/// Each agent of the project at `root` with what it becomes, with
/// `ceilings` known.
fn verdicts(root: &Path, ceilings: &[Ceiling]) -> Vec<(String, Verdict)> {
    let ((catalog, registry), agents) = read(root);
    let project = Project {
        catalog: &catalog,
        registry: &registry,
        ceilings,
    };
    agents
        .iter()
        .map(|old| (old.id.clone(), convert(old, &project)))
        .collect()
}

/// A verdict in a line: the hookup's block, kind, inputs and outputs for
/// one that converts; the outcome and why for the others.
fn line(verdict: &Verdict) -> String {
    match verdict {
        Verdict::Convert(hookup) => {
            fn wired(pairs: impl Iterator<Item = (String, String)>) -> String {
                let pairs = pairs.map(|(name, at)| format!("{name}={at}"));
                pairs.collect::<Vec<_>>().join(" ")
            }
            let said =
                |(name, at): (&String, &dyn std::fmt::Display)| (name.clone(), at.to_string());
            let inputs = hookup.inputs.iter().map(|(n, at)| said((n, at)));
            let outputs = hookup.outputs.iter().map(|(n, at)| said((n, at)));
            format!(
                "{} for {} [{}] -> [{}]",
                hookup.blueprint,
                hookup
                    .for_kind
                    .as_ref()
                    .map_or_else(|| "the project".to_owned(), ToString::to_string),
                wired(inputs),
                wired(outputs)
            )
        }
        Verdict::Recreate(why) => format!("recreate: {why}"),
        Verdict::Stays(why) => format!("stays: {why}"),
    }
}

/// What each saved agent of `project` ([`SAVED_AGENT_PROJECTS`]) becomes.
fn saved(project: &str) -> Vec<(String, String)> {
    let dir = tempfile::tempdir().unwrap();
    saved_agents_project(project, dir.path());
    let found = verdicts(dir.path(), &[]);
    found.iter().map(|(id, v)| (id.clone(), line(v))).collect()
}

/// `(id, line)` pairs as owned strings.
fn owned(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    let owned = pairs
        .iter()
        .map(|(id, line)| ((*id).to_owned(), (*line).to_owned()));
    owned.collect()
}

#[test]
fn the_film_s_four_saved_agents_each_become_a_hookup_of_a_picture_or_video_block() {
    assert_eq!(SAVED_AGENT_PROJECTS, ["movie-live6", "magic-live2"]);
    assert_eq!(
        saved("movie-live6"),
        owned(&[
            // Filmed through the beat's frames in their order, with the
            // cast's references and then the locations' beside them, in the
            // order the old agent consumed them.
            (
                "beat-video-generator",
                "polywright-make-video for beat [frames=beat<frame.picture \
                 references=[beat.characters.reference, beat.locations.reference]] -> \
                 [video=beat.clip]",
            ),
            (
                "character-reference-artist",
                "polywright-make-image for character [] -> [image=character.reference]",
            ),
            (
                "location-reference-artist",
                "polywright-make-image for location [] -> [image=location.reference]",
            ),
            // A frame keeps both its cast's pictures and its one location's,
            // which joins them in the one list of references, so frames
            // keep to their setting as well as their characters.
            (
                "storyboard-artist",
                "polywright-make-image for frame [references=[frame.characters.reference, \
                 frame.location.reference]] -> [image=frame.picture]",
            ),
        ])
    );
}

#[test]
fn the_game_s_saved_agents_become_picture_music_frames_pieces_and_data_hookups() {
    assert_eq!(
        saved("magic-live2"),
        owned(&[
            (
                "character-artist",
                "polywright-make-image for character [] -> [image=character.reference]",
            ),
            // A map is data, which the data block writes as its answer, from
            // the pictures of its tile set and its characters.
            (
                "level-designer",
                "polywright-make-data for level [references=[level.tileset.sheet, \
                 level.characters.reference, level.characters.sprite]] -> [answer=level.map]",
            ),
            // Its need says music; the block made for it.
            (
                "music-composer",
                "polywright-make-music for music [] -> [audio=music.audio]",
            ),
            // The character's own reference is one file, which the frames
            // block's list of references takes as a list of one.
            (
                "sprite-animator",
                "polywright-make-frames for character [references=character.reference] -> \
                 [key_pose=character.sprite]",
            ),
            // A tile set reads no other kind's file through a link.
            (
                "tile-artist",
                "polywright-make-pieces for tileset [] -> [pieces=tileset.sheet]",
            ),
        ])
    );
}

#[test]
fn hop_run15_s_five_agents_convert_or_are_offered_recreate_and_nothing_is_written() {
    let before = std::fs::read_dir(hop_run15().join(".polywright/agents")).unwrap();
    let before: Vec<_> = before.map(|entry| entry.unwrap().path()).collect();
    let texts = |paths: &[std::path::PathBuf]| -> Vec<String> {
        paths
            .iter()
            .map(|p| std::fs::read_to_string(p).unwrap())
            .collect()
    };
    let read_before = texts(&before);
    let found = verdicts(&hop_run15(), &[]);
    let found: Vec<(String, String)> = found.iter().map(|(id, v)| (id.clone(), line(v))).collect();
    assert_eq!(
        found,
        owned(&[
            (
                "composer",
                "polywright-make-music for level [] -> [audio=level.music]",
            ),
            // It makes no piece: it changes the project's files.
            (
                "godot-developer",
                "polywright-make-code for the project [] -> []",
            ),
            (
                "level-designer",
                "polywright-make-data for level [references=level.tileset.sheet] -> \
                 [answer=level.map]",
            ),
            // What its kind's words say it is for.
            (
                "sound-designer",
                "polywright-make-sound for sound_effect [] -> [audio=sound_effect.audio]",
            ),
            (
                "sprite-artist",
                "recreate: it makes more than one piece (hero.sprite, enemy.sprite, \
                 tileset.sheet), and an agent of the new kind makes one piece, so it is set up \
                 again as one for each",
            ),
        ])
    );
    // Reading it changed nothing, and kept nothing.
    assert_eq!(texts(&before), read_before);
    assert!(!hop_run15().join(".polywright/old-agents").exists());
}

#[test]
fn a_track_longer_than_one_request_is_converted_to_the_long_block_for_it() {
    let ceilings = [Ceiling {
        mime: "audio/*".to_owned(),
        purpose: Some("music".to_owned()),
        seconds: 30.0,
    }];
    let found = verdicts(&hop_run15(), &ceilings);
    let composer = found.iter().find(|(id, _)| id == "composer").unwrap();
    assert_eq!(
        line(&composer.1),
        "polywright-make-long-music for level [] -> [joined=level.music]"
    );
}

#[test]
fn an_agent_s_instructions_are_what_it_is_for_and_what_its_work_centres_on() {
    let mut old = agent(&["shot.frame"], &[]);
    assert_eq!(
        instructions(&old),
        "Draws a shot's frame.\n\nWhat its work centres on: the film's look"
    );
    old.description = "  ".to_owned();
    old.focus = Some(" ".to_owned());
    assert_eq!(instructions(&old), "Work as this project's Shot artist.");
    old.focus = None;
    assert_eq!(instructions(&old), "Work as this project's Shot artist.");
}

/// A film's kinds made for the table's rules: shots with a picture, a
/// clip and a sound, characters with a portrait, and scenes whose shots
/// open and close them through two links.
const FILM: [&str; 4] = [
    r#"
id = "character"
name = "Character"
[[parts]]
name = "portrait"
accepts = ["image/*"]
contract = "image@1"
spec = { width = 64, height = 64 }
purpose = "portrait_of_record"
"#,
    r#"
id = "shot"
name = "Shot"
[[parts]]
name = "frame"
accepts = ["image/png"]
contract = "image@1"
spec = { width = 64, height = 64 }
[[parts]]
name = "clip"
accepts = ["video/*"]
contract = "video@1"
spec = { width = 64, height = 64 }
[[parts]]
name = "hum"
accepts = ["audio/*"]
contract = "audio@1"
[[parts]]
name = "voice"
accepts = ["audio/*"]
contract = "audio@1"
[[refs]]
name = "cast"
kind = "character"
many = true
[[refs]]
name = "opens"
kind = "scene"
[[refs]]
name = "closes"
kind = "scene"
"#,
    r#"
id = "scene"
name = "Scene"
[[parts]]
name = "board"
accepts = ["image/*"]
contract = "image@1"
spec = { width = 64, height = 64 }
[[parts]]
name = "notes"
accepts = ["application/json"]
contract = "data@1"
spec = { schema = { type = "object" } }
[[parts]]
name = "script"
accepts = ["text/markdown"]
"#,
    r#"
id = "prop"
name = "Prop"
[[parts]]
name = "mesh"
accepts = ["model/*"]
contract = "model3d@1"
[[parts]]
name = "collider"
accepts = ["model/*"]
contract = "model3d@1"
"#,
];

/// The film's kinds.
fn film() -> (KindCatalog, MimeRegistry) {
    let kinds = FILM
        .iter()
        .map(|text| toml::from_str(text).unwrap())
        .collect();
    let (catalog, problems) = KindCatalog::with_project(kinds);
    assert_eq!(problems, Vec::new());
    (catalog, MimeRegistry::builtin())
}

/// `kind.slot`, or a kind alone, as an agent names it.
fn named(text: &str) -> KindRef {
    let (kind, slot) = match text.split_once('.') {
        Some((kind, slot)) => (kind, Some(slot.to_owned())),
        None => (text, None),
    };
    KindRef {
        kind: KindId::new(kind).unwrap(),
        slot,
    }
}

/// An old agent that makes `produces` from `consumes`.
fn agent(produces: &[&str], consumes: &[&str]) -> ProjectSpecialist {
    ProjectSpecialist {
        schema: SPECIALIST_SCHEMA,
        id: "shot-artist".to_owned(),
        name: "Shot artist".to_owned(),
        description: "Draws a shot's frame.".to_owned(),
        read_only: true,
        focus: Some("the film's look".to_owned()),
        needs: Vec::new(),
        consumes: consumes.iter().map(|text| named(text)).collect(),
        produces: produces.iter().map(|text| named(text)).collect(),
        regions: Vec::new(),
        route: None,
        model_reason: String::new(),
        graph: serde_json::Value::Null,
        stages: Vec::new(),
        roles: Vec::new(),
        created_at: Timestamp::from_unix(1_700_000_000, 0).unwrap(),
    }
}

/// What `old` becomes in the film, in a line.
fn in_film(old: &ProjectSpecialist) -> String {
    let (catalog, registry) = film();
    let project = Project {
        catalog: &catalog,
        registry: &registry,
        ceilings: &[],
    };
    line(&convert(old, &project))
}

#[test]
fn a_picture_or_clip_for_no_purpose_a_block_has_goes_to_the_picture_or_video_block() {
    // The portrait is for a purpose no block is made for.
    assert_eq!(
        in_film(&agent(&["character.portrait"], &[])),
        "polywright-make-image for character [] -> [image=character.portrait]"
    );
    assert_eq!(
        in_film(&agent(&["shot.clip"], &["character"])),
        "polywright-make-video for shot [references=shot.cast.portrait] -> [video=shot.clip]"
    );
}

#[test]
fn a_sound_goes_to_the_block_its_need_names_and_one_that_says_nothing_is_offered_recreate() {
    let mut voice = agent(&["shot.voice"], &[]);
    voice.needs = vec![
        ContentNeed {
            mime: "image/*".to_owned(),
            direction: Direction::Write,
            why: String::new(),
            purpose: Some("illustration".to_owned()),
        },
        ContentNeed {
            mime: "audio/*".to_owned(),
            direction: Direction::Read,
            why: String::new(),
            purpose: Some("music".to_owned()),
        },
        ContentNeed {
            mime: "audio/*".to_owned(),
            direction: Direction::Write,
            why: String::new(),
            purpose: Some("speech".to_owned()),
        },
    ];
    assert_eq!(
        in_film(&voice),
        "polywright-make-speech for shot [] -> [audio=shot.voice]"
    );
    assert_eq!(
        in_film(&agent(&["shot.hum"], &[])),
        "recreate: its hookup of a block wouldn't hold: no block makes `shot.hum`'s sound for \
         a purpose it doesn't say: there are blocks for music, speech and sound effects"
    );
    voice.needs[2].purpose = Some("hum".to_owned());
    assert_eq!(
        in_film(&voice),
        "recreate: its hookup of a block wouldn't hold: no block makes `shot.voice`'s sound for \
         hum: there are blocks for music, speech and sound effects"
    );
}

#[test]
fn a_file_of_the_items_that_link_back_fills_a_list_of_references_through_the_link_it_names() {
    // Shots link to a scene twice, so the link is said; the first fills
    // the references, and the second finds them filled. A kind the
    // project lacks is passed over.
    assert_eq!(
        in_film(&agent(&["scene.board"], &["ghost", "shot.frame"])),
        "polywright-make-image for scene [references=scene<shot.opens.frame] -> \
         [image=scene.board]"
    );
}

#[test]
fn every_consumed_kind_s_pictures_join_one_list_of_references_in_the_order_consumed() {
    // The cast's portraits (a link to many), then the scene each link to
    // one leads to: every reference the old agent read is kept.
    assert_eq!(
        in_film(&agent(&["shot.frame"], &["character", "scene.board"])),
        "polywright-make-image for shot [references=[shot.cast.portrait, shot.opens.board, \
         shot.closes.board]] -> [image=shot.frame]"
    );
    assert_eq!(
        in_film(&agent(&["shot.frame"], &["scene.board", "character"])),
        "polywright-make-image for shot [references=[shot.opens.board, shot.closes.board, \
         shot.cast.portrait]] -> [image=shot.frame]"
    );
}

#[test]
fn several_pieces_a_piece_the_kinds_lack_and_pieces_no_block_makes_are_told_apart() {
    let several = |pieces: &str| {
        format!(
            "recreate: it makes more than one piece ({pieces}), and an agent of the new kind \
             makes one piece, so it is set up again as one for each"
        )
    };
    assert_eq!(
        in_film(&agent(&["shot.frame", "shot.clip"], &[])),
        several("shot.frame, shot.clip")
    );
    assert_eq!(
        in_film(&agent(&["scene.notes", "character.portrait"], &[])),
        several("scene.notes, character.portrait")
    );
    assert_eq!(
        in_film(&agent(&["scene"], &[])),
        several("scene.board, scene.notes, scene.script")
    );
    // Data and text are each a block's now.
    assert_eq!(
        in_film(&agent(&["scene.notes", "scene.script"], &[])),
        several("scene.notes, scene.script")
    );
    assert_eq!(
        in_film(&agent(&["prop"], &[])),
        "stays: it makes more than one piece (prop.mesh, prop.collider), and no block makes \
         any of them"
    );
    assert_eq!(
        in_film(&agent(&["prop.mesh"], &[])),
        "stays: prop.mesh is kept as model3d, which no block makes"
    );
    assert_eq!(
        in_film(&agent(&["ghost.frame"], &[])),
        "recreate: it names ghost.frame, which the project's kinds lack"
    );
}

#[test]
fn an_agent_that_makes_no_piece_becomes_a_reader_or_an_editor_of_the_whole_project() {
    // One that changes files is the code block's.
    let mut editor = agent(&[], &["shot"]);
    editor.read_only = false;
    assert_eq!(
        in_film(&editor),
        "polywright-make-code for the project [] -> []"
    );
    // One that only reads is the text block's, with its own words.
    let mut reader = agent(&[], &["shot"]);
    reader.focus = Some("the opening".to_owned());
    let (catalog, registry) = film();
    let project = Project {
        catalog: &catalog,
        registry: &registry,
        ceilings: &[],
    };
    let Verdict::Convert(hookup) = convert(&reader, &project) else {
        unreachable!("a reader converts")
    };
    assert_eq!(
        (hookup.blueprint.as_str(), hookup.for_kind.as_ref()),
        ("polywright-make-text", None)
    );
    assert_eq!(hookup.description, reader.description);
    assert_eq!(
        hookup.with[INSTRUCTIONS],
        InputValue::Text(format!(
            "{}\n\nWhat its work centres on: the opening",
            reader.description
        ))
    );
    // A reader that makes a piece is that piece's.
    let drawing = agent(&["shot.frame"], &[]);
    assert!(drawing.read_only);
    assert!(in_film(&drawing).starts_with("polywright-make-image for shot"));
}

#[test]
fn a_hookup_that_wouldn_t_hold_is_offered_recreate() {
    let (catalog, registry) = film();
    let project = Project {
        catalog: &catalog,
        registry: &registry,
        ceilings: &[],
    };
    // A long sound's set block can't land on a picture.
    let aim = Aim {
        kind: KindId::new("shot").unwrap(),
        piece: "frame".to_owned(),
        set: Some(blocks::MAKE_LONG_MUSIC_ID),
        writes: None,
        file: false,
    };
    let found = line(&aimed(&agent(&["shot.frame"], &[]), &aim, &project));
    assert!(
        found.starts_with("recreate: its hookup of a block wouldn't hold: the artifact `joined`"),
        "{found}"
    );
}

#[test]
fn references_of_one_file_take_the_first_reference_alone() {
    let (catalog, registry) = film();
    let project = Project {
        catalog: &catalog,
        registry: &registry,
        ceilings: &[],
    };
    let shape = BlueprintShape {
        name: "probe".to_owned(),
        inputs: vec![InputDecl {
            name: REFERENCES.to_owned(),
            kind: InputKind::File {
                accepts: vec!["image/*".to_owned()],
            },
            required: false,
            region: None,
        }],
        ..BlueprintShape::default()
    };
    let shot = catalog.get("shot").unwrap();
    let old = agent(&["shot.frame"], &["scene.board"]);
    let wired = reads(&old, shot, &shape, &project);
    // One file takes one piece: the scene a shot opens, and not the one
    // it closes as well.
    let said: Vec<String> = wired.iter().map(|(n, at)| format!("{n}={at}")).collect();
    assert_eq!(said, ["references=shot.opens.board"]);
}

#[test]
fn only_inputs_of_files_take_a_consumed_kind_s_file() {
    assert!(takes_files(&InputKind::File {
        accepts: Vec::new()
    }));
    assert!(takes_files(&InputKind::List(Box::new(InputKind::File {
        accepts: Vec::new()
    }))));
    assert!(!takes_files(&InputKind::List(Box::new(InputKind::Path))));
    assert!(!takes_files(&InputKind::Text));
}

#[test]
fn each_verdict_offers_what_the_user_can_do() {
    let shot = KindId::new("shot").unwrap();
    let frame = PieceRef::own(&shot, "frame");
    let mut hookup = Hookup::new("a", "A", "polywright-make-image", shot);
    hookup.outputs.insert("image".to_owned(), frame);
    assert_eq!(
        Verdict::Convert(Box::new(hookup)).update(),
        AgentUpdate::Convert {
            block: "polywright-make-image".to_owned(),
            makes: "shot.frame".to_owned(),
        }
    );
    assert_eq!(
        Verdict::Recreate("why".to_owned()).update(),
        AgentUpdate::Recreate {
            why: "why".to_owned()
        }
    );
    // What no block makes can only be recreated: it no longer runs.
    assert_eq!(
        Verdict::Stays("none".to_owned()).update(),
        AgentUpdate::Recreate {
            why: "none".to_owned()
        }
    );
}
