//! Which creator sets an agent up, by what the piece it makes is kept as.

use polywright_core::kind::KindRef;

use super::*;
use crate::agent_design::tests::{asking, studio};

/// The route of an agent that makes `produces` in the studio's kinds, with
/// nothing known of any model's length.
fn routed(produces: &[&str]) -> Result<Aim, Whole> {
    let (catalog, _) = studio();
    route((&asking(produces), None), &catalog, &[], &[])
}

/// The piece `said` (`kind.piece`) as an agent is aimed at it, made by
/// the set block `set`.
fn set(said: &str, set: &'static str) -> Aim {
    Aim {
        set: Some(set),
        ..aim(said)
    }
}

/// The studio's kinds and `more`, as a catalog.
fn with(more: &[&str]) -> KindCatalog {
    let mut kinds = crate::agent_design::tests::studio_kinds();
    kinds.extend(
        more.iter()
            .map(|text| toml::from_str::<KindDef>(text).unwrap()),
    );
    let (catalog, problems) = KindCatalog::with_project(kinds);
    assert_eq!(problems, Vec::new());
    catalog
}

/// A deck of cards, many pictures; a tile set whose sheet is named apart
/// from its tiles; and an ambience, a long narration and a long clip.
const SETS: [&str; 3] = [
    r#"
id = "deck"
name = "Deck"
[[parts]]
name = "cards"
accepts = ["image/*"]
many = true
contract = "image@1"
spec = { width = 64, height = 96, pieces = [{ name = "ace" }, { name = "king" }] }
"#,
    r#"
id = "atlas"
name = "Atlas"
[[parts]]
name = "sheet"
accepts = ["image/*"]
contract = "tile_sheet@1"
spec = { tile_size = 16 }
"#,
    r#"
id = "scene"
name = "Scene"
[[parts]]
name = "ambience"
accepts = ["audio/*"]
contract = "audio@1"
purpose = "sound_effect"
spec = { seconds = 60 }
[[parts]]
name = "narration"
accepts = ["audio/*"]
contract = "audio@1"
purpose = "speech"
spec = { seconds = 60 }
[[parts]]
name = "drone"
accepts = ["audio/*"]
contract = "audio@1"
purpose = "hum"
spec = { seconds = 60 }
[[parts]]
name = "film"
accepts = ["video/*"]
contract = "video@1"
spec = { seconds = 60, width = 640, height = 360 }
"#,
];

/// The piece `said` (`kind.piece`) as an agent is aimed at it.
fn aim(said: &str) -> Aim {
    let (kind, piece) = said.split_once('.').unwrap();
    Aim {
        kind: KindId::new(kind).unwrap(),
        piece: piece.to_owned(),
        set: None,
    }
}

#[test]
fn a_set_is_made_by_the_set_block_its_piece_needs() {
    let catalog = with(&SETS);
    let routed = |piece: &str| route((&asking(&[piece]), None), &catalog, &[], &[]);
    assert_eq!(
        routed("creature.sprite"),
        Ok(set("creature.sprite", blocks::MAKE_FRAMES_ID))
    );
    assert_eq!(
        routed("deck.cards"),
        Ok(set("deck.cards", blocks::MAKE_PIECES_ID))
    );
    assert_eq!(
        routed("atlas.sheet"),
        Ok(set("atlas.sheet", blocks::MAKE_PIECES_ID))
    );
    // A tile set whose sheet has the name of the tiles its items name: a
    // hookup's `tileset.tiles` is that field, never the file.
    assert_eq!(
        routed("tileset.tiles"),
        Err(Whole::Shadowed("tileset.tiles".to_owned()))
    );
}

