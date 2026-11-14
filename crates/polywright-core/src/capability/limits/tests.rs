use chrono::{DateTime, Utc};
use polywright_context::kind::{Contract, ContractRef, KindDef, KindId, PartSlot};
use serde_json::json;

use super::*;
use crate::capability::ProviderInfo;

fn at() -> DateTime<Utc> {
    DateTime::parse_from_rfc3339("2026-10-29T10:00:00Z")
        .unwrap()
        .to_utc()
}

fn model(provider: &str, id: &str, outputs: &[&str], on: bool) -> ModelInfo {
    ModelInfo {
        provider: provider.to_string(),
        model: id.to_string(),
        display_name: None,
        input_types: vec!["text/*".to_string()],
        output_types: outputs.iter().map(|s| s.to_string()).collect(),
        supports_tools: false,
        context_window: None,
        configured: on,
        pricing: None,
    }
}

/// Two music models set up, one speech model, and a video model nobody
/// connected.
fn models() -> Vec<ModelInfo> {
    vec![
        model("google", "lyria-3-clip-preview", &["audio/*"], true),
        model("google", "lyria-002", &["audio/*"], true),
        model("openai", "gpt-4o-mini-tts", &["audio/*"], true),
        model("google", "veo-3.1-fast", &["video/*"], false),
    ]
}

fn providers() -> Vec<ProviderInfo> {
    Vec::new()
}

/// `limits` with `model` seen to make `made` s when asked for 60.
fn seen(limits: &mut Limits, model: &str, made: f64) {
    assert!(note_take(limits, model, (60.0, made), at()));
}

/// A kind `id` whose part `slot` takes `mime` with `spec`, described by
/// `words`.
fn kind(id: &str, (slot, mime, words): (&str, &str, &str), spec: serde_json::Value) -> KindDef {
    let contract = match mime.starts_with("video") {
        true => Contract::Video,
        false => Contract::Audio,
    };
    KindDef {
        parts: vec![PartSlot {
            name: slot.to_owned(),
            accepts: vec![mime.to_owned()],
            many: false,
            description: words.to_owned(),
            purpose: None,
            contract: Some(ContractRef::current(contract)),
            spec: spec.as_object().cloned().unwrap_or_default(),
        }],
        ..KindDef::new(KindId::new(id).unwrap(), id)
    }
}

#[test]
fn only_a_shortfall_is_noted_by_the_bare_model_and_the_longest_is_kept() {
    let mut limits = Limits::new();
    // A sound that met what was asked, within the tolerance a landed
    // length is held to, never writes.
    assert!(!note_take(
        &mut limits,
        "lyria-3-clip-preview",
        (60.0, 60.0),
        at()
    ));
    assert!(!note_take(
        &mut limits,
        "lyria-3-clip-preview",
        (60.0, 59.6),
        at()
    ));
    assert!(limits.is_empty());
    // A shortfall does, by the model's bare name, however the route names
    // it.
    assert!(note_take(
        &mut limits,
        "google/lyria-3-clip-preview",
        (60.0, 30.8),
        at()
    ));
    assert_eq!(
        limits["lyria-3-clip-preview"].seconds,
        Some(Shortfall {
            asked: 60.0,
            made: 30.8,
            at: at(),
        })
    );
    // A shorter shortfall is no news; a longer one is the most the model
    // was seen to make.
    assert!(!note_take(
        &mut limits,
        "lyria-3-clip-preview",
        (45.0, 30.0),
        at()
    ));
    assert_eq!(
        limits["lyria-3-clip-preview"]
            .seconds
            .as_ref()
            .unwrap()
            .made,
        30.8
    );
    assert!(note_take(
        &mut limits,
        "lyria-3-clip-preview",
        (90.0, 45.0),
        at()
    ));
    assert_eq!(
        limits["lyria-3-clip-preview"]
            .seconds
            .as_ref()
            .unwrap()
            .asked,
        90.0
    );
    assert_eq!(
        limits["lyria-3-clip-preview"]
            .seconds
            .as_ref()
            .unwrap()
            .made,
        45.0
    );
}

#[test]
fn a_part_s_timed_family_is_the_one_its_accepted_types_fall_under() {
    let takes = |types: &[&str]| types.iter().map(|t| t.to_string()).collect::<Vec<_>>();
    assert_eq!(
        timed_family(&takes(&["audio/mpeg", "audio/wav"])),
        Some("audio/*")
    );
    assert_eq!(timed_family(&takes(&["video/mp4"])), Some("video/*"));
    assert_eq!(timed_family(&takes(&["image/png"])), None);
    assert_eq!(timed_family(&[]), None);
}

