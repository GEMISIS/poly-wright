//! What was seen to be short is held to before anything is spent: by a
//! dispatch, by the gap review, and in what the model designer is told.

use polywright_backend::fake::FakeBackendCall;
use polywright_context::testing::Seed;
use polywright_core::capability::ModelInfo;
use polywright_core::capability::limits::{Limits, documented, note_take};
use polywright_core::item::ItemRecord;
use polywright_core::kind::{KindDef, KindId};
use polywright_core::settings::UserSettings;
use polywright_core::store::StateStore;
use polywright_core::task::{ItemPlan, TaskStatus};
use serde_json::json;

use super::*;
use crate::tests::kinds::muse;
use crate::tests::media_lands::{composer, lyria};
use crate::tests::support::{Rig, Unit};

/// A level kind whose music asks for `seconds`, as live run 16's did.
const LEVEL: &str = r#"
id = "level"
name = "Level"
description = "A playable level."
[[parts]]
name = "music"
accepts = ["audio/*"]
description = "The level's looping theme music."
contract = "audio@1"
spec = { seconds = SECONDS, loop = true }
[[parts]]
name = "cover"
accepts = ["image/*"]
contract = "image@1"
spec = { width = 8, height = 8 }
[layout]
folder = "levels"
file = "{id}-{slot}.{ext}"
"#;

/// A cutscene kind whose clip asks for 12 s at 320x240.
const CUTSCENE: &str = r#"
id = "cutscene"
name = "Cutscene"
description = "A short video between levels."
[[parts]]
name = "clip"
accepts = ["video/*"]
contract = "video@1"
spec = { width = 320, height = 240, seconds = 12 }
"#;

/// A video model.
fn veo() -> ModelInfo {
    ModelInfo {
        model: "veo-3.1-fast".to_string(),
        output_types: vec!["video/*".to_string()],
        ..lyria()
    }
}

/// A second music model, with no record.
fn lyria_002() -> ModelInfo {
    ModelInfo {
        model: "lyria-002".to_string(),
        ..lyria()
    }
}

/// `limits` with Lyria seen to make 30.8 s of 60 asked.
fn seen_short() -> Limits {
    let mut limits = Limits::new();
    note_take(
        &mut limits,
        "lyria-3-clip-preview",
        (60.0, 30.8),
        Timestamp::now(),
    );
    limits
}

/// A project with a level whose music asks `seconds`, an unmade
/// `level/pond-hop`, the composer that makes it, `models` set up, and
/// `limits` seen.
fn project(seconds: u32, models: Vec<ModelInfo>, limits: Limits) -> Unit {
    let rig = Rig::new(Vec::new()).settings(UserSettings {
        limits,
        ..UserSettings::default()
    });
    let level: KindDef = toml::from_str(&LEVEL.replace("SECONDS", &seconds.to_string())).unwrap();
    rig.store.inner.save_kind(&level).unwrap();
    let pond = ItemRecord::new(
        KindId::new("level").unwrap(),
        polywright_core::ItemId("pond-hop".to_string()),
    );
    rig.store.inner.save_item(&pond).unwrap();
    let mut composer = composer();
    composer.produces = vec![polywright_core::kind::KindRef {
        kind: KindId::new("level").unwrap(),
        slot: Some("music".to_string()),
    }];
    rig.store.inner.save_specialist(&composer).unwrap();
    rig.backend.inner.on_models(Ok(models));
    rig.unit()
}

/// The one finding, for the level's music asking `seconds`: its fix the
/// segments and a join.
fn finding(seconds: u32) -> String {
    let error = over_limit(Contract::Audio, f64::from(seconds), 30.8);
    let said = format!("level/pond-hop's music {error}");
    assert!(
        said.contains("segments of at most 30.8 s and join them"),
        "{said}"
    );
    said
}

#[test]
fn music_over_what_every_music_model_makes_is_refused_at_dispatch_and_by_the_gap_review() {
    let unit = project(60, vec![muse(), lyria()], seen_short());
    let refused = unit
        .service
        .length_refusal("level/pond-hop", (Some("music"), "composer"));
    // It says who sets the length for the item and how it is changed: the
    // item's own field, never the kind's spec.
    let set_by = "level/pond-hop's own field `seconds` sets its music's seconds: to change it \
                  for level/pond-hop, save that field, then have its music made again.";
    let said = format!(
        "Not started, so nothing was spent: {}. lyria-3-clip-preview makes up to 30.8 s.",
        finding(60)
    );
    assert_eq!(
        refused,
        Some(LengthRefusal {
            said: said.clone(),
            held: vec!["seconds".to_owned()],
            set_by: vec![set_by.to_owned()],
        })
    );
    assert_eq!(refused.unwrap().whole(), format!("{said} {set_by}"));
    // The part is found without its slot named: the kind's one sound.
    let refused = unit
        .service
        .length_refusal("level/pond-hop", (None, "composer"));
    assert!(refused.is_some());
    // An item not saved yet is held to its kind's spec the same.
    let refused = unit
        .service
        .length_refusal("level/new", (Some("music"), "composer"));
    assert!(refused.is_some());
    // The gap review says so of the unmade part, as it says a part that
    // breaks its contract.
    let stubs = unit.service.subjects().stubs;
    assert_eq!(stubs, vec![finding(60)]);
    // A clip is held to what the video model was seen to make the same.
    let clips = project(60, vec![muse(), veo()], {
        let mut limits = Limits::new();
        note_take(&mut limits, "veo-3.1-fast", (12.0, 8.0), Timestamp::now());
        limits
    });
    let cutscene: KindDef = toml::from_str(CUTSCENE).unwrap();
    clips.rig.store.inner.save_kind(&cutscene).unwrap();
    let refused = clips
        .service
        .length_refusal("cutscene/intro", (None, "composer"))
        .unwrap()
        .whole();
    assert!(
        refused.contains("cutscene/intro's clip at /seconds: expected a clip of at most 8 s,"),
        "{refused}"
    );
    // A part with no ceiling, for another type than the one known, passes
    // the gap review.
    assert!(clips.service.subjects().stubs.is_empty());
    // The ceilings say the one thing known: music, 30.8 s.
    let ceilings = unit.service.ceilings();
    let music = ceilings
        .iter()
        .find(|c| c.purpose.as_deref() == Some("music"))
        .unwrap();
    assert_eq!((music.mime.as_str(), music.seconds), ("audio/*", 30.8));
}

