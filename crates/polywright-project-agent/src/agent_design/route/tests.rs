//! Which block serves an agent, by what the piece it makes is kept as.

use panel_spec::contract::{ALL, ContractRef};
use polywright_core::kind::KindRef;

use super::*;
use crate::agent_design::tests::{asking, studio};

/// The route of an agent that makes `produces` in the studio's kinds, with
/// nothing known of any model's length.
fn routed(produces: &[&str]) -> Result<Routed, Whole> {
    let (catalog, _) = studio();
    route(&asking(produces), &catalog, &[])
}

/// The piece `said` (`kind.piece`) as an agent is aimed at it.
fn aim(said: &str) -> Aim {
    let (kind, piece) = said.split_once('.').unwrap();
    Aim {
        kind: KindId::new(kind).unwrap(),
        piece: piece.to_owned(),
        set: None,
        writes: None,
        file: false,
    }
}

/// The piece `said` as an agent is aimed at it, served by `aim`'s block.
fn piece(said: &str) -> Result<Routed, Whole> {
    Ok(Routed::Piece(aim(said)))
}

/// The piece `said`, made by the set block `set`.
fn set(said: &str, set: &'static str) -> Result<Routed, Whole> {
    Ok(Routed::Piece(Aim {
        set: Some(set),
        ..aim(said)
    }))
}

