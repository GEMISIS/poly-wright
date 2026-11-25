//! What must exist before a dispatch, on kinds and agents shaped like the
//! two live projects: a game (characters with a reference and a sprite,
//! tile sets, levels) and a movie (characters, locations, beats, frames).

use polywright_context::testing::Seed;
use polywright_core::decision::AutonomyLevel;
use polywright_core::kind::{KindDef, KindRef};
use polywright_core::settings::UserSettings;
use polywright_core::store::StateStore;

use super::*;
use crate::tests::kinds::*;
use crate::tests::support::*;

/// A kind `id` with `parts`, each taking pictures, and `refs` as
/// `(name, kind)`.
fn kind_of(id: &str, parts: &[&str], refs: &[(&str, &str)]) -> KindDef {
    let mut text = format!("id = \"{id}\"\nname = \"{id}\"\n");
    for part in parts {
        text.push_str(&format!(
            "[[parts]]\nname = \"{part}\"\naccepts = [\"image/*\"]\n"
        ));
    }
    for (name, to) in refs {
        text.push_str(&format!(
            "[[refs]]\nname = \"{name}\"\nkind = \"{to}\"\nmany = true\n"
        ));
    }
    toml::from_str(&text).unwrap()
}

/// `kind.slot`, or the whole kind for a name with no dot.
fn named(text: &str) -> KindRef {
    let (of, slot) = match text.split_once('.') {
        Some((of, slot)) => (of, Some(slot.to_owned())),
        None => (text, None),
    };
    KindRef {
        kind: kind(of),
        slot,
    }
}

/// An agent `id` working from `consumes` and making `produces`.
fn agent(id: &str, consumes: &[&str], produces: &[&str]) -> ProjectSpecialist {
    ProjectSpecialist {
        id: id.to_owned(),
        name: id.to_owned(),
        consumes: consumes.iter().map(|text| named(text)).collect(),
        produces: produces.iter().map(|text| named(text)).collect(),
        ..artist()
    }
}

/// An item `text` whose `filled` pieces hold a picture, linked through
/// each of `links` as `(name, kind/id)`.
fn item_with(text: &str, filled: &[&str], links: &[(&str, &str)]) -> ItemRecord {
    let mut record = item(text);
    for slot in filled {
        record
            .parts
            .push(part(slot, &format!("art/{slot}.png"), "image/png", &png()));
    }
    record.refs = links.iter().map(|(name, to)| link(name, to)).collect();
    record
}

/// A project of `kinds`, `agents` and `items`, and what `by`'s task
/// filling `target`'s `slot` lacks, `made` counted as there.
struct Project {
    catalog: KindCatalog,
    agents: Vec<ProjectSpecialist>,
    items: Vec<ItemRecord>,
}

impl Project {
    fn lacks(&self, by: &str, target: &str, slot: Option<&str>, made: &[Made]) -> Vec<String> {
        let item = |wanted: &ItemKey| {
            self.items
                .iter()
                .find(|item| item.key() == *wanted)
                .cloned()
        };
        let items = |wanted: &KindId| {
            let of = self.items.iter().filter(|item| item.kind == *wanted);
            of.cloned().collect()
        };
        let model = Model {
            catalog: &self.catalog,
            agents: &self.agents,
            item: &item,
            items: &items,
        };
        let by = self.agents.iter().find(|agent| agent.id == by).unwrap();
        let target = item(&key(target)).unwrap();
        missing(&model, by, (&target, slot), made)
            .iter()
            .map(|piece| format!("{} by {}", piece.words(), piece.maker))
            .collect()
    }
}

/// The game: nothing drawn yet.
fn game() -> Project {
    Project {
        catalog: KindCatalog::with_project(vec![
            kind_of("character", &["reference", "sprite"], &[]),
            kind_of("tileset", &["sheet"], &[]),
            kind_of("level", &["map"], &[("tileset", "tileset")]),
        ])
        .0,
        agents: vec![
            agent("character-artist", &[], &["character.reference"]),
            agent(
                "sprite-animator",
                &["character.reference"],
                &["character.sprite"],
            ),
            agent("tile-artist", &[], &["tileset.sheet"]),
            agent("level-designer", &["tileset.sheet"], &["level.map"]),
        ],
        items: vec![
            item_with("character/wizard", &[], &[]),
            item_with("tileset/forest", &[], &[]),
            item_with("level/one", &[], &[("tileset", "tileset/forest")]),
        ],
    }
}