#[test]
fn a_sound_or_clip_longer_than_one_request_is_made_by_the_long_block_for_it() {
    let catalog = with(&SETS);
    let ceiling = |mime: &str, purpose: Option<&str>, seconds: f64| Ceiling {
        mime: mime.to_owned(),
        purpose: purpose.map(str::to_owned),
        seconds,
    };
    let ceilings = [
        ceiling("audio/*", Some("music"), 10.0),
        ceiling("audio/*", Some("sound_effect"), 30.0),
        ceiling("audio/*", Some("speech"), 30.0),
        ceiling("audio/*", Some("hum"), 30.0),
        ceiling("video/*", Some("video"), 5.0),
        ceiling("video/*", None, 5.0),
    ];
    let routed = |piece: &str| route((&asking(&[piece]), None), &catalog, &ceilings, &[]);
    assert_eq!(
        routed("beat.theme"),
        Ok(set("beat.theme", blocks::MAKE_LONG_MUSIC_ID))
    );
    assert_eq!(
        routed("scene.ambience"),
        Ok(set("scene.ambience", blocks::MAKE_LONG_SOUND_ID))
    );
    assert_eq!(
        routed("scene.narration"),
        Ok(set("scene.narration", blocks::MAKE_LONG_SPEECH_ID))
    );
    assert_eq!(
        routed("scene.film"),
        Err(Whole::Long("scene.film".to_owned(), 60.0, 5.0))
    );
    // No long block makes a hum; nor a clip of more segments than a part
    // is made in.
    assert_eq!(
        routed("scene.drone"),
        Err(Whole::Long("scene.drone".to_owned(), 60.0, 30.0))
    );
    let within = [
        ceiling("video/*", Some("video"), 30.0),
        ceiling("video/*", None, 30.0),
    ];
    assert_eq!(
        route((&asking(&["scene.film"]), None), &catalog, &within, &[]),
        Ok(set("scene.film", blocks::MAKE_LONG_VIDEO_ID))
    );
}

/// A slot that takes no one family has no long block, whatever it asks.
#[test]
fn a_long_block_is_found_only_for_a_family_it_makes() {
    let catalog = with(&SETS);
    let def = catalog.get("scene").unwrap();
    let mixed: PartSlot =
        toml::from_str("name = \"mixed\"\naccepts = [\"audio/*\", \"video/*\"]\n").unwrap();
    assert_eq!(long_block(def, &mixed, (60.0, 30.0)), None);
}

#[test]
fn one_picture_sound_or_clip_is_made_by_one_block() {
    for piece in ["frame.picture", "beat.clip", "beat.theme", "line.voice"] {
        assert_eq!(routed(&[piece]), Ok(aim(piece)), "{piece}");
    }
    assert_eq!(aim("frame.picture").said(), "frame.picture");
    // A kind with one file piece names it without saying so.
    assert_eq!(routed(&["line"]), Ok(aim("line.voice")));
    // A piece with no contract is read by the files it takes: pictures
    // alone are one block's, anything else is not.
    assert_eq!(routed(&["frame.sketch"]), Ok(aim("frame.sketch")));
    assert_eq!(
        routed(&["frame.attachment"]),
        Err(Whole::Contract("frame.attachment".to_owned(), None))
    );
    // Named twice, it is still one piece.
    assert_eq!(
        routed(&["frame.picture", "frame.picture"]),
        Ok(aim("frame.picture"))
    );
}

#[test]
fn a_map_text_or_a_set_no_block_makes_is_designed_whole() {
    let kept = |piece: &str, contract: Contract| {
        assert_eq!(
            routed(&[piece]),
            Err(Whole::Contract(piece.to_owned(), Some(contract))),
            "{piece}"
        );
    };
    kept("level.map", Contract::TileMap);
    kept("beat.script", Contract::Text);
    // A piece that keeps many files is a set, whatever each file is.
    assert_eq!(
        routed(&["frame.boards"]),
        Err(Whole::ManyFiles("frame.boards".to_owned()))
    );
}

#[test]
fn an_agent_with_no_piece_or_several_is_designed_whole() {
    assert_eq!(routed(&[]), Err(Whole::NoPiece));
    // A kind that keeps only fields has no file piece to land on, and the
    // values every kind keeps are not one.
    assert_eq!(routed(&["note"]), Err(Whole::NoPiece));
    assert_eq!(routed(&["note.values"]), Err(Whole::NoPiece));
    assert_eq!(
        routed(&["beat"]),
        Err(Whole::Several(vec![
            "beat.clip".to_owned(),
            "beat.theme".to_owned(),
            "beat.script".to_owned()
        ]))
    );
    assert_eq!(
        routed(&["frame.picture", "line.voice"]),
        Err(Whole::Several(vec![
            "frame.picture".to_owned(),
            "line.voice".to_owned()
        ]))
    );
    // A kind or a piece the project lacks is the creator's checks' to say.
    assert_eq!(
        routed(&["poster"]),
        Err(Whole::Unknown("poster".to_owned()))
    );
    assert_eq!(
        routed(&["frame.poster"]),
        Err(Whole::Unknown("frame.poster".to_owned()))
    );
}

