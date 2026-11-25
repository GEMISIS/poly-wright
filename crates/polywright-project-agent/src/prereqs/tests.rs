//! What must exist before a dispatch, on kinds and agents shaped like the
//! two live projects: a game (characters with a reference and a sprite,
//! tile sets, levels) and a movie (characters, locations, beats, frames).

use polywright_backend::tools::DISPATCH_SPECIALIST;
use polywright_context::testing::Seed;
use polywright_core::conversation::{Answer, MessageContent};
use polywright_core::decision::AutonomyLevel;
use polywright_core::kind::{KindDef, KindRef};
use polywright_core::settings::UserSettings;
use polywright_core::store::StateStore;
use polywright_core::worker::{InvokeAsk, PanelCommand};
use polywright_core::{Command, Event};
use polywright_testkit::wait_until;
use serde_json::{Value, json};

use super::*;
use crate::chains::press;
use crate::chains::{CHAINS_FILE, Chains};
use crate::panel_host::Dispatched;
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

fn frame_of(shot: &str) -> Value {
    json!({
        "specialist": "storyboard-artist",
        "title": "Draw the frame",
        "task": "Draw the shot's frame",
        "target": shot,
    })
}

fn sheet_of(character: &str) -> Value {
    json!({
        "specialist": "character-artist",
        "title": "Draw the sheet",
        "task": "Draw the character's sheet",
        "target": character,
        "slot": "sheet",
    })
}

fn dispatching(args: Value, autonomy: AutonomyLevel) -> Harness {
    let mut h = story(
        vec![
            calls(vec![call("d", DISPATCH_SPECIALIST, args)]),
            reply("Started."),
        ],
        autonomy,
    )
    .start();
    let conversation = h.open();
    h.say(&conversation, "Draw the second shot");
    h
}

#[test]
fn a_dispatch_missing_a_piece_is_refused_naming_it_and_its_maker() {
    let mut h = dispatching(frame_of("shot/second"), AutonomyLevel::Balanced);
    h.message("the reply", &|c| matches!(c, MessageContent::Text { .. }));
    let (said, failed) = result_of(&h.requests(2)[1], "d");
    assert!(failed, "{said}");
    assert!(
        said.starts_with(
            "shot/second is made from character/zed's sheet, which is empty, so nothing was \
             started. character-artist makes character/zed's sheet."
        ),
        "{said}"
    );
    assert!(h.rig.backend.started().is_empty());
    h.stop();
    // The shot whose character has her sheet is drawn as before.
    let mut h = dispatching(frame_of("shot/opening"), AutonomyLevel::Autonomous);
    h.task_started();
    h.stop();
}