#[test]
fn a_ceiling_needs_every_maker_s_record_and_is_the_longest_of_them() {
    let makers = &models()[..2];
    let mut limits = Limits::new();
    // Nothing known: no ceiling. One of two makers known: still none, the
    // other may well make it.
    assert_eq!(ceiling(makers, &limits), None);
    seen(&mut limits, "lyria-3-clip-preview", 30.8);
    assert_eq!(ceiling(makers, &limits), None);
    // Both known: the longest either made.
    seen(&mut limits, "lyria-002", 32.5);
    assert_eq!(ceiling(makers, &limits), Some(32.5));
    // No maker at all: nothing to be short.
    assert_eq!(ceiling(&[], &limits), None);
}

#[test]
fn the_ceilings_are_per_family_and_purpose_over_the_models_that_make_each() {
    let (models, providers, order) = (models(), providers(), Vec::<String>::new());
    let catalog = Catalog {
        models: &models,
        providers: &providers,
        order: &order,
    };
    let unfit = UnfitMarks::default();
    // Nothing seen: nothing to say, and no work done.
    assert_eq!(ceilings(&catalog, &unfit, &Limits::new()), vec![]);
    let mut limits = Limits::new();
    seen(&mut limits, "lyria-3-clip-preview", 30.8);
    seen(&mut limits, "lyria-002", 32.5);
    let found = ceilings(&catalog, &unfit, &limits);
    let of = |purpose: Option<&str>| {
        found
            .iter()
            .find(|c| c.mime == "audio/*" && c.purpose.as_deref() == purpose)
            .map(|c| c.seconds)
    };
    // Music: both Lyrias, both known. Audio for no purpose, or for speech:
    // the speech model makes it too, and it has no record, so no ceiling.
    assert_eq!(of(Some("music")), Some(32.5));
    assert_eq!(of(Some("song")), Some(32.5));
    assert_eq!(of(None), None);
    assert_eq!(of(Some("speech")), None);
    // Sound effects: no model set up makes them (the Lyrias avoid them,
    // the speech model too), so nothing is short.
    assert_eq!(of(Some("sound_effect")), None);
    // Video: its one model isn't connected.
    assert!(found.iter().all(|c| c.mime == "audio/*"), "{found:?}");
    // A stage that writes nothing has no makers.
    assert!(makers_of(&StageNeed::default(), &catalog, &unfit).is_empty());
    // A model marked unfit for a purpose is no longer a maker for it.
    let mut marks = UnfitMarks::default();
    marks.mark_unfit("lyria-002", "music", "refused");
    limits.remove("lyria-002");
    let found = ceilings(&catalog, &marks, &limits);
    let music = found.iter().find(|c| c.purpose.as_deref() == Some("music"));
    assert_eq!(music.map(|c| c.seconds), Some(30.8));
}

#[test]
fn a_slot_s_ceiling_is_looked_up_by_its_type_and_the_purpose_its_words_say() {
    let known = vec![
        Ceiling {
            mime: "audio/*".to_string(),
            purpose: Some("music".to_string()),
            seconds: 30.8,
        },
        Ceiling {
            mime: "video/*".to_string(),
            purpose: Some("video".to_string()),
            seconds: 8.0,
        },
    ];
    let music = kind(
        "level",
        ("music", "audio/wav", "the level's theme music"),
        json!({}),
    );
    assert_eq!(
        slot_purpose(&music, &music.parts[0], "audio/wav"),
        Some("music".into())
    );
    assert_eq!(ceiling_of(&known, &music, &music.parts[0]), Some(30.8));
    // The slot's own purpose comes first.
    let mut said = music.clone();
    said.parts[0].purpose = Some("speech".to_string());
    assert_eq!(ceiling_of(&known, &said, &said.parts[0]), None);
    // A clip, by its family; a sound whose words say nothing, by none.
    let clip = kind("shot", ("clip", "video/mp4", "a cutscene"), json!({}));
    assert_eq!(ceiling_of(&known, &clip, &clip.parts[0]), Some(8.0));
    let plain = kind("thing", ("noise", "audio/*", "whatever"), json!({}));
    assert_eq!(ceiling_of(&known, &plain, &plain.parts[0]), None);
    // And the design check reads it through the same lookup: past what
    // the most segments joined make.
    let over = kind(
        "level",
        ("music", "audio/*", "music"),
        json!({"seconds": 600}),
    );
    let ceiling: Ceilings<'_> = &|kind, slot| ceiling_of(&known, kind, slot);
    let errors = polywright_context::kind::contracts::design_errors(&over, &|_| None, ceiling);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert_eq!(errors[0].pointer, "/parts/0/spec/seconds");
    assert!(no_ceiling(&over, &over.parts[0]).is_none());
}