#[test]
fn music_within_the_limit_and_media_with_no_length_pass() {
    let unit = project(30, vec![muse(), lyria()], seen_short());
    assert_eq!(
        unit.service
            .length_refusal("level/pond-hop", (Some("music"), "composer")),
        None
    );
    assert!(unit.service.subjects().stubs.is_empty());
    // A part that is no sound or clip, or an item nobody can parse, has
    // nothing to refuse.
    assert_eq!(
        unit.service
            .length_refusal("level/pond-hop", (Some("map"), "composer")),
        None
    );
    assert_eq!(
        unit.service
            .length_refusal("no such key", (None, "composer")),
        None
    );
    assert_eq!(
        unit.service.length_refusal("nokind/x", (None, "composer")),
        None
    );
    // Nor has a project whose kinds can't be read.
    let over = project(60, vec![muse(), lyria()], seen_short());
    over.rig.store.fail.set("load_kinds");
    assert_eq!(
        over.service
            .length_refusal("level/pond-hop", (None, "composer")),
        None
    );
    let mut task = crate::tests::records::task(1, TaskStatus::Succeeded, &[]);
    task.specialist = "composer".to_string();
    assert_eq!(over.service.made_on(&task, "audio/wav"), None);
}

#[test]
fn a_spec_passes_while_a_model_that_could_make_it_has_no_record() {
    // Two music models set up, one seen short: the other may well make
    // 60 s, so nothing is refused, and the first shortfall will teach it.
    let unit = project(60, vec![muse(), lyria(), lyria_002()], seen_short());
    assert_eq!(
        unit.service
            .length_refusal("level/pond-hop", (Some("music"), "composer")),
        None
    );
    assert!(unit.service.subjects().stubs.is_empty());
    assert!(
        unit.service
            .ceilings()
            .iter()
            .all(|c| c.purpose.as_deref() != Some("music"))
    );
    // And a made part is the contract check's business, not this one's.
    let made = project(60, vec![muse(), lyria()], seen_short());
    let mut pond = made
        .service
        .item(&polywright_core::item::ItemKey::parse("level/pond-hop").unwrap())
        .unwrap()
        .unwrap();
    std::fs::create_dir_all(made.rig.project.root.join("levels")).unwrap();
    let bytes = crate::tests::wrong_files::wav(30.8);
    std::fs::write(
        made.rig.project.root.join("levels/pond-hop-music.wav"),
        &bytes,
    )
    .unwrap();
    pond.parts.push(crate::tests::kinds::part(
        "music",
        "levels/pond-hop-music.wav",
        "audio/wav",
        &bytes,
    ));
    made.rig.store.inner.save_item(&pond).unwrap();
    let stubs = made.service.subjects().stubs;
    assert_eq!(stubs.len(), 1, "{stubs:?}");
    assert!(stubs[0].contains("found one of 30.8 s"), "{stubs:?}");
}

#[test]
fn nothing_is_passed_over_for_a_task_with_no_part_that_asks_a_length() {
    let unit = project(60, vec![muse(), lyria(), lyria_002()], seen_short());
    let agent = unit.service.project_specialist("composer").unwrap();
    let ask = |target: Option<&str>, slot: Option<&str>| {
        let mut args = crate::setup_flow::setup_args("composer", "Compose", String::new());
        args.target = target.map(str::to_string);
        args.slot = slot.map(str::to_string);
        args
    };
    let mut graph = agent.graph.clone();
    let mut plan = Some(ItemPlan::default());
    let mut pass = |args| unit.service.pass_over_short(&args, &mut graph, &mut plan);
    pass(ask(Some("no such key"), None));
    pass(ask(Some("level/pond-hop"), Some("cover")));
    pass(ask(Some("nokind/x"), None));
    pass(ask(None, None));
    assert_eq!(plan, Some(ItemPlan::default()));
    assert_eq!(graph, agent.graph);
    // A task with no plan keeps nothing, and a stage-less agent passes none.
    let mut graph = agent.graph.clone();
    unit.service
        .pass_over_short(&ask(Some("level/pond-hop"), None), &mut graph, &mut None);
    assert_eq!(graph, agent.graph);
}