#[test]
fn the_maker_first_and_the_dispatch_in_its_then_is_one_plan_asked_once() {
    let mut plan = sheet_of("character/zed");
    plan["then"] = json!([frame_of("shot/second")]);
    let mut h = dispatching(plan, AutonomyLevel::Balanced);
    let question = h.question();
    assert!(
        question.prompt.starts_with(
            "Run these 2 steps in order?\n\n1. character-artist: Draw the sheet\n   Draw the \
             character's sheet\n2. storyboard-artist: Draw the frame\n"
        ),
        "{}",
        question.prompt
    );
    let conversation = h.open();
    h.send(Command::AnswerQuestion {
        conversation,
        question: question.id,
        answer: Answer::Option(0),
    });
    let started = h.rig.backend.wait_started(1);
    assert_eq!(started[0].title, "Draw the sheet");
    h.message("the reply", &|c| matches!(c, MessageContent::Text { .. }));
    assert!(!result_of(&h.requests(2)[1], "d").1);
    h.stop();
    // In the other order, the frame is still refused: its step comes
    // before the sheet's.
    let mut plan = frame_of("shot/second");
    plan["then"] = json!([sheet_of("character/zed")]);
    let mut h = dispatching(plan, AutonomyLevel::Autonomous);
    h.message("the reply", &|c| matches!(c, MessageContent::Text { .. }));
    let (said, failed) = result_of(&h.requests(2)[1], "d");
    assert!(failed, "{said}");
    assert!(
        said.starts_with("Step 1 can't run, so nothing was started: shot/second is made from"),
        "{said}"
    );
    h.stop();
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

/// A press of the frame button on the second shot.
fn press() -> InvokeAsk {
    InvokeAsk {
        agent: "storyboard-artist".to_owned(),
        prompt: "Draw it".to_owned(),
        items: vec!["shot/second".to_owned()],
        slot: Some("frame".to_owned()),
        only: true,
        ..InvokeAsk::default()
    }
}

fn pressed(autonomy: AutonomyLevel) -> Unit {
    let unit = story(Vec::new(), autonomy).unit();
    unit.service.open_conversation();
    unit
}

fn question_in(unit: &Unit) -> polywright_core::conversation::Question {
    let mut found = None;
    wait_until("the question", &mut || {
        found = unit.link.drain().iter().find_map(question_of);
        found.is_some()
    });
    found.unwrap()
}

#[test]
fn a_press_missing_a_piece_puts_its_maker_in_front_and_asks_once() {
    let unit = pressed(AutonomyLevel::Balanced);
    let service = &unit.service;
    let planned = service.invoke_once("shots", "Shots", &press());
    assert_eq!(
        planned,
        Ok(Dispatched::Planned(
            "It is made from character/zed's sheet, which is empty: answer the question in the \
             conversation to make that first."
                .to_owned()
        ))
    );
    let question = question_in(&unit);
    assert!(
        question.prompt.starts_with(
            "“storyboard-artist on shot/second” is made from character/zed's sheet, which is \
             empty, so that is made first.\n\nRun these 2 steps in order?\n\n1. \
             character-artist: Make character/zed's sheet\n   Make character/zed's sheet from \
             what the item says.\n2. storyboard-artist: storyboard-artist on shot/second\n"
        ),
        "{}",
        question.prompt
    );
    assert!(unit.rig.backend.started().is_empty());
    // A press that lacks several pieces says so, and makes them in one
    // step.
    let third = InvokeAsk {
        items: vec!["shot/third".to_owned()],
        ..press()
    };
    assert!(matches!(
        service.invoke_once("shots", "Shots", &third),
        Ok(Dispatched::Planned(_))
    ));
    let several = question_in(&unit);
    assert!(
        several.prompt.starts_with(
            "“storyboard-artist on shot/third” is made from character/zed's sheet and \
             character/yan's sheet, which are empty, so those are made first.\n\nRun these 2 \
             steps in order?\n\n1. character-artist: Make character/zed's sheet\n   \
             character-artist: Make character/yan's sheet\n2. storyboard-artist: \
             storyboard-artist on shot/third\n"
        ),
        "{}",
        several.prompt
    );
    // A second press meanwhile asks nothing new.
    assert_eq!(
        service.invoke_once("shots", "Shots", &press()),
        Ok(Dispatched::Asked)
    );
    service.panel(PanelCommand::Invoke {
        panel: "shots".to_owned(),
        ask: press(),
    });
    wait_until("the press to be told", &mut || {
        let said = unit.link.drain();
        said.iter()
            .any(|event| matches!(event, Event::Notice { text, .. } if text == press::ASKED))
    });
    let conversation = service.state().current.clone().unwrap();
    service.answer_question(&conversation, &question.id, &Answer::Option(0));
    wait_until("the maker to start", &mut || {
        !unit.rig.backend.started().is_empty()
    });
    let started = unit.rig.backend.started();
    assert_eq!(started[0].title, "Make character/zed's sheet");
    assert_eq!(started[0].specialist, "character-artist");
    // The button stays claimed while its plan runs.
    assert!(matches!(
        service.invoke_once("shots", "Shots", &press()),
        Ok(Dispatched::Going(_))
    ));
    let kept = Chains::new(&unit.rig.project.root).all();
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].call, None);
    assert_eq!(kept[0].steps.len(), 2);
}