/// The movie: one beat with two frames, its character and its place,
/// nothing drawn yet.
fn movie() -> Project {
    let frame_links = [
        ("beat", "beat/01"),
        ("characters", "character/nia"),
        ("location", "location/lighthouse"),
    ];
    Project {
        catalog: KindCatalog::with_project(vec![
            kind_of("character", &["reference"], &[]),
            kind_of("location", &["reference"], &[]),
            kind_of("beat", &["clip"], &[]),
            kind_of(
                "frame",
                &["picture"],
                &[
                    ("beat", "beat"),
                    ("characters", "character"),
                    ("location", "location"),
                ],
            ),
        ])
        .0,
        agents: vec![
            agent("character-reference-artist", &[], &["character.reference"]),
            agent("location-reference-artist", &[], &["location.reference"]),
            agent(
                "storyboard-artist",
                &["beat", "character", "location"],
                &["frame.picture"],
            ),
            agent(
                "beat-video-generator",
                &["frame", "character", "location"],
                &["beat.clip"],
            ),
        ],
        items: vec![
            item_with("character/nia", &[], &[]),
            item_with("location/lighthouse", &[], &[]),
            item_with("beat/01", &[], &[]),
            item_with("frame/01-01", &[], &frame_links),
            item_with("frame/01-02", &[], &frame_links),
            item_with("frame/02-01", &[], &[("beat", "beat/02")]),
        ],
    }
}

#[test]
fn a_sprite_needs_its_own_item_s_reference_and_a_level_its_tile_set_s_sheet() {
    let mut game = game();
    assert_eq!(
        game.lacks("sprite-animator", "character/wizard", Some("sprite"), &[]),
        ["character/wizard's reference by character-artist"]
    );
    assert_eq!(
        game.lacks("level-designer", "level/one", None, &[]),
        ["tileset/forest's sheet by tile-artist"]
    );
    // What makes a piece needs nothing itself.
    assert!(
        game.lacks("character-artist", "character/wizard", None, &[])
            .is_empty()
    );
    // An earlier step of the same plan counts as there: by its piece, or
    // by its item alone.
    let wizard = (key("character/wizard"), Some("reference".to_owned()));
    assert!(
        game.lacks("sprite-animator", "character/wizard", None, &[wizard])
            .is_empty()
    );
    let forest = (key("tileset/forest"), None);
    assert!(
        game.lacks("level-designer", "level/one", None, &[forest])
            .is_empty()
    );
    let other = (key("tileset/forest"), Some("palette".to_owned()));
    assert_eq!(
        game.lacks("level-designer", "level/one", None, &[other])
            .len(),
        1
    );
    // A filled piece blocks nothing.
    game.items[0] = item_with("character/wizard", &["reference"], &[]);
    assert!(
        game.lacks("sprite-animator", "character/wizard", None, &[])
            .is_empty()
    );
    // Two agents that each work from what the other makes of one item
    // wait on neither, whichever piece is asked for; one that works from
    // another piece is no such loop.
    let loops = |reads: &str, slot: Option<&str>| {
        let mut game = self::game();
        game.agents[0] = agent("character-artist", &[reads], &["character.reference"]);
        game.lacks("sprite-animator", "character/wizard", slot, &[])
            .len()
    };
    assert_eq!(loops("character.sprite", Some("sprite")), 0);
    assert_eq!(loops("character.sprite", None), 0);
    assert_eq!(loops("character", Some("sprite")), 0);
    assert_eq!(loops("character.portrait", Some("sprite")), 1);
    // Nor does a piece nobody makes: it is the user's to supply.
    game.agents.retain(|agent| agent.id != "tile-artist");
    assert!(
        game.lacks("level-designer", "level/one", None, &[])
            .is_empty()
    );
}

#[test]
fn a_frame_needs_its_references_and_a_clip_its_frames_never_the_reverse() {
    let mut movie = movie();
    // The storyboard artist reads the beat too, and never waits on its
    // clip, which is filmed from the frames.
    assert_eq!(
        movie.lacks("storyboard-artist", "frame/01-01", Some("picture"), &[]),
        [
            "character/nia's reference by character-reference-artist",
            "location/lighthouse's reference by location-reference-artist"
        ]
    );
    // The clip is filmed from the frames that link to its beat, and only
    // those; the references are one hop further, and the frames' to ask.
    assert_eq!(
        movie.lacks("beat-video-generator", "beat/01", Some("clip"), &[]),
        [
            "frame/01-01's picture by storyboard-artist",
            "frame/01-02's picture by storyboard-artist"
        ]
    );
    // A piece reached through two of the kinds an agent names is one
    // piece.
    movie.agents[2] = agent(
        "storyboard-artist",
        &["character", "character.reference"],
        &["frame.picture"],
    );
    assert_eq!(
        movie.lacks("storyboard-artist", "frame/01-01", None, &[]),
        ["character/nia's reference by character-reference-artist"]
    );
    // An agent that makes what it works from is no prerequisite of itself.
    movie.agents[2] = agent("storyboard-artist", &["frame"], &["frame"]);
    movie.items[3] = item_with("frame/01-01", &[], &[]);
    assert!(
        movie
            .lacks("storyboard-artist", "frame/01-01", None, &[])
            .is_empty()
    );
}