#[test]
fn a_part_that_takes_one_sound_type_first_still_names_the_models_of_the_stage_that_makes_it() {
    let kind = r#"
id = "tune"
name = "Tune"
description = "A theme."
[[parts]]
name = "music"
accepts = ["audio/mpeg", "audio/*"]
description = "The theme music."
contract = "audio@1"
spec = { seconds = 60, loop = true }
"#;
    let unit = project(60, vec![muse(), lyria()], seen_short());
    let kind: KindDef = toml::from_str(kind).unwrap();
    unit.rig.store.inner.save_kind(&kind).unwrap();
    let refused = unit
        .service
        .length_refusal("tune/theme", (Some("music"), "composer"))
        .unwrap();
    assert!(
        refused
            .said
            .ends_with(". lyria-3-clip-preview makes up to 30.8 s."),
        "{refused:?}"
    );
    assert!(refused.whole().ends_with(
        ". lyria-3-clip-preview makes up to 30.8 s. tune/theme's own field `seconds` sets \
             its music's seconds: to change it for tune/theme, save that field, then have its \
             music made again."
    ));
    // A part that asks no length has nothing to refuse.
    let noise = kind_without_length();
    unit.rig.store.inner.save_kind(&noise).unwrap();
    assert_eq!(
        unit.service
            .length_refusal("noise/rain", (Some("music"), "composer")),
        None
    );
    // Nor does one when the models set up can't be read (the queued answer
    // before this one is spent first).
    unit.rig
        .backend
        .inner
        .on_models(Err(polywright_backend::BackendError::Transport(
            "reset".to_owned(),
        )));
    assert!(unit.service.snapshot().is_ok());
    assert_eq!(
        unit.service
            .length_refusal("tune/theme", (Some("music"), "composer")),
        None
    );
}

/// A kind whose sound asks no length.
fn kind_without_length() -> KindDef {
    let kind = r#"
id = "noise"
name = "Noise"
description = "A background sound."
[[parts]]
name = "music"
accepts = ["audio/*"]
description = "The sound."
contract = "audio@1"
spec = { loop = true }
"#;
    toml::from_str(kind).unwrap()
}

#[test]
fn an_agent_that_waits_for_a_model_is_read_by_its_saved_stage_and_refuses_nothing() {
    let unplugged = ModelInfo {
        configured: false,
        ..lyria()
    };
    let unit = project(60, vec![muse(), unplugged], seen_short());
    assert_eq!(
        unit.service
            .length_refusal("level/pond-hop", (Some("music"), "composer")),
        None
    );
}

#[test]
fn a_stage_that_makes_no_sound_passes_nothing_over() {
    let unit = project(60, vec![muse(), lyria(), lyria_002()], seen_short());
    let mut agent = unit.service.project_specialist("composer").unwrap();
    agent.graph["stages"][1]["model"]["models"] = json!([{"model": "muse-spark-1.3"}]);
    unit.rig.store.inner.save_specialist(&agent).unwrap();
    let mut graph = agent.graph.clone();
    let mut args = crate::setup_flow::setup_args("composer", "Compose", String::new());
    args.target = Some("level/pond-hop".to_string());
    let mut plan = Some(ItemPlan::default());
    unit.service.pass_over_short(&args, &mut graph, &mut plan);
    assert_eq!(plan, Some(ItemPlan::default()));
    assert_eq!(graph, agent.graph);
}

#[test]
fn nothing_seen_short_means_no_ceilings_and_no_model_read() {
    let unit = project(600, vec![muse(), lyria()], Limits::new());
    assert_eq!(unit.service.ceilings(), vec![]);
    assert_eq!(unit.service.known_limits(), json!({}));
    assert_eq!(
        unit.service
            .length_refusal("level/pond-hop", (None, "composer")),
        None
    );
    let read = |call: &polywright_backend::fake::FakeBackendCall| {
        matches!(call, polywright_backend::fake::FakeBackendCall::Models)
    };
    assert!(!unit.rig.backend.calls().iter().any(read), "no model read");
    assert!(unit.service.subjects().stubs.is_empty());
    // Models that can't be read: nothing is known to be short either.
    let blind = project(60, vec![muse(), lyria()], seen_short());
    blind
        .rig
        .backend
        .inner
        .on_models(Err(polywright_backend::BackendError::Unavailable(
            "down".to_string(),
        )));
    // The fake answers its first reply once, then its last from then on.
    assert!(blind.service.snapshot().is_ok());
    assert_eq!(blind.service.ceilings(), vec![]);
}

#[test]
fn the_model_designer_is_told_each_limit_as_structured_json() {
    let unit = project(60, vec![muse(), lyria()], seen_short());
    assert_eq!(
        unit.service.known_limits(),
        json!({"lyria-3-clip-preview": {"seconds": 30.8}})
    );
    // A model with a record of nothing yet is left out.
    let store = &unit.rig.settings.inner;
    let mut settings = polywright_core::settings::SettingsStore::load(store).unwrap();
    settings.limits.insert(
        "lyria-002".to_string(),
        polywright_core::capability::limits::Observed::default(),
    );
    polywright_core::settings::SettingsStore::save(store, &settings).unwrap();
    assert_eq!(
        unit.service.known_limits(),
        json!({"lyria-3-clip-preview": {"seconds": 30.8}})
    );
}

#[test]
fn the_stage_a_family_is_made_by_is_the_routed_stage_that_writes_it() {
    let unit = project(60, vec![muse(), lyria()], Limits::new());
    let mut task = crate::tests::records::task(1, TaskStatus::Succeeded, &[]);
    task.specialist = "composer".to_string();
    assert_eq!(
        unit.service.making_stage(&task, "audio/wav"),
        Some("compose".to_string())
    );
    // No stage of the composer draws; a built-in specialist's task names
    // no project agent; an agent waiting for a model ran on none. None of
    // them asks the run.
    assert_eq!(unit.service.making_stage(&task, "image/png"), None);
    task.run_id = Some("run_1".to_string());
    assert_eq!(unit.service.made_on(&task, "image/png"), None);
    task.specialist = "coder".to_string();
    assert_eq!(unit.service.made_on(&task, "audio/wav"), None);
    let unplugged = ModelInfo {
        configured: false,
        ..lyria()
    };
    let waiting = project(60, vec![muse(), unplugged], Limits::new());
    task.specialist = "composer".to_string();
    assert_eq!(waiting.service.made_on(&task, "audio/wav"), None);
    let calls = unit.rig.backend.inner.calls().into_iter();
    let calls = calls.chain(waiting.rig.backend.inner.calls());
    assert!(
        !calls
            .into_iter()
            .any(|call| matches!(call, FakeBackendCall::AnsweredModels { .. }))
    );
}

