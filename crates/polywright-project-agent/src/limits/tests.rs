//! What was seen to be short is held to before anything is spent: by a
//! dispatch, by the gap review, and in what the model designer is told.

use polywright_context::testing::Seed;
use polywright_core::capability::ModelInfo;
use polywright_core::capability::limits::{Limits, documented, note_take};
use polywright_core::item::ItemRecord;
use polywright_core::kind::{KindDef, KindId};
use polywright_core::settings::UserSettings;
use polywright_core::store::StateStore;
use serde_json::json;

use super::*;
use crate::tests::kinds::muse;
use crate::tests::media_lands::{composer, lyria};
use crate::tests::support::{Rig, Unit};
use polywright_core::clock::Timestamp;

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
fn music_over_what_every_music_model_makes_is_refused_at_dispatch() {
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
    // The ceilings say the one thing known: music, 30.8 s.
    let ceilings = unit.service.ceilings();
    let music = ceilings
        .iter()
        .find(|c| c.purpose.as_deref() == Some("music"))
        .unwrap();
    assert_eq!((music.mime.as_str(), music.seconds), ("audio/*", 30.8));
}

#[test]
fn a_dispatch_of_music_longer_than_every_model_makes_is_refused_with_who_sets_it() {
    let unit = project(60, vec![muse(), lyria()], seen_short());
    let args: polywright_backend::tools::DispatchArgs = serde_json::from_value(json!({
        "specialist": "composer",
        "title": "Music",
        "task": "Make the level's music",
        "target": "level/pond-hop",
        "slot": "music",
    }))
    .unwrap();
    let refused = unit.service.items_problem(&args).unwrap();
    assert!(
        refused.starts_with("Not started, so nothing was spent: "),
        "{refused}"
    );
    assert!(refused.contains("own field `seconds`"), "{refused}");
}