#[test]
fn a_press_s_plan_declined_starts_nothing_and_frees_the_button() {
    let unit = pressed(AutonomyLevel::Balanced);
    let service = &unit.service;
    service.panel(PanelCommand::Invoke {
        panel: "shots".to_owned(),
        ask: press(),
    });
    let question = question_in(&unit);
    let conversation = service.state().current.clone().unwrap();
    service.answer_question(&conversation, &question.id, &Answer::Option(1));
    unit.events();
    assert!(unit.rig.backend.started().is_empty());
    assert!(Chains::new(&unit.rig.project.root).all().is_empty());
    // Asked again, it asks again.
    assert!(matches!(
        service.invoke_once("shots", "Shots", &press()),
        Ok(Dispatched::Planned(_))
    ));
    // An answer in other words is no yes.
    let question = question_in(&unit);
    service.answer_question(&conversation, &question.id, &Answer::Option(1));
    // An answer to a question no longer kept does nothing.
    service.press_answered(&conversation, &question, true, "Run them");
    assert!(unit.rig.backend.started().is_empty());
    // A yes while the button's work is going some other way starts no
    // second one, and says so.
    assert!(matches!(
        service.invoke_once("shots", "Shots", &press()),
        Ok(Dispatched::Planned(_))
    ));
    let question = question_in(&unit);
    let key = press().key();
    assert_eq!(service.panels.going.claim(&key, &|_| true), Ok(()));
    service.answer_question(&conversation, &question.id, &Answer::Option(0));
    wait_until("the note", &mut || {
        let said = unit.link.drain();
        said.iter().any(
            |event| matches!(event, Event::Notice { text, .. } if text.contains("already working")),
        )
    });
    assert!(unit.rig.backend.started().is_empty());
    service.panels.going.release(&key);
    // A yes whose first step can't start frees the button and says why.
    assert!(matches!(
        service.invoke_once("shots", "Shots", &press()),
        Ok(Dispatched::Planned(_))
    ));
    let question = question_in(&unit);
    unit.rig.lander.fail("open");
    service.answer_question(&conversation, &question.id, &Answer::Option(0));
    wait_until("the warning", &mut || {
        let said = unit.link.drain();
        said.iter().any(
            |event| matches!(event, Event::Notice { text, .. } if text.contains("did not start")),
        )
    });
    assert_eq!(service.panels.going.claim(&key, &|_| true), Ok(()));
}

#[test]
fn a_press_s_plan_whose_first_step_cannot_start_is_refused_on_the_panel() {
    let unit = pressed(AutonomyLevel::Autonomous);
    unit.rig.lander.fail("open");
    let refused = unit
        .service
        .invoke_once("shots", "Shots", &press())
        .unwrap_err();
    assert!(
        refused
            .said
            .starts_with("“Make character/zed's sheet” did not start: "),
        "{}",
        refused.said
    );
    assert!(Chains::new(&unit.rig.project.root).all().is_empty());
    // Nor does it start when its maker waits for a model: the request
    // for one is raised, and the press is told.
    let unit = pressed(AutonomyLevel::Autonomous);
    unit.rig.backend.inner.on_models(Ok(vec![muse()]));
    let refused = unit
        .service
        .invoke_once("shots", "Shots", &press())
        .unwrap_err();
    assert!(
        refused.said.contains("No model you set up handles what"),
        "{}",
        refused.said
    );
}

#[test]
fn a_press_s_plan_starts_at_once_where_nothing_asks_and_its_own_task_last() {
    let unit = pressed(AutonomyLevel::Autonomous);
    let service = &unit.service;
    service.panel(PanelCommand::Invoke {
        panel: "shots".to_owned(),
        ask: press(),
    });
    wait_until("the maker to start", &mut || {
        !unit.rig.backend.started().is_empty()
    });
    let said = unit.events().iter().find_map(|event| match event {
        Event::Notice { text, .. } if text.contains("made first") => Some(text.clone()),
        _ => None,
    });
    assert_eq!(
        said.unwrap(),
        "It is made from character/zed's sheet, which is empty, so that is made first: it \
         follows by itself once that has landed."
    );
    // The maker's task failing drops the press's own, says so in the
    // conversation, and frees the button.
    let maker = unit.rig.backend.started()[0].task.clone();
    unit.rig.backend.emit(
        &maker,
        polywright_backend::TaskEvent::Finished {
            task: maker.clone(),
            status: polywright_core::task::TaskStatus::Failed {
                message: "no model".to_owned(),
            },
            result: None,
        },
    );
    let mut notice = None;
    wait_until("the plan's report", &mut || {
        notice = unit.link.drain().iter().find_map(|event| match event {
            Event::MessageAdded { message, .. } => match &message.content {
                MessageContent::Notice { text, .. } if text.starts_with("The plan") => {
                    Some(text.clone())
                }
                _ => None,
            },
            _ => None,
        });
        notice.is_some()
    });
    assert!(
        notice
            .unwrap()
            .contains("2. storyboard-artist: storyboard-artist on shot/second")
    );
    unit.events();
    assert!(matches!(
        service.invoke_once("shots", "Shots", &press()),
        Ok(Dispatched::Planned(_))
    ));
}