#[test]
fn a_reader_and_a_saved_agents_redesign_are_designed_whole() {
    let (catalog, _) = studio();
    let mut reader = asking(&["frame.picture"]);
    reader.read_only = true;
    assert_eq!(
        route((&reader, None), &catalog, &[], &[]),
        Err(Whole::ReadOnly)
    );
    // Asked for under the id of an agent saved with its graph, it is that
    // agent designed again; under any other id, or none, it is a new one.
    let asked = asking(&["frame.picture"]);
    let graphs = ["frame-artist".to_owned()];
    assert_eq!(
        route((&asked, Some("frame-artist")), &catalog, &[], &graphs),
        Err(Whole::Saved("frame-artist".to_owned()))
    );
    for id in [Some("colorist"), None] {
        assert_eq!(
            route((&asked, id), &catalog, &[], &graphs),
            Ok(aim("frame.picture"))
        );
    }
}

#[test]
fn a_sound_within_one_request_is_one_block_s_and_a_longer_one_a_long_block_s() {
    let (catalog, _) = studio();
    let ceiling = |seconds: f64| Ceiling {
        mime: "audio/*".to_owned(),
        purpose: Some("music".to_owned()),
        seconds,
    };
    let asked = asking(&["beat.theme"]);
    // The theme asks 20 s: within a 30 s request, over a 10 s one.
    assert_eq!(
        route((&asked, None), &catalog, &[ceiling(30.0)], &[]),
        Ok(aim("beat.theme"))
    );
    assert_eq!(
        route((&asked, None), &catalog, &[ceiling(10.0)], &[]),
        Ok(set("beat.theme", blocks::MAKE_LONG_MUSIC_ID))
    );
    // A ceiling on music says nothing of a spoken line.
    assert_eq!(
        route(
            (&asking(&["line.voice"]), None),
            &catalog,
            &[ceiling(1.0)],
            &[]
        ),
        Ok(aim("line.voice"))
    );
}

#[test]
fn why_no_block_serves_an_agent_is_said_in_a_sentence() {
    let piece = || "level.map".to_owned();
    let said = [
        (
            Whole::ReadOnly,
            "it only reads, so it hands back no file to land",
        ),
        (Whole::NoPiece, "it names no file piece it makes"),
        (
            Whole::Several(vec!["a.b".to_owned(), "c.d".to_owned()]),
            "it makes more than one piece (a.b, c.d), and a block hands back one file",
        ),
        (
            Whole::Unknown("poster".to_owned()),
            "it names poster, which the project's kinds lack",
        ),
        (
            Whole::ManyFiles(piece()),
            "level.map keeps many files, and a block hands back one",
        ),
        (
            Whole::Contract(piece(), Some(Contract::TileMap)),
            "level.map is kept as tile_map, which no block makes",
        ),
        (
            Whole::Contract(piece(), None),
            "level.map takes files that are not one picture, sound or clip",
        ),
        (
            Whole::Long(piece(), 90.0, 30.0),
            "level.map asks 90 s and one request makes at most 30 s, and no long block makes \
             it in at most 10 segments for what it is for",
        ),
        (
            Whole::Shadowed(piece()),
            "a field of its kind is also named as level.map, so a hookup can't name the file",
        ),
        (
            Whole::Saved("mapper".to_owned()),
            "\"mapper\" is an agent saved with a graph of its own",
        ),
    ];
    for (whole, words) in said {
        assert_eq!(whole.why(), words);
    }
}

/// What a slot takes decides its family only when every type is of one.
#[test]
fn a_slots_family_is_the_one_every_type_it_takes_is_of() {
    let slot = |accepts: &[&str]| -> PartSlot {
        toml::from_str(&format!("name = \"made\"\naccepts = {accepts:?}\n")).unwrap()
    };
    assert_eq!(family(&slot(&["image/png", "image/*"])), Some("image"));
    assert_eq!(family(&slot(&["audio/mpeg"])), Some("audio"));
    assert_eq!(family(&slot(&["video/*"])), Some("video"));
    assert_eq!(family(&slot(&["image/png", "application/json"])), None);
    assert_eq!(family(&slot(&["text/markdown"])), None);
    assert_eq!(family(&slot(&["*/*"])), None);
    assert_eq!(family(&slot(&[])), None);
    let named = KindRef {
        kind: KindId::new("frame").unwrap(),
        slot: Some("picture".to_owned()),
    };
    assert_eq!(named.to_string(), "frame.picture");
}
