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

/// The piece `said` (`kind.piece`) as an agent is aimed at it.
fn aim(said: &str) -> Aim {
    let (kind, piece) = said.split_once('.').unwrap();
    Aim {
        kind: KindId::new(kind).unwrap(),
        piece: piece.to_owned(),
    }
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
fn a_set_a_sheet_a_map_or_text_is_designed_whole() {
    let kept = |piece: &str, contract: Contract| {
        assert_eq!(
            routed(&[piece]),
            Err(Whole::Contract(piece.to_owned(), Some(contract))),
            "{piece}"
        );
    };
    kept("creature.sprite", Contract::SpriteAnimation);
    kept("tileset.tiles", Contract::TileSheet);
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
fn a_sound_longer_than_one_request_makes_is_designed_whole() {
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
        Err(Whole::Long("beat.theme".to_owned(), 20.0, 10.0))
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
            "level.map asks 90 s and one request makes at most 30 s, so it is joined from \
             segments, which no block does",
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