#[test]
fn a_task_that_passed_a_model_over_is_laid_to_the_model_its_run_says_answered() {
    use polywright_core::task::{PassedOver, TaskLanding};
    let unit = project(60, vec![muse(), lyria(), lyria_002()], Limits::new());
    let (catalog, _) = unit.service.kinds().unwrap();
    let pond = ItemRecord::new(
        KindId::new("level").unwrap(),
        polywright_core::ItemId("pond-hop".to_string()),
    );
    let mut task = crate::tests::records::task(1, TaskStatus::Succeeded, &[]);
    task.specialist = "composer".to_string();
    let plan = ItemPlan {
        passed_over: Some(PassedOver {
            long: Vec::new(),
            stage: "compose".to_string(),
            asked_ms: 60_000,
            gone: vec![("lyria-3-clip-preview".to_string(), 30_800)],
            started: "lyria-002".to_string(),
        }),
        ..ItemPlan::default()
    };
    task.landing = Some(TaskLanding {
        items: Some(plan),
        ..TaskLanding::default()
    });
    task.run_id = Some("run_1".to_string());
    unit.rig
        .backend
        .inner
        .on_answered_models(Ok(Some(vec!["lyria-002".to_string()])));
    assert_eq!(
        unit.service.made_on(&task, "audio/wav"),
        Some("lyria-002".to_string())
    );
    // Its shortfall is laid to that model, and the one left out has none.
    let wav = crate::tests::wrong_files::wav(45.0);
    unit.service
        .note_take(&task, (&catalog, &pond, "music"), (&wav, "audio/wav"), true);
    let kept = polywright_core::settings::SettingsStore::load(&unit.rig.settings.inner)
        .unwrap()
        .limits;
    assert_eq!(kept["lyria-002"].made(), Some(45.0));
    assert!(!kept.contains_key("lyria-3-clip-preview"));
}

#[test]
fn a_shortfall_is_noted_only_for_a_sound_or_clip_short_of_its_spec_from_a_known_model() {
    let unit = project(60, vec![muse(), lyria()], Limits::new());
    let (catalog, _) = unit.service.kinds().unwrap();
    let pond = ItemRecord::new(
        KindId::new("level").unwrap(),
        polywright_core::ItemId("pond-hop".to_string()),
    );
    let mut task = crate::tests::records::task(1, TaskStatus::Succeeded, &[]);
    task.specialist = "composer".to_string();
    task.run_id = Some("run_1".to_string());
    unit.rig
        .backend
        .inner
        .on_answered_models(Ok(Some(vec!["lyria-3-clip-preview".to_string()])));
    let wav = crate::tests::wrong_files::wav(30.8);
    let seen = |unit: &Unit| {
        polywright_core::settings::SettingsStore::load(&unit.rig.settings.inner)
            .unwrap()
            .limits
    };
    // Bytes that aren't a sound, a picture, and a part with no length: no
    // news.
    let part = (&catalog, &pond, "music");
    unit.service
        .note_take(&task, part, (b"not a sound", "audio/wav"), true);
    let png = crate::tests::support::png();
    unit.service
        .note_take(&task, part, (&png, "image/png"), true);
    unit.service
        .note_take(&task, (&catalog, &pond, "map"), (&wav, "audio/wav"), true);
    assert!(seen(&unit).is_empty());
    // A task that is no project agent's: the model isn't known.
    task.specialist = "coder".to_string();
    unit.service
        .note_take(&task, part, (&wav, "audio/wav"), true);
    assert!(seen(&unit).is_empty());
    // The composer's: noted.
    task.specialist = "composer".to_string();
    unit.service
        .note_take(&task, part, (&wav, "audio/wav"), true);
    let noted = seen(&unit);
    let short = noted["lyria-3-clip-preview"].seconds.as_ref().unwrap();
    assert_eq!((short.asked, short.made), (60.0, 30.8));
    // A shorter shortfall is no news, so nothing is saved; settings that
    // can't be saved are warned about, and the run goes on.
    unit.rig.settings.fail.set("save");
    let shorter = crate::tests::wrong_files::wav(20.0);
    unit.service
        .note_take(&task, part, (&shorter, "audio/wav"), true);
    let longer = crate::tests::wrong_files::wav(40.0);
    unit.service
        .note_take(&task, part, (&longer, "audio/wav"), true);
    unit.rig.settings.fail.clear("save");
    assert_eq!(
        seen(&unit)["lyria-3-clip-preview"]
            .seconds
            .as_ref()
            .unwrap()
            .made,
        30.8
    );
}

/// `limits` with the clip model seen to make 30.8 s of 60 asked and
/// lyria-002 54.9 s of 45 asked.
fn seen_both_ways() -> Limits {
    let mut limits = seen_short();
    note_take(&mut limits, "lyria-002", (45.0, 54.9), Timestamp::now());
    limits
}

