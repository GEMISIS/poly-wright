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
    assert!(note_shortfall(limits, model, (60.0, made), at()));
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
    assert!(!note_shortfall(
        &mut limits,
        "lyria-3-clip-preview",
        (60.0, 60.0),
        at()
    ));
    assert!(!note_shortfall(
        &mut limits,
        "lyria-3-clip-preview",
        (60.0, 59.6),
        at()
    ));
    assert!(limits.is_empty());
    // A shortfall does, by the model's bare name, however the route names
    // it.
    assert!(note_shortfall(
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
    assert!(!note_shortfall(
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
    assert!(note_shortfall(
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
    // And the design check reads it through the same lookup.
    let over = kind(
        "level",
        ("music", "audio/*", "music"),
        json!({"seconds": 60}),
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

/// `limits` with `model` measured: asked a 2 s sample, it made `made`.
fn measured(limits: &mut Limits, model: &str, made: f64) -> bool {
    note_probe(limits, model, (2.0, made), at())
}

#[test]
fn a_measurement_is_kept_once_for_a_model_with_no_record() {
    let mut limits = Limits::new();
    // A sample of no length says nothing.
    assert!(!measured(&mut limits, "lyria-3-clip-preview", 0.0));
    assert!(limits.is_empty());
    // A first record, by the bare name, as a probe and not a shortfall.
    assert!(measured(&mut limits, "google/lyria-3-clip-preview", 30.8));
    let kept = &limits["lyria-3-clip-preview"];
    assert_eq!(kept.seconds, None);
    assert_eq!(
        kept.probe,
        Some(Probe {
            asked: 2.0,
            made: 30.8,
            at: at(),
        })
    );
    // Any record is left as it is: not measured again, not overwritten.
    assert!(!measured(&mut limits, "lyria-3-clip-preview", 12.0));
    assert_eq!(
        limits["lyria-3-clip-preview"].probe.as_ref().unwrap().made,
        30.8
    );
    seen(&mut limits, "lyria-002", 32.5);
    assert!(!measured(&mut limits, "lyria-002", 12.0));
    assert_eq!(limits["lyria-002"].probe, None);
}

#[test]
fn what_a_model_made_counts_only_when_it_shows_a_limit() {
    let mut limits = Limits::new();
    // It made 30.8 s of a 2 s sample: it makes that whatever it is asked.
    measured(&mut limits, "lyria-3-clip-preview", 30.8);
    assert_eq!(limits["lyria-3-clip-preview"].made(), Some(30.8));
    // It made what it was asked (within the tolerance): no limit is shown,
    // yet the record keeps it from being measured again.
    measured(&mut limits, "lyria-002", 2.05);
    assert!(limits.contains_key("lyria-002"));
    assert_eq!(limits["lyria-002"].made(), None);
    // A shortfall and a measurement: the longer counts.
    let mut both = Observed {
        seconds: Some(Shortfall {
            asked: 60.0,
            made: 45.0,
            at: at(),
        }),
        probe: limits["lyria-3-clip-preview"].probe.clone(),
    };
    assert_eq!(both.made(), Some(45.0));
    both.seconds.as_mut().unwrap().made = 20.0;
    assert_eq!(both.made(), Some(30.8));
    assert_eq!(Observed::default().made(), None);
    // The ceiling uses a measurement as it does a shortfall, and a model
    // that showed no limit leaves its family with none.
    let makers = &models()[..2];
    assert_eq!(ceiling(makers, &limits), None);
    seen(&mut limits, "lyria-002", 32.5);
    assert_eq!(ceiling(makers, &limits), Some(32.5));
}

#[test]
fn the_models_to_measure_are_each_maker_of_sound_or_clip_with_no_record() {
    let mut all = models();
    // A model set up that makes both is measured once, as a sound.
    all.push(model("google", "omni-1", &["audio/*", "video/*"], true));
    all.push(model("google", "veo-3.1-lite", &["video/*"], true));
    let (providers, order) = (providers(), Vec::<String>::new());
    let catalog = Catalog {
        models: &all,
        providers: &providers,
        order: &order,
    };
    let unfit = UnfitMarks::default();
    let names = |found: Vec<Unmeasured>| -> Vec<(String, String)> {
        found
            .into_iter()
            .map(|one| (one.model.model, one.mime))
            .collect()
    };
    // The speech model is left out: it runs as long as its text. The one
    // nobody connected is too.
    let mut limits = Limits::new();
    assert_eq!(
        names(unmeasured(&catalog, &unfit, &limits)),
        [
            ("lyria-3-clip-preview", "audio/*"),
            ("lyria-002", "audio/*"),
            ("omni-1", "audio/*"),
            ("veo-3.1-lite", "video/*"),
        ]
        .map(|(model, mime)| (model.to_string(), mime.to_string()))
    );
    // A model with any record, a shortfall or a measurement, is not
    // measured.
    seen(&mut limits, "lyria-3-clip-preview", 30.8);
    measured(&mut limits, "omni-1", 2.0);
    let left: Vec<String> = unmeasured(&catalog, &unfit, &limits)
        .into_iter()
        .map(|one| one.model.model)
        .collect();
    assert_eq!(left, ["lyria-002", "veo-3.1-lite"]);
}

#[test]
fn a_spec_exceeds_a_limit_only_past_the_band_of_the_limit() {
    // 60 s against a 30.8 s limit is refused; 31 s against 30.4 is within
    // 3% of it and passes.
    assert!(exceeds(60.0, 30.8));
    assert!(!exceeds(31.0, 30.4));
    assert!(!exceeds(30.8, 30.0));
    assert!(exceeds(31.0, 30.0));
}