/// The piece `said`, written whole as `block`'s answer.
fn writes(said: &str, block: &'static str) -> Result<Routed, Whole> {
    Ok(Routed::Piece(Aim {
        writes: Some(block),
        ..aim(said)
    }))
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

#[test]
fn a_set_is_made_by_the_set_block_its_piece_needs() {
    let catalog = with(&SETS);
    let routed = |piece: &str| route(&asking(&[piece]), &catalog, &[]);
    assert_eq!(
        routed("creature.sprite"),
        set("creature.sprite", blocks::MAKE_FRAMES_ID)
    );
    assert_eq!(
        routed("deck.cards"),
        set("deck.cards", blocks::MAKE_PIECES_ID)
    );
    assert_eq!(
        routed("atlas.sheet"),
        set("atlas.sheet", blocks::MAKE_PIECES_ID)
    );
}

#[test]
fn a_file_piece_a_field_shares_its_name_with_is_aimed_at_with_its_mark() {
    // A tile set whose sheet has the name of the tiles its items name: the
    // hookup names the file as `tileset.tiles:file`.
    let sheet = Aim {
        set: Some(blocks::MAKE_PIECES_ID),
        file: true,
        ..aim("tileset.tiles")
    };
    assert_eq!(routed(&["tileset.tiles"]), Ok(Routed::Piece(sheet.clone())));
    assert_eq!(sheet.said(), "tileset.tiles:file");
    assert_eq!(sheet.piece_ref().to_string(), "tileset.tiles:file");
    assert_eq!(sheet.block(), Some(blocks::MAKE_PIECES_ID));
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
    let routed = |piece: &str| route(&asking(&[piece]), &catalog, &ceilings);
    assert_eq!(
        routed("beat.theme"),
        set("beat.theme", blocks::MAKE_LONG_MUSIC_ID)
    );
    assert_eq!(
        routed("scene.ambience"),
        set("scene.ambience", blocks::MAKE_LONG_SOUND_ID)
    );
    assert_eq!(
        routed("scene.narration"),
        set("scene.narration", blocks::MAKE_LONG_SPEECH_ID)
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
        route(&asking(&["scene.film"]), &catalog, &within),
        set("scene.film", blocks::MAKE_LONG_VIDEO_ID)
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
    for said in ["frame.picture", "beat.clip", "beat.theme", "line.voice"] {
        assert_eq!(routed(&[said]), piece(said), "{said}");
    }
    assert_eq!(aim("frame.picture").said(), "frame.picture");
    assert_eq!(aim("frame.picture").block(), None);
    // A kind with one file piece names it without saying so.
    assert_eq!(routed(&["line"]), piece("line.voice"));
    // A piece with no contract is read by the files it takes: pictures
    // alone are a picture block's, anything else no block's.
    assert_eq!(routed(&["frame.sketch"]), piece("frame.sketch"));
    assert_eq!(
        routed(&["frame.attachment"]),
        Err(Whole::Contract("frame.attachment".to_owned(), None))
    );
    // Named twice, it is still one piece.
    assert_eq!(
        routed(&["frame.picture", "frame.picture"]),
        piece("frame.picture")
    );
}

#[test]
fn a_map_data_text_or_code_is_written_whole_as_a_blocks_answer() {
    assert_eq!(
        routed(&["level.map"]),
        writes("level.map", blocks::MAKE_DATA_ID)
    );
    assert_eq!(
        routed(&["beat.script"]),
        writes("beat.script", blocks::MAKE_TEXT_ID)
    );
    let catalog = with(&[r#"
id = "module"
name = "Module"
[[parts]]
name = "source"
accepts = ["text/x-script"]
contract = "code@1"
[[parts]]
name = "notes"
accepts = ["text/markdown", "text/plain"]
[[parts]]
name = "config"
accepts = ["application/json", "application/ld+json"]
[[parts]]
name = "mesh"
accepts = ["model/*"]
contract = "model3d@1"
[[parts]]
name = "drafts"
accepts = ["text/markdown"]
many = true
"#]);
    let routed = |piece: &str| route(&asking(&[piece]), &catalog, &[]);
    assert_eq!(
        routed("module.source"),
        writes("module.source", blocks::MAKE_TEXT_ID)
    );
    assert_eq!(
        routed("module.notes"),
        writes("module.notes", blocks::MAKE_TEXT_ID)
    );
    assert_eq!(
        routed("module.config"),
        writes("module.config", blocks::MAKE_DATA_ID)
    );
    // A 3D model no block makes, and a piece of many texts none writes.
    assert_eq!(
        routed("module.mesh"),
        Err(Whole::Contract(
            "module.mesh".to_owned(),
            Some(Contract::Model3d)
        ))
    );
    assert_eq!(
        routed("module.drafts"),
        Err(Whole::ManyFiles("module.drafts".to_owned()))
    );
    // A piece that keeps many files is a set, whatever each file is.
    assert_eq!(
        route(&asking(&["frame.boards"]), &studio().0, &[]),
        Err(Whole::ManyFiles("frame.boards".to_owned()))
    );
}

#[test]
fn an_agent_that_makes_no_piece_works_on_the_whole_project() {
    // One asked to only read reads and reports.
    let (catalog, _) = studio();
    let mut reader = asking(&[]);
    reader.read_only = true;
    assert_eq!(
        route(&reader, &catalog, &[]),
        Ok(Routed::Project(Work::Reads))
    );
    // One said to only read that names a piece to make is that piece's:
    // what it makes decides.
    let mut drawing = asking(&["frame.picture"]);
    drawing.read_only = true;
    assert_eq!(route(&drawing, &catalog, &[]), piece("frame.picture"));
    // One that names nothing to make changes the project's files.
    assert_eq!(routed(&[]), Ok(Routed::Project(Work::Edits)));
    assert_eq!(Work::Reads.block(), blocks::MAKE_TEXT_ID);
    assert_eq!(Work::Edits.block(), blocks::MAKE_CODE_ID);
}

#[test]
fn an_agent_with_no_file_to_make_or_several_or_unknown_ones_is_refused() {
    // A kind that keeps only fields has no file piece to land on, and the
    // values every kind keeps are not one.
    assert_eq!(routed(&["note"]), Err(Whole::Fields("note".to_owned())));
    assert_eq!(
        routed(&["note.values"]),
        Err(Whole::Fields("note.values".to_owned()))
    );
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
        route(&asked, &catalog, &[ceiling(30.0)]),
        piece("beat.theme")
    );
    assert_eq!(
        route(&asked, &catalog, &[ceiling(10.0)]),
        set("beat.theme", blocks::MAKE_LONG_MUSIC_ID)
    );
    // A ceiling on music says nothing of a spoken line.
    assert_eq!(
        route(&asking(&["line.voice"]), &catalog, &[ceiling(1.0)]),
        piece("line.voice")
    );
}

/// A tile set a map is painted from.
const SHEET: &str = "id = \"sheet\"\nname = \"Sheet\"\n[[parts]]\nname = \"image\"\naccepts = [\"image/*\"]\ncontract = \"tile_sheet@1\"\nspec = { tile_size = 16 }\n";

/// A spec a kind keeps a part of `contract` with.
fn spec_of(contract: Contract) -> toml::Value {
    let text = match contract {
        Contract::Image | Contract::Video => "width = 64\nheight = 64",
        Contract::TileSheet => "tile_size = 16",
        Contract::SpriteAnimation => {
            "frame_size = \"16x16\"\nstates = [{ name = \"hop\", frames = 6 }]"
        }
        Contract::TileMap => "width = 3\nheight = 1\ntileset = \"tiles\"",
        Contract::Data => "schema = { type = \"object\" }",
        _ => "",
    };
    toml::Value::Table(toml::from_str(text).unwrap())
}

/// Nothing goes to the old agent creator: an agent that makes a piece of
/// any contract, in any purpose a part names, and one that makes none,
/// is served by a block PolyWright ships, or refused with a reason. Each
/// contract a block makes is served, and each one that is refused is one
/// no block makes.
#[test]
fn every_contract_and_purpose_is_served_by_a_block_or_refused_saying_why() {
    let purposes = [
        None,
        Some("illustration"),
        Some("sprite"),
        Some("music"),
        Some("speech"),
        Some("sound_effect"),
        Some("video"),
        Some("3d_model"),
    ];
    let mut served = Vec::new();
    for contract in ALL {
        for purpose in purposes {
            let accepts = contract.accepts();
            let mut part = toml::map::Map::new();
            part.insert("name".into(), "made".into());
            part.insert("accepts".into(), toml::Value::try_from(accepts).unwrap());
            part.insert(
                "contract".into(),
                ContractRef::current(contract).to_string().into(),
            );
            if let Some(purpose) = purpose {
                part.insert("purpose".into(), purpose.into());
            }
            part.insert("spec".into(), spec_of(contract));
            let mut kind = toml::map::Map::new();
            kind.insert("id".into(), "thing".into());
            kind.insert("name".into(), "Thing".into());
            // A map is painted from the tiles of a sheet it links to.
            let tiles: toml::Value = toml::from_str("name = \"tiles\"\nkind = \"sheet\"").unwrap();
            kind.insert("refs".into(), toml::Value::Array(vec![tiles]));
            kind.insert(
                "parts".into(),
                toml::Value::Array(vec![toml::Value::Table(part)]),
            );
            let def: KindDef = toml::Value::Table(kind).try_into().unwrap();
            let sheet: KindDef = toml::from_str(SHEET).unwrap();
            let (catalog, problems) = KindCatalog::with_project(vec![def, sheet]);
            assert_eq!(problems, Vec::new(), "{contract:?}");
            let routed = route(&asking(&["thing.made"]), &catalog, &[]);
            let block = match &routed {
                Ok(Routed::Piece(aim)) => {
                    let block = aim.block().or_else(|| {
                        // Any block that hands back a file of its type.
                        let made = blocks::file_makers().into_iter();
                        let mut made = made.filter(|block| block.workers().is_none());
                        made.next().map(|block| block.id)
                    });
                    block.expect("a block serves it")
                }
                Ok(Routed::Project(work)) => work.block(),
                Err(whole) => {
                    // Refused, saying why: only what no block makes.
                    assert!(!whole.why().is_empty());
                    assert_eq!(
                        contract,
                        Contract::Model3d,
                        "{contract:?} {purpose:?}: {}",
                        whole.why()
                    );
                    continue;
                }
            };
            assert!(blocks::block(block).is_some(), "{block}");
            served.push(contract);
        }
    }
    // Every contract but the 3D model's is served, whatever it is for.
    for contract in ALL.into_iter().filter(|c| *c != Contract::Model3d) {
        assert_eq!(
            served.iter().filter(|served| **served == contract).count(),
            purposes.len(),
            "{contract:?}"
        );
    }
    // And an agent that makes no piece is served too, reading or editing.
    let (catalog, _) = studio();
    let mut reader = asking(&[]);
    for (read_only, work) in [(true, Work::Reads), (false, Work::Edits)] {
        reader.read_only = read_only;
        assert_eq!(route(&reader, &catalog, &[]), Ok(Routed::Project(work)));
    }
}

#[test]
fn why_no_block_serves_an_agent_is_said_in_a_sentence() {
    let piece = || "level.map".to_owned();
    let said = [
        (
            Whole::Several(vec!["a.b".to_owned(), "c.d".to_owned()]),
            "it makes more than one piece (a.b, c.d), and no blueprint of its own can hand each \
             to a block: set up one agent for each piece",
        ),
        (
            Whole::Unknown("poster".to_owned()),
            "it names poster, which the project's kinds lack",
        ),
        (
            Whole::Fields("note".to_owned()),
            "it names note to make, which keeps no file piece to land on, only fields: the \
             Project Agent sets an item's fields itself",
        ),
        (
            Whole::ManyFiles(piece()),
            "level.map keeps many files, and a block hands back one: only a part kept as image@1 \
             is made as a set, a picture a piece",
        ),
        (
            Whole::Contract(piece(), Some(Contract::Model3d)),
            "level.map is kept as model3d, which no block makes",
        ),
        (
            Whole::Contract(piece(), None),
            "level.map takes files that are not one picture, sound, clip, text or JSON file",
        ),
        (
            Whole::Long(piece(), 90.0, 30.0),
            "level.map asks 90 s and one request makes at most 30 s, and no long block makes \
             it in at most 10 segments for what it is for",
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
    // And which block writes a file of it whole, with no contract.
    assert_eq!(
        untyped_writer(&slot(&["text/plain", "text/*"])),
        Some(blocks::MAKE_TEXT_ID)
    );
    assert_eq!(
        untyped_writer(&slot(&["application/json"])),
        Some(blocks::MAKE_DATA_ID)
    );
    assert_eq!(
        untyped_writer(&slot(&["text/plain", "application/json"])),
        None
    );
    assert_eq!(untyped_writer(&slot(&[])), None);
    let named = KindRef {
        kind: KindId::new("frame").unwrap(),
        slot: Some("picture".to_owned()),
    };
    assert_eq!(named.to_string(), "frame.picture");
}