#[test]
fn a_take_refused_as_too_long_records_its_model_and_one_that_lands_corrects_it() {
    let unit = project(60, vec![muse(), lyria()], Limits::new());
    let (catalog, _) = unit.service.kinds().unwrap();
    let pond = ItemRecord::new(
        KindId::new("level").unwrap(),
        polywright_core::ItemId("pond-hop".to_string()),
    );
    let mut task = crate::tests::records::task(1, TaskStatus::Succeeded, &[]);
    task.specialist = "composer".to_string();
    task.run_id = Some("run_1".to_string());
    unit.rig
        .backend
        .inner
        .on_answered_models(Ok(Some(vec!["lyria-3-clip-preview".to_string()])));
    let seen = |unit: &Unit| {
        polywright_core::settings::SettingsStore::load(&unit.rig.settings.inner)
            .unwrap()
            .limits
    };
    let part = (&catalog, &pond, "music");
    let long = crate::tests::wrong_files::wav(70.0);
    let short = crate::tests::wrong_files::wav(30.0);
    // A file that is not the model's own take (a joined part, an edit's)
    // teaches nothing, too long or too short.
    unit.service
        .note_take(&task, part, (&long, "audio/wav"), false);
    unit.service
        .note_take(&task, part, (&short, "audio/wav"), false);
    assert!(seen(&unit).is_empty());
    unit.service
        .note_take(&task, part, (&long, "audio/wav"), true);
    let kept = seen(&unit);
    let over = kept["lyria-3-clip-preview"].overrun.as_ref().unwrap();
    assert_eq!((over.asked, over.made), (60.0, 70.0));
    // A part that lands but is no model's own corrects nothing.
    let fits = crate::tests::wrong_files::wav(60.0);
    unit.service
        .note_landed(&task, part, (&fits, "audio/wav"), false);
    assert_eq!(seen(&unit), kept);
    // One the model made that lands where the record says it can't (60 s
    // of 60, under the 70 it was seen to make) drops that record and is
    // kept as landed, and a part with no length asks nothing.
    unit.service.note_landed(
        &task,
        (&catalog, &pond, "cover"),
        (&fits, "image/png"),
        true,
    );
    assert_eq!(seen(&unit), kept);
    unit.service
        .note_landed(&task, part, (&fits, "audio/wav"), true);
    let landed = seen(&unit);
    let clip = &landed["lyria-3-clip-preview"];
    assert!(clip.overrun.is_none(), "{clip:?}");
    let take = clip.reached(60.0).unwrap();
    assert_eq!((take.asked, take.made.round()), (60.0, 60.0));
    // A second landing at the length kept is no news: the file is not
    // read (bytes that are no sound change nothing and fail nothing), and
    // a task that is no project agent's names no model.
    unit.service
        .note_landed(&task, part, (b"not a sound", "audio/wav"), true);
    assert_eq!(seen(&unit), landed);
    task.specialist = "coder".to_string();
    let other = crate::tests::wrong_files::wav(58.0);
    unit.service
        .note_landed(&task, part, (&other, "audio/wav"), true);
    assert_eq!(seen(&unit), landed);
}

#[test]
fn a_landing_that_can_t_be_measured_still_drops_an_overrun_it_shows_wrong() {
    let mut limits = Limits::new();
    note_take(
        &mut limits,
        "lyria-3-clip-preview",
        (60.0, 70.0),
        Timestamp::now(),
    );
    let unit = project(60, vec![muse(), lyria()], limits);
    let (catalog, _) = unit.service.kinds().unwrap();
    let pond = ItemRecord::new(
        KindId::new("level").unwrap(),
        polywright_core::ItemId("pond-hop".to_string()),
    );
    let mut task = crate::tests::records::task(1, TaskStatus::Succeeded, &[]);
    task.specialist = "composer".to_string();
    task.run_id = Some("run_1".to_string());
    unit.rig
        .backend
        .inner
        .on_answered_models(Ok(Some(vec!["lyria-3-clip-preview".to_string()])));
    unit.service.note_landed(
        &task,
        (&catalog, &pond, "music"),
        (b"not a sound", "audio/wav"),
        true,
    );
    // The overrun said 60 s is out of reach; it goes, and no take is kept.
    assert!(kept(&unit).is_empty(), "{:?}", kept(&unit));
}

#[test]
fn a_dispatch_between_what_two_recorded_models_make_is_refused_with_both_lengths() {
    let unit = project(45, vec![muse(), lyria(), lyria_002()], seen_both_ways());
    let refused = unit
        .service
        .length_refusal("level/pond-hop", (Some("music"), "composer"))
        .unwrap();
    assert_eq!(
        refused.said,
        "Not started, so nothing was spent: level/pond-hop's music at /seconds: expected a sound \
         of at most 30.8 s or of at least 54.9 s: no model connected that makes it makes a length \
         between, found 45 s. make it in 2 segments of at most 30.8 s and join them: the agent \
         that makes it needs a stage that makes the segments one after another, each told how \
         the last one ended, and a join stage that calls items__media_join with them and names \
         this part; or change seconds to 30.8 or less or to 54.9 or more, or connect a model \
         that makes a sound that long. lyria-3-clip-preview makes up to 30.8 s; lyria-002 makes \
         54.9 s or more."
    );
    assert_eq!(refused.held, vec!["seconds".to_owned()]);
    assert_eq!(
        refused.set_by,
        vec![
            "level/pond-hop's own field `seconds` sets its music's seconds: to change it for \
             level/pond-hop, save that field, then have its music made again."
                .to_owned()
        ]
    );
    // A length the longer model reaches, or one both are too long for and
    // the shorter reaches, is not refused.
    let reached = project(60, vec![muse(), lyria(), lyria_002()], seen_both_ways());
    assert_eq!(
        reached
            .service
            .length_refusal("level/pond-hop", (Some("music"), "composer")),
        None
    );
    let short = project(30, vec![muse(), lyria(), lyria_002()], seen_both_ways());
    assert_eq!(
        short
            .service
            .length_refusal("level/pond-hop", (Some("music"), "composer")),
        None
    );
}