#[test]
fn the_refusal_names_each_piece_and_who_makes_it() {
    let piece = |item: &str, maker: &str| Missing {
        item: key(item),
        slot: "reference".to_owned(),
        maker: maker.to_owned(),
    };
    let one = [piece("character/nia", "character-reference-artist")];
    assert_eq!(
        refusal(&key("frame/01-01"), Some("picture"), &one),
        "frame/01-01's picture is made from character/nia's reference, which is empty, so \
         nothing was started. character-reference-artist makes character/nia's reference. \
         Dispatch what makes each first, with that item as its target and that piece as its \
         slot, and put this dispatch in `then` of the same call: it starts by itself once they \
         have landed."
    );
    let three = [
        piece("character/nia", "character-reference-artist"),
        piece("character/tam", "character-reference-artist"),
        piece("location/lighthouse", "location-reference-artist"),
    ];
    let said = refusal(&key("frame/01-01"), None, &three);
    assert!(
        said.starts_with(
            "frame/01-01 is made from character/nia's reference, character/tam's reference and \
             location/lighthouse's reference, which are empty, so nothing was started. \
             character-reference-artist makes character/nia's reference; \
             character-reference-artist makes character/tam's reference; \
             location-reference-artist makes location/lighthouse's reference."
        ),
        "{said}"
    );
    assert_eq!(
        pieces(&three[..2]),
        "character/nia's reference and character/tam's reference, which are empty"
    );
    assert_eq!(listed(&[]), "");
}

// ── In the service ─────────────────────────────────────────────────────────

/// The character artist: it draws a character's sheet.
fn sheet_artist() -> ProjectSpecialist {
    agent("character-artist", &[], &["character.sheet"])
}

/// The story, with Zed, who has no sheet yet, the second shot that shows
/// him, and the agents that draw sheets and frames, at `autonomy`.
fn story(steps: Vec<Step>, autonomy: AutonomyLevel) -> Rig {
    let rig = Rig::new(steps).settings(UserSettings {
        autonomy,
        ..UserSettings::default()
    });
    with_story(&rig);
    let store = &rig.store.inner;
    store.save_item(&item("character/zed")).unwrap();
    let second = item_with("shot/second", &[], &[("characters", "character/zed")]);
    store.save_item(&second).unwrap();
    store.save_item(&item("character/yan")).unwrap();
    let third = item_with(
        "shot/third",
        &[],
        &[
            ("characters", "character/zed"),
            ("characters", "character/yan"),
        ],
    );
    store.save_item(&third).unwrap();
    store.save_specialist(&artist()).unwrap();
    store.save_specialist(&sheet_artist()).unwrap();
    rig.backend.inner.on_models(Ok(vec![muse(), brush()]));
    rig
}

#[test]
fn what_a_dispatch_lacks_is_read_only_for_a_project_agent_filling_a_saved_item() {
    let unit = story(Vec::new(), AutonomyLevel::Autonomous).unit();
    let service = &unit.service;
    let args = |specialist: &str, target: Option<&str>| handing(specialist, &[], target);
    // A built-in agent, no target, a target that is no key, an item not
    // saved: nothing is read.
    assert!(
        service
            .missing_for(&args("coder", Some("shot/second")), &[])
            .is_empty()
    );
    assert!(
        service
            .missing_for(&args("storyboard-artist", None), &[])
            .is_empty()
    );
    assert!(
        service
            .missing_for(&args("storyboard-artist", Some("shot")), &[])
            .is_empty()
    );
    assert!(
        service
            .missing_for(&args("storyboard-artist", Some("shot/none")), &[])
            .is_empty()
    );
    // A single handed item of a kind the agent makes is the one it fills.
    let handed = handing("storyboard-artist", &["shot/second"], None);
    let lacking = service.missing_for(&handed, &[]);
    assert_eq!(lacking[0].item, key("character/zed"));
    let problem = service.prerequisite_problem(&handed, &[]).unwrap();
    assert!(problem.starts_with("shot/second is made from"), "{problem}");
    // Kinds that can't be read block nothing here: the dispatch says so
    // where it reads them.
    unit.rig.store.fail.set("load_kinds");
    assert!(service.missing_for(&handed, &[]).is_empty());
    assert_eq!(service.prerequisite_problem(&handed, &[]), None);
    assert_eq!(made_by(&args("coder", None)), None);
    assert_eq!(made_by(&args("coder", Some("shot"))), None);
    assert_eq!(
        made_by(&args("coder", Some("shot/second"))),
        Some((key("shot/second"), None))
    );
}

// ── From a panel's button ──────────────────────────────────────────────────