#[test]
fn music_within_the_limit_and_media_with_no_length_pass() {
    let unit = project(30, vec![muse(), lyria()], seen_short());
    let refused = |unit: &Unit, target: &str, slot: Option<&str>| {
        unit.service.length_refusal(target, (slot, "composer"))
    };
    assert_eq!(refused(&unit, "level/pond-hop", Some("music")), None);
    // A part that is no sound or clip, or an item nobody can parse, has
    // nothing to refuse.
    assert_eq!(refused(&unit, "level/pond-hop", Some("map")), None);
    assert_eq!(refused(&unit, "no such key", None), None);
    assert_eq!(refused(&unit, "nokind/x", None), None);
    // Nor has an item whose own values break its part's spec.
    let mut odd = ItemRecord::new(
        KindId::new("level").unwrap(),
        polywright_core::ItemId("odd".to_string()),
    );
    odd.fields.insert("seconds".to_owned(), json!("long"));
    unit.rig.store.inner.save_item(&odd).unwrap();
    assert_eq!(refused(&unit, "level/odd", Some("music")), None);
    // Nor has a project whose kinds can't be read.
    let over = project(60, vec![muse(), lyria()], seen_short());
    over.rig.store.fail.set("load_kinds");
    assert_eq!(refused(&over, "level/pond-hop", None), None);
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
    assert!(
        unit.service
            .ceilings()
            .iter()
            .all(|c| c.purpose.as_deref() != Some("music"))
    );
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

/// `limits` with the clip model seen to make 30.8 s of 60 asked and
/// lyria-002 54.9 s of 45 asked.
fn seen_both_ways() -> Limits {
    let mut limits = seen_short();
    note_take(&mut limits, "lyria-002", (45.0, 54.9), Timestamp::now());
    limits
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
         that makes it must make long sounds or clips in segments, each told how the last one \
         ended, which PolyWright joins into this part; or change seconds to 30.8 or less or to 54.9 or more, or connect a model \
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

// ── The media editor's repair ─────────────────────────────────────────

/// The media editor's repair of the level's part `slot`, its last change
/// found short of what its spec holds as `params`.
fn editor_repair(slot: &str, params: &[&str]) -> crate::mend::Repair {
    let diff = crate::mend::RepairDiff {
        check: "audio@1 /seconds".to_string(),
        expected: "60 s".to_string(),
        found: "30.8 s".to_string(),
        repair_hint: String::new(),
        file: None,
        params: params.iter().map(ToString::to_string).collect(),
        off: None,
    };
    crate::mend::Repair {
        item: polywright_core::item::ItemKey::parse("level/pond-hop").unwrap(),
        slot: slot.to_string(),
        agent: polywright_agents::MEDIA_EDITOR_ID.to_string(),
        asked: "Make the theme loop.".to_string(),
        failures: vec![crate::mend::Failure {
            task: polywright_core::TaskId("t".to_string()),
            diffs: vec![diff],
            late: false,
        }],
        repairs: Vec::new(),
        running: false,
        sha256: None,
        exhausted: false,
        conversation: None,
    }
}

/// The media editor's graph, on `model`.
fn editing_on(model: &str) -> serde_json::Value {
    json!({"stages": [{"name": "edit", "model": {"models": [{"model": model}]}}]})
}

#[test]
fn an_editor_s_repair_of_a_length_its_models_are_known_to_miss_is_refused() {
    let unit = project(60, vec![muse(), lyria()], seen_short());
    let service = &unit.service;
    let short = editor_repair("music", &["seconds"]);
    let refusal = service
        .edit_length_refusal(&short, &editing_on("lyria-3-clip-preview"))
        .unwrap();
    assert!(
        refusal
            .said
            .starts_with("Not started, so nothing was spent")
    );
    assert!(refusal.said.contains(&finding(60)), "{}", refusal.said);
    assert_eq!(refusal.held, ["seconds"]);
    // A model nothing is known of may well reach it.
    assert_eq!(
        service.edit_length_refusal(&short, &editing_on("gpt-audio-mini")),
        None
    );
    // A shortfall that isn't its length, a part with no length, an item of
    // no kind the project has: nothing to refuse.
    let format = editor_repair("music", &["format"]);
    let graph = editing_on("lyria-3-clip-preview");
    assert_eq!(service.edit_length_refusal(&format, &graph), None);
    let cover = editor_repair("cover", &["seconds"]);
    assert_eq!(service.edit_length_refusal(&cover, &graph), None);
    let mut elsewhere = editor_repair("music", &["seconds"]);
    elsewhere.item = polywright_core::item::ItemKey::parse("song/one").unwrap();
    assert_eq!(service.edit_length_refusal(&elsewhere, &graph), None);
    // The kinds unreadable: nothing to hold it to.
    unit.rig.store.fail.set("load_kinds");
    assert_eq!(service.edit_length_refusal(&short, &graph), None);
    // Nothing was ever seen short: nothing is read.
    let unit = project(60, vec![muse(), lyria()], Limits::new());
    assert_eq!(unit.service.edit_length_refusal(&short, &graph), None);
}

#[test]
fn the_editor_s_repair_is_not_started_for_a_length_its_models_miss() {
    use crate::mend::{Checked, Finding};
    use polywright_core::task::{FileEdit, ItemPlan, TaskLanding, TaskStatus};
    // The one model that changes sounds was seen to make 30.8 s of 60.
    let mut limits = Limits::new();
    note_take(&mut limits, "sound-forge-1", (60.0, 30.8), Timestamp::now());
    let audio = ModelInfo {
        provider: "acme".to_string(),
        model: "sound-forge-1".to_string(),
        input_types: vec!["text/*".to_string(), "audio/*".to_string()],
        output_types: vec!["audio/*".to_string()],
        ..crate::tests::media_edit::gpt_image()
    };
    let unit = project(60, vec![muse(), audio], limits);
    let root = &unit.rig.project.root;
    std::fs::create_dir_all(root.join("levels")).unwrap();
    std::fs::write(root.join("levels/pond-hop-music.mp3"), b"ID3\x04").unwrap();
    let pond = polywright_core::item::ItemKey::parse("level/pond-hop").unwrap();
    let mut task = crate::tests::records::task(1, TaskStatus::Succeeded, &[]);
    task.conversation = Some(unit.service.open_conversation());
    task.landing = Some(TaskLanding {
        items: Some(ItemPlan {
            repairing: None,
            agent: polywright_agents::MEDIA_EDITOR_ID.to_string(),
            produces: Vec::new(),
            from: Vec::new(),
            target: Some(pond.clone()),
            slot: Some("music".to_string()),
            count: None,
            prompt: "Make the theme loop.".to_string(),
            animation: None,
            pieces: None,
            makes: Vec::new(),
            passed_over: None,
        }),
        edit: Some(FileEdit {
            path: "levels/pond-hop-music.mp3".to_string(),
            mime: "audio/mpeg".to_string(),
            handed: None,
        }),
        ..TaskLanding::default()
    });
    let short = panel_spec::contract::ContractError::new("/seconds", "60 s", "30.8 s")
        .held_by(&["seconds"]);
    let checked = Checked {
        findings: vec![Finding {
            item: pond,
            slot: "music".to_string(),
            errors: vec![short],
            file: None,
            sha256: None,
        }],
        sound: Vec::new(),
    };
    unit.service.mend(&mut task, checked);
    let note = task.result.unwrap().notes[0].clone();
    assert!(note.contains("Not started, so nothing was spent"), "{note}");
    assert!(unit.rig.backend.started().is_empty());
}