#[test]
fn every_purpose_the_table_names_is_known() {
    let known = purposes::known();
    for purpose in ["music", "speech", "sound_effect", "sprite", "video"] {
        assert!(known.contains(&purpose.to_string()), "{known:?}");
    }
    let mut sorted = known.clone();
    sorted.sort();
    sorted.dedup();
    assert_eq!(known, sorted);
}

/// Limits read the way the settings read them.
#[derive(Deserialize)]
struct Kept {
    #[serde(deserialize_with = "read_kept")]
    limits: Limits,
}

#[test]
fn a_measuring_sample_an_older_polywright_kept_is_dropped_when_read() {
    // A model with only a probe has no record; one with a shortfall beside
    // its probe keeps the shortfall alone.
    let text = r#"
        [limits.lyria-002.probe]
        asked = 2.0
        made = 32.5
        at = "2026-10-30T10:00:00Z"

        [limits.lyria-3-clip-preview.seconds]
        asked = 60.0
        made = 30.8
        at = "2026-10-29T10:00:00Z"

        [limits.lyria-3-clip-preview.probe]
        asked = 2.0
        made = 40.0
        at = "2026-10-30T10:00:00Z"
    "#;
    let kept: Kept = toml::from_str(text).unwrap();
    assert_eq!(kept.limits.len(), 1, "{:?}", kept.limits);
    assert_eq!(kept.limits["lyria-3-clip-preview"].made(), Some(30.8));
    assert_eq!(Observed::default().made(), None);
    // Limits that are no table at all are still refused.
    assert!(toml::from_str::<Kept>("limits = 3").is_err());
}

#[test]
fn a_spec_exceeds_a_limit_only_past_the_band_of_the_limit() {
    // 60 s against a 30.8 s limit is refused; 31 s against 30.4 is within
    // 10% of it and passes, and so is 33 s against 30.
    assert!(exceeds(60.0, 30.8));
    assert!(!exceeds(31.0, 30.4));
    assert!(!exceeds(30.8, 30.0));
    assert!(!exceeds(33.0, 30.0));
    assert!(exceeds(34.0, 30.0));
}

/// The record of `model` in `limits`.
fn record<'a>(limits: &'a Limits, model: &str) -> &'a Observed {
    &limits[model]
}

#[test]
fn a_take_longer_than_asked_is_recorded_as_an_overrun_by_the_bare_model() {
    let mut limits = Limits::new();
    // Live run 10: 45 s asked, 55 s made.
    assert!(note_take(
        &mut limits,
        "google/lyria-3-pro-preview",
        (45.0, 55.0),
        at()
    ));
    let pro = record(&limits, "lyria-3-pro-preview");
    assert_eq!(
        pro.overrun,
        Some(Overrun {
            asked: 45.0,
            made: 55.0,
            at: at(),
        })
    );
    assert_eq!(
        (pro.least(), pro.made(), pro.limit()),
        (Some(55.0), None, None)
    );
}

#[test]
fn a_miss_the_overrun_kept_did_not_predict_replaces_it() {
    // An odd record (8 s of a 5 s ask) says nothing of 45 s: 55 s of 45
    // is learned, and 45 s is out of reach from then on.
    let mut limits = Limits::new();
    assert!(note_take(&mut limits, "pro", (5.0, 8.0), at()));
    assert!(reach(&limits, "pro", 45.0).reaches());
    assert!(note_take(&mut limits, "pro", (45.0, 55.0), at()));
    assert_eq!(reach(&limits, "pro", 45.0), Reach::Long(55.0));
    // With 55 s of 45 kept, 50 s is said to be reached; 60 s of 50 is
    // learned, and both asks are then out of reach.
    assert!(reach(&limits, "pro", 50.0).reaches());
    assert!(note_take(&mut limits, "pro", (50.0, 60.0), at()));
    let over = record(&limits, "pro").overrun.clone().unwrap();
    assert_eq!((over.asked, over.made), (50.0, 60.0));
    assert_eq!(reach(&limits, "pro", 50.0), Reach::Long(60.0));
    assert_eq!(reach(&limits, "pro", 45.0), Reach::Long(60.0));
}

#[test]
fn a_miss_the_overrun_kept_predicted_writes_nothing() {
    let mut limits = Limits::new();
    assert!(note_take(&mut limits, "pro", (45.0, 55.0), at()));
    // Shorter or longer, 45 s was said to be out of reach: no news.
    assert!(!note_take(&mut limits, "pro", (45.0, 62.7), at()));
    assert!(!note_take(&mut limits, "pro", (45.0, 54.9), at()));
    assert!(!note_take(&mut limits, "pro", (30.0, 40.0), at()));
    assert_eq!(record(&limits, "pro").least(), Some(55.0));
}