#[test]
fn a_dispatch_at_a_length_a_model_landed_before_is_not_refused_after_one_miss_there() {
    // Live run 11: lyria-002 made 48.17 s of 45 s, then 54.9 s of the same
    // 45 s; the clip model makes up to 30.8 s.
    let mut limits = seen_short();
    note_take(&mut limits, "lyria-002", (45.0, 48.17), Timestamp::now());
    note_take(&mut limits, "lyria-002", (45.0, 54.9), Timestamp::now());
    let unit = project(45, vec![muse(), lyria(), lyria_002()], limits.clone());
    assert_eq!(
        unit.service
            .length_refusal("level/pond-hop", (Some("music"), "composer")),
        None
    );
    // The miss the landed take shows wrong was not kept; the model
    // designer is told the length it landed beside the rest.
    assert_eq!(
        unit.service.known_limits(),
        json!({
            "lyria-002": {"made": [45.0]},
            "lyria-3-clip-preview": {"seconds": 30.8},
        })
    );
    // A correction under the landed length: neither the designer nor a
    // run is told it made 45 s.
    documented::correct(&mut limits, "lyria-002", 30.0, Timestamp::now());
    let corrected = project(45, vec![muse(), lyria(), lyria_002()], limits);
    let told = corrected.service.known_limits();
    assert_eq!(told["lyria-002"].get("made"), None, "{told}");
    assert_eq!(told["lyria-002"]["seconds"], json!(30.0), "{told}");
    // The same miss with no landed take is refused, as before.
    let unit = project(45, vec![muse(), lyria(), lyria_002()], seen_both_ways());
    assert!(
        unit.service
            .length_refusal("level/pond-hop", (Some("music"), "composer"))
            .is_some()
    );
}

#[test]
fn a_dispatch_under_what_every_model_makes_is_refused_with_the_least_and_no_segments() {
    let mut limits = Limits::new();
    note_take(
        &mut limits,
        "lyria-3-clip-preview",
        (10.0, 30.8),
        Timestamp::now(),
    );
    note_take(&mut limits, "lyria-002", (45.0, 54.9), Timestamp::now());
    let unit = project(20, vec![muse(), lyria(), lyria_002()], limits);
    let refused = unit
        .service
        .length_refusal("level/pond-hop", (Some("music"), "composer"))
        .unwrap();
    assert_eq!(
        refused.said,
        "Not started, so nothing was spent: level/pond-hop's music at /seconds: expected a sound \
         of at least 30.8 s: no model connected that makes it makes a shorter one, found 20 s. \
         raise seconds to 30.8 or more, or connect a model that makes a shorter sound. \
         lyria-3-clip-preview makes 30.8 s or more; lyria-002 makes 54.9 s or more."
    );
    assert_eq!(refused.held, vec!["seconds".to_owned()]);
}

#[test]
fn a_model_with_no_record_on_the_side_that_matters_is_tried() {
    // The clip model is short of 45 s, lyria-002 has no record: nothing is
    // refused, and the first take teaches it.
    let unit = project(45, vec![muse(), lyria(), lyria_002()], seen_short());
    assert_eq!(
        unit.service
            .length_refusal("level/pond-hop", (Some("music"), "composer")),
        None
    );
    // Too long for a 30 s ask is no record of what it makes of 90 s.
    let mut limits = Limits::new();
    note_take(
        &mut limits,
        "lyria-3-clip-preview",
        (30.0, 40.0),
        Timestamp::now(),
    );
    let unit = project(90, vec![muse(), lyria()], limits);
    assert_eq!(
        unit.service
            .length_refusal("level/pond-hop", (Some("music"), "composer")),
        None
    );
}

/// A project whose composer lists the clip model then lyria-002, with
/// `limits`, a task of the composer's whose run is `run_1`, and the music
/// part of `level/pond-hop` asking 60 s.
fn moved(limits: Limits) -> (Unit, TaskRecord, KindCatalog, ItemRecord) {
    let unit = project(60, vec![muse(), lyria(), lyria_002()], limits);
    let mut composer = unit.service.project_specialist("composer").unwrap();
    composer.graph["stages"][1]["model"]["models"] =
        json!([{"model": "lyria-3-clip-preview"}, {"model": "lyria-002"}]);
    unit.rig.store.inner.save_specialist(&composer).unwrap();
    let (catalog, _) = unit.service.kinds().unwrap();
    let pond = ItemRecord::new(
        KindId::new("level").unwrap(),
        polywright_core::ItemId("pond-hop".to_string()),
    );
    let mut task = crate::tests::records::task(1, TaskStatus::Succeeded, &[]);
    task.specialist = "composer".to_string();
    task.run_id = Some("run_1".to_string());
    (unit, task, catalog, pond)
}

/// The limits kept in `unit`'s settings.
fn kept(unit: &Unit) -> Limits {
    polywright_core::settings::SettingsStore::load(&unit.rig.settings.inner)
        .unwrap()
        .limits
}