#[test]
fn a_press_s_own_task_starts_as_the_press_starts_it_once_the_pieces_are_there() {
    let unit = pressed(AutonomyLevel::Autonomous);
    let service = &unit.service;
    assert!(matches!(
        service.invoke_once("shots", "Shots", &press()),
        Ok(Dispatched::Planned(_))
    ));
    wait_until("the maker to start", &mut || {
        !unit.rig.backend.started().is_empty()
    });
    // The sheet lands (here, saved as it would be), and the plan moves on.
    let mut zed = item_with("character/zed", &["sheet"], &[]);
    zed.parts[0] = part("sheet", "art/mira.png", "image/png", &png());
    unit.rig.store.inner.save_item(&zed).unwrap();
    let mut chain = service.chains().all().remove(0);
    let maker = chain.steps[0].tasks[0].task.clone();
    let states = (
        crate::chains::StepState::Running,
        crate::chains::StepState::Landed,
    );
    service.chains().mark(&chain.id, &maker, states);
    service.next_step(&chain.id);
    wait_until("the press's own task", &mut || {
        unit.rig.backend.started().len() == 2
    });
    let own = &unit.rig.backend.started()[1];
    assert_eq!(own.title, "storyboard-artist on shot/second");
    assert!(
        own.context
            .iter()
            .any(|(name, text)| name == "panel" && text == "Shots")
    );
    // The button shows that task going now.
    chain = service.chains().all().remove(0);
    assert_eq!(chain.steps[1].tasks[0].task, own.task);
    assert!(matches!(
        service.invoke_once("shots", "Shots", &press()),
        Ok(Dispatched::Going(title)) if title == "storyboard-artist on shot/second"
    ));
    let file = unit.rig.project.root.join(".polywright").join(CHAINS_FILE);
    assert!(file.is_file());
}

#[test]
fn a_press_whose_pieces_need_more_steps_than_a_plan_takes_is_refused() {
    let unit = pressed(AutonomyLevel::Autonomous);
    let service = &unit.service;
    // Each maker waits on another, five deep: a plan takes four steps.
    let store = &unit.rig.store.inner;
    store
        .save_kind(&kind_of("a", &["x"], &[("b", "b")]))
        .unwrap();
    store
        .save_kind(&kind_of("b", &["x"], &[("c", "c")]))
        .unwrap();
    store
        .save_kind(&kind_of("c", &["x"], &[("d", "d")]))
        .unwrap();
    store
        .save_kind(&kind_of("d", &["x"], &[("e", "e")]))
        .unwrap();
    store.save_kind(&kind_of("e", &["x"], &[])).unwrap();
    for (id, consumes, produces) in [
        ("a-maker", "b.x", "a.x"),
        ("b-maker", "c.x", "b.x"),
        ("c-maker", "d.x", "c.x"),
        ("d-maker", "e.x", "d.x"),
        ("e-maker", "", "e.x"),
    ] {
        let consumes: Vec<&str> = consumes
            .split(' ')
            .filter(|text| !text.is_empty())
            .collect();
        store
            .save_specialist(&agent(id, &consumes, &[produces]))
            .unwrap();
    }
    store.save_item(&item("e/one")).unwrap();
    store
        .save_item(&item_with("d/one", &[], &[("e", "e/one")]))
        .unwrap();
    store
        .save_item(&item_with("c/one", &[], &[("d", "d/one")]))
        .unwrap();
    store
        .save_item(&item_with("b/one", &[], &[("c", "c/one")]))
        .unwrap();
    store
        .save_item(&item_with("a/one", &[], &[("b", "b/one")]))
        .unwrap();
    let deep = InvokeAsk {
        agent: "a-maker".to_owned(),
        items: vec!["a/one".to_owned()],
        slot: Some("x".to_owned()),
        only: true,
        ..InvokeAsk::default()
    };
    let refused = service.invoke_once("shots", "Shots", &deep).unwrap_err();
    assert_eq!(refused.said, press::TOO_DEEP);
    // And the button is free again.
    assert!(service.invoke_once("shots", "Shots", &deep).is_err());
}