#[test]
fn a_shortfall_still_records_beside_an_overrun() {
    let mut limits = Limits::new();
    assert!(note_take(&mut limits, "pro", (45.0, 54.9), at()));
    assert!(note_take(&mut limits, "pro", (120.0, 90.0), at()));
    let pro = record(&limits, "pro");
    assert_eq!((pro.made(), pro.least()), (Some(90.0), Some(54.9)));
}

#[test]
fn a_take_within_what_was_asked_writes_nothing() {
    let mut limits = Limits::new();
    // Near the band's edges: 40.6 and 49.4 s of 45 s land.
    assert!(!note_take(&mut limits, "pro", (45.0, 49.4), at()));
    assert!(!note_take(&mut limits, "pro", (45.0, 40.6), at()));
    assert!(limits.is_empty());
    // One that agrees with the records kept writes nothing either.
    note_take(&mut limits, "pro", (45.0, 54.9), at());
    note_take(&mut limits, "pro", (120.0, 90.0), at());
    let kept = limits.clone();
    assert!(!note_take(&mut limits, "pro", (60.0, 60.0), at()));
    assert_eq!(limits, kept);
}

#[test]
fn a_take_that_lands_where_a_record_says_the_model_cannot_reach_corrects_it() {
    let mut limits = Limits::new();
    note_take(&mut limits, "pro", (45.0, 55.0), at());
    note_take(&mut limits, "pro", (120.0, 90.0), at());
    // 45 s lands after all: the overrun is dropped, the shortfall kept.
    assert!(note_take(&mut limits, "pro", (45.0, 46.0), at()));
    let pro = record(&limits, "pro");
    assert_eq!((pro.least(), pro.made()), (None, Some(90.0)));
    // 120 s lands: the shortfall is dropped too, and a record of nothing
    // is no record.
    assert!(note_take(&mut limits, "pro", (120.0, 118.0), at()));
    assert!(limits.is_empty());
    // A documented limit stays: only what was learned is corrected.
    let mut documented = Limits::new();
    note_take(&mut documented, "clip", (60.0, 30.8), at());
    documented::note_documented(&mut documented, "clip", (30.0, "https://x"), at());
    assert!(note_take(&mut documented, "clip", (60.0, 60.0), at()));
    let clip = record(&documented, "clip");
    assert_eq!((clip.made(), clip.limit()), (None, Some(30.0)));
}

#[test]
fn settings_kept_before_overruns_were_learned_still_read() {
    let text = r#"
        [limits.lyria-3-clip-preview.seconds]
        asked = 60.0
        made = 30.8
        at = "2026-10-29T10:00:00Z"
    "#;
    let kept: Kept = toml::from_str(text).unwrap();
    let clip = record(&kept.limits, "lyria-3-clip-preview");
    assert_eq!((clip.made(), clip.least()), (Some(30.8), None));
    // A record with only an overrun is whole, and reads back as kept.
    let text = r#"
        [limits.lyria-3-pro-preview.overrun]
        asked = 45.0
        made = 54.9
        at = "2026-10-29T10:00:00Z"
    "#;
    let kept: Kept = toml::from_str(text).unwrap();
    assert_eq!(
        record(&kept.limits, "lyria-3-pro-preview").least(),
        Some(54.9)
    );
}

#[test]
fn a_model_reaches_a_length_not_over_its_most_nor_under_its_least() {
    let mut limits = Limits::new();
    note_take(&mut limits, "clip", (60.0, 30.8), at());
    note_take(&mut limits, "pro", (45.0, 54.9), at());
    // Under what the pro model makes, over what the clip model makes,
    // and between the two.
    assert_eq!(reach(&limits, "pro", 30.0), Reach::Long(54.9));
    assert_eq!(reach(&limits, "clip", 30.0), Reach::Reaches);
    assert_eq!(reach(&limits, "clip", 45.0), Reach::Short(30.8));
    assert_eq!(reach(&limits, "pro", 45.0), Reach::Long(54.9));
    assert_eq!(reach(&limits, "pro", 60.0), Reach::Reaches);
    assert_eq!(reach(&limits, "clip", 60.0), Reach::Short(30.8));
    // Any name a route gives it; a model with no record reaches anything.
    assert_eq!(reach(&limits, "google/pro", 45.0), Reach::Long(54.9));
    assert!(reach(&limits, "lyria-002", 45.0).reaches());
    assert!(!Reach::Short(1.0).reaches());
}