#[test]
fn a_long_take_made_after_the_stage_moved_to_its_next_model_is_laid_to_that_model() {
    // The clip model failed at run time and Leviath moved the stage to
    // lyria-002, which overran: the record is lyria-002's, read from the
    // run, folded to its bare name, and the clip model has none.
    let (unit, task, catalog, pond) = moved(Limits::new());
    unit.rig
        .backend
        .inner
        .on_answered_models(Ok(Some(vec!["google/lyria-002".to_string()])));
    let long = crate::tests::wrong_files::wav(70.0);
    unit.service.note_take(
        &task,
        (&catalog, &pond, "music"),
        (&long, "audio/wav"),
        true,
    );
    let kept = kept(&unit);
    let over = kept["lyria-002"].overrun.as_ref().unwrap();
    assert_eq!((over.asked, over.made), (60.0, 70.0));
    assert!(!kept.contains_key("lyria-3-clip-preview"), "{kept:?}");
    // It was read once, for the stage that writes the music.
    let asked: Vec<_> = unit
        .rig
        .backend
        .inner
        .calls()
        .into_iter()
        .filter(|call| matches!(call, FakeBackendCall::AnsweredModels { .. }))
        .collect();
    assert_eq!(
        asked,
        vec![FakeBackendCall::AnsweredModels {
            run_id: "run_1".to_string(),
            stage: "compose".to_string(),
        }]
    );
}

#[test]
fn a_short_take_made_after_the_stage_moved_to_its_next_model_is_laid_to_that_model() {
    let (unit, task, catalog, pond) = moved(Limits::new());
    unit.rig
        .backend
        .inner
        .on_answered_models(Ok(Some(vec!["lyria-002".to_string()])));
    let short = crate::tests::wrong_files::wav(45.0);
    unit.service.note_take(
        &task,
        (&catalog, &pond, "music"),
        (&short, "audio/wav"),
        true,
    );
    let kept = kept(&unit);
    assert_eq!(kept["lyria-002"].made(), Some(45.0));
    assert!(!kept.contains_key("lyria-3-clip-preview"), "{kept:?}");
}

#[test]
fn a_take_that_lands_after_the_stage_moved_clears_the_record_of_the_model_that_made_it() {
    // Both were seen to overrun 50 s; lyria-002 made 60 s of 60 after the
    // move, so its overrun goes, the take is kept, and the clip model's
    // record stays.
    let mut limits = Limits::new();
    note_take(
        &mut limits,
        "lyria-3-clip-preview",
        (50.0, 70.0),
        Timestamp::now(),
    );
    note_take(&mut limits, "lyria-002", (50.0, 70.0), Timestamp::now());
    let (unit, task, catalog, pond) = moved(limits);
    unit.rig
        .backend
        .inner
        .on_answered_models(Ok(Some(vec!["lyria-002".to_string()])));
    let fits = crate::tests::wrong_files::wav(60.0);
    unit.service.note_landed(
        &task,
        (&catalog, &pond, "music"),
        (&fits, "audio/wav"),
        true,
    );
    let kept = kept(&unit);
    assert!(kept["lyria-002"].overrun.is_none(), "{kept:?}");
    assert_eq!(kept["lyria-002"].landed.len(), 1, "{kept:?}");
    assert!(kept["lyria-3-clip-preview"].overrun.is_some(), "{kept:?}");
}

#[test]
fn a_take_from_a_run_that_did_not_move_is_laid_to_the_model_it_ran_on() {
    let (unit, task, catalog, pond) = moved(Limits::new());
    unit.rig
        .backend
        .inner
        .on_answered_models(Ok(Some(vec!["lyria-3-clip-preview".to_string()])));
    let short = crate::tests::wrong_files::wav(30.8);
    unit.service.note_take(
        &task,
        (&catalog, &pond, "music"),
        (&short, "audio/wav"),
        true,
    );
    let kept = kept(&unit);
    assert_eq!(kept["lyria-3-clip-preview"].made(), Some(30.8));
    assert!(!kept.contains_key("lyria-002"), "{kept:?}");
}

#[test]
fn a_take_whose_run_can_t_say_which_model_made_it_teaches_nothing_and_clears_nothing() {
    let mut limits = Limits::new();
    note_take(
        &mut limits,
        "lyria-3-clip-preview",
        (50.0, 70.0),
        Timestamp::now(),
    );
    let (unit, mut task, catalog, pond) = moved(limits.clone());
    let part = (&catalog, &pond, "music");
    let long = crate::tests::wrong_files::wav(70.0);
    let short = crate::tests::wrong_files::wav(45.0);
    let fits = crate::tests::wrong_files::wav(60.0);
    let try_all = |task: &TaskRecord| {
        unit.service
            .note_take(task, part, (&long, "audio/wav"), true);
        unit.service
            .note_take(task, part, (&short, "audio/wav"), true);
        unit.service
            .note_landed(task, part, (&fits, "audio/wav"), true);
    };
    // A record with no answered try of the stage: none made, every one
    // failed, or a Leviath that keeps none. Then a read that fails.
    unit.rig
        .backend
        .inner
        .on_answered_models(Ok(Some(Vec::new())));
    try_all(&task);
    assert_eq!(kept(&unit), limits);
    unit.rig
        .backend
        .inner
        .on_answered_models(Err(polywright_backend::BackendError::Unavailable(
            "lev is not running".to_string(),
        )));
    try_all(&task);
    assert_eq!(kept(&unit), limits);
    // A task with no run, even one whose record says the model it started
    // on: that is no guess to record.
    use polywright_core::task::{PassedOver, TaskLanding};
    task.run_id = None;
    task.landing = Some(TaskLanding {
        items: Some(ItemPlan {
            passed_over: Some(PassedOver {
                long: Vec::new(),
                stage: "compose".to_string(),
                asked_ms: 60_000,
                gone: Vec::new(),
                started: "lyria-002".to_string(),
            }),
            ..ItemPlan::default()
        }),
        ..TaskLanding::default()
    });
    try_all(&task);
    assert_eq!(kept(&unit), limits);
}

/// A project whose composer lists only the clip model, with a task of the
/// composer's whose run is `run_1`, and the music part asking 60 s.
fn listed_once() -> (Unit, TaskRecord, KindCatalog, ItemRecord) {
    let unit = project(60, vec![muse(), lyria()], Limits::new());
    let (catalog, _) = unit.service.kinds().unwrap();
    let pond = ItemRecord::new(
        KindId::new("level").unwrap(),
        polywright_core::ItemId("pond-hop".to_string()),
    );
    let mut task = crate::tests::records::task(1, TaskStatus::Succeeded, &[]);
    task.specialist = "composer".to_string();
    task.run_id = Some("run_1".to_string());
    (unit, task, catalog, pond)
}

#[test]
fn a_stage_that_lists_one_model_ran_on_it_when_the_record_can_t_say() {
    // A read that fails, and a record with no answered try: the one model
    // listed is the one that ran.
    let (unit, task, catalog, pond) = listed_once();
    let down = polywright_backend::BackendError::Unavailable("lev is down".to_string());
    unit.rig.backend.inner.on_answered_models(Err(down));
    let short = crate::tests::wrong_files::wav(30.8);
    let part = (&catalog, &pond, "music");
    unit.service
        .note_take(&task, part, (&short, "audio/wav"), true);
    assert_eq!(kept(&unit)["lyria-3-clip-preview"].made(), Some(30.8));
    let (unit, task, catalog, pond) = listed_once();
    unit.rig
        .backend
        .inner
        .on_answered_models(Ok(Some(Vec::new())));
    let part = (&catalog, &pond, "music");
    unit.service
        .note_take(&task, part, (&short, "audio/wav"), true);
    assert_eq!(kept(&unit)["lyria-3-clip-preview"].made(), Some(30.8));
    // Two listed, the record silent: none.
    let (unit, task, _, _) = moved(Limits::new());
    let down = polywright_backend::BackendError::Unavailable("lev is down".to_string());
    unit.rig.backend.inner.on_answered_models(Err(down));
    assert_eq!(unit.service.made_on(&task, "audio/wav"), None);
}

#[test]
fn a_record_of_two_models_names_none_though_one_is_listed_now() {
    let (unit, task, catalog, pond) = listed_once();
    let both = vec!["lyria-3-clip-preview".to_string(), "lyria-002".to_string()];
    unit.rig.backend.inner.on_answered_models(Ok(Some(both)));
    let short = crate::tests::wrong_files::wav(30.8);
    unit.service.note_take(
        &task,
        (&catalog, &pond, "music"),
        (&short, "audio/wav"),
        true,
    );
    assert!(kept(&unit).is_empty());
}

#[test]
fn a_run_that_left_models_out_ran_on_the_one_left_when_its_record_can_t_say() {
    use polywright_core::task::{PassedOver, TaskLanding};
    let (unit, mut task, _, _) = moved(Limits::new());
    unit.rig
        .backend
        .inner
        .on_answered_models(Ok(Some(Vec::new())));
    let started = |gone: &[&str], started: &str| {
        Some(TaskLanding {
            items: Some(ItemPlan {
                passed_over: Some(PassedOver {
                    long: Vec::new(),
                    stage: "compose".to_string(),
                    asked_ms: 60_000,
                    gone: gone.iter().map(|m| (m.to_string(), 30_800)).collect(),
                    started: started.to_string(),
                }),
                ..ItemPlan::default()
            }),
            ..TaskLanding::default()
        })
    };
    // The clip model left out, lyria-002 left and started on: that one.
    task.landing = started(&["lyria-3-clip-preview"], "lyria-002");
    assert_eq!(
        unit.service.made_on(&task, "audio/wav"),
        Some("lyria-002".to_string())
    );
    // Started on a model from outside the list: which it had is not known.
    task.landing = started(&["lyria-3-clip-preview", "lyria-002"], "other");
    assert_eq!(unit.service.made_on(&task, "audio/wav"), None);
    // Nothing left out of a list of two: not one.
    task.landing = started(&[], "lyria-3-clip-preview");
    assert_eq!(unit.service.made_on(&task, "audio/wav"), None);
}

#[test]
fn the_takes_of_one_finished_run_read_its_record_once() {
    let (unit, task, catalog, pond) = moved(Limits::new());
    unit.rig
        .backend
        .inner
        .on_answered_models(Ok(Some(vec!["lyria-002".to_string()])));
    let part = (&catalog, &pond, "music");
    let long = crate::tests::wrong_files::wav(70.0);
    unit.service
        .note_take(&task, part, (&long, "audio/wav"), true);
    unit.service
        .note_take(&task, part, (&long, "audio/wav"), true);
    let fits = crate::tests::wrong_files::wav(60.0);
    unit.service
        .note_landed(&task, part, (&fits, "audio/wav"), true);
    let reads = unit.rig.backend.inner.calls().into_iter();
    let reads = reads.filter(|call| matches!(call, FakeBackendCall::AnsweredModels { .. }));
    assert_eq!(reads.count(), 1);
}

#[test]
fn the_model_designer_is_told_the_least_a_model_makes_beside_the_most() {
    let unit = project(60, vec![muse(), lyria()], seen_both_ways());
    assert_eq!(
        unit.service.known_limits(),
        json!({
            "lyria-002": {"least": 54.9},
            "lyria-3-clip-preview": {"seconds": 30.8},
        })
    );
}
