use chrono::{DateTime, Duration, Utc};

use super::*;
use crate::capability::limits::{ceiling, forget_seen, note_take};
use crate::capability::{ModelInfo, ProviderInfo};

const CARD: &str = "https://ai.google.dev/models/lyria";

fn at(day: u32) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(&format!("2026-10-{day:02}T10:00:00Z"))
        .unwrap()
        .to_utc()
}

fn model(id: &str, outputs: &[&str]) -> ModelInfo {
    ModelInfo {
        provider: "google".to_string(),
        model: id.to_string(),
        display_name: None,
        input_types: vec!["text/*".to_string()],
        output_types: outputs.iter().map(|s| s.to_string()).collect(),
        supports_tools: false,
        context_window: None,
        configured: true,
        pricing: None,
    }
}

fn models() -> Vec<ModelInfo> {
    vec![
        model("lyria-3-clip-preview", &["audio/*"]),
        model("lyria-002", &["audio/*"]),
        model("gpt-4o-mini-tts", &["audio/*"]),
        model("veo-3.1-lite", &["video/*"]),
        model("omni-1", &["audio/*", "video/*"]),
    ]
}

fn limit(limits: &Limits, model: &str) -> Option<f64> {
    limits.get(model).and_then(Observed::limit)
}

fn source(limits: &Limits, model: &str) -> LimitSource {
    MediaLimit::of(model, &limits[model]).source
}

#[test]
fn a_length_is_a_finite_number_above_zero() {
    assert!(is_length(0.5));
    for bad in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        assert!(!is_length(bad), "{bad}");
    }
}

#[test]
fn a_documented_limit_is_the_most_the_model_makes_and_keeps_its_source() {
    let mut limits = Limits::new();
    note_lookup(
        &mut limits,
        "lyria-3-clip-preview",
        LookupState::Looking,
        at(1),
    );
    assert!(note_documented(
        &mut limits,
        "google/lyria-3-clip-preview",
        (30.0, CARD),
        at(1)
    ));
    let kept = &limits["lyria-3-clip-preview"];
    assert_eq!(kept.lookup, None, "the look-up is over");
    assert_eq!(kept.documented.as_ref().unwrap().source_url, CARD);
    assert_eq!(limit(&limits, "lyria-3-clip-preview"), Some(30.0));
    assert_eq!(
        source(&limits, "lyria-3-clip-preview"),
        LimitSource::Documented {
            source_url: CARD.to_string()
        }
    );
    // The ceiling reads it as it reads a shortfall.
    let makers = [model("lyria-3-clip-preview", &["audio/*"])];
    assert_eq!(ceiling(&makers, &limits), Some(30.0));
    // A length that is no length is "unknown".
    assert!(!note_documented(&mut limits, "veo", (0.0, CARD), at(2)));
    assert_eq!(limits["veo"].documented, None);
    assert_eq!(limit(&limits, "veo"), None);
    assert_eq!(
        source(&limits, "veo"),
        LimitSource::NotSaid {
            again: at(2) + Duration::days(LOOK_AGAIN_DAYS)
        }
    );
}

#[test]
fn a_model_seen_to_make_more_than_its_docs_shows_as_seen() {
    let mut limits = Limits::new();
    // Seen to make 20 s before its docs were found saying 30: the docs.
    assert!(note_take(&mut limits, "lyria", (60.0, 20.0), at(1)));
    note_documented(&mut limits, "lyria", (30.0, CARD), at(2));
    assert_eq!(limit(&limits, "lyria"), Some(30.0));
    assert!(matches!(
        source(&limits, "lyria"),
        LimitSource::Documented { .. }
    ));
    // Seen later to make more than the docs say: what it made, and the row
    // says so rather than pointing at a page that says less.
    assert!(note_take(&mut limits, "lyria", (60.0, 40.0), at(3)));
    assert_eq!(limit(&limits, "lyria"), Some(40.0));
    assert_eq!(source(&limits, "lyria"), LimitSource::Seen);
}

#[test]
fn a_later_shortfall_under_the_docs_replaces_them() {
    let mut limits = Limits::new();
    assert!(note_take(&mut limits, "lyria", (60.0, 25.0), at(1)));
    note_documented(&mut limits, "lyria", (30.0, CARD), at(2));
    // Shorter than the shortfall kept, but later than the docs and under
    // them: it is written, and counts.
    assert!(note_take(&mut limits, "lyria", (60.0, 22.0), at(3)));
    assert_eq!(limit(&limits, "lyria"), Some(22.0));
    assert_eq!(source(&limits, "lyria"), LimitSource::Seen);
    // A shorter one after that is not: the longest after the docs is kept.
    assert!(!note_take(&mut limits, "lyria", (60.0, 21.0), at(4)));
    assert_eq!(limit(&limits, "lyria"), Some(22.0));
}

#[test]
fn a_correction_wins_over_everything_and_keeps_the_source() {
    let mut limits = Limits::new();
    note_documented(&mut limits, "lyria", (30.0, CARD), at(1));
    assert!(note_take(&mut limits, "lyria", (60.0, 50.0), at(2)));
    assert!(correct(&mut limits, "lyria", 45.0, at(3)));
    assert_eq!(limit(&limits, "lyria"), Some(45.0));
    // A later shortfall under it changes nothing, and the scout's finding
    // does not replace it.
    note_take(&mut limits, "lyria", (60.0, 10.0), at(4));
    assert!(!note_documented(&mut limits, "lyria", (8.0, "x"), at(5)));
    assert_eq!(limit(&limits, "lyria"), Some(45.0));
    assert_eq!(
        source(&limits, "lyria"),
        LimitSource::Corrected {
            source_url: Some(CARD.to_string())
        }
    );
    // A correction of a model nothing was found for has no source, and
    // ends a look-up.
    note_lookup(&mut limits, "veo", LookupState::Looking, at(5));
    assert!(correct(&mut limits, "veo", 8.0, at(5)));
    assert_eq!(limits["veo"].lookup, None);
    assert_eq!(
        source(&limits, "veo"),
        LimitSource::Corrected { source_url: None }
    );
    // A correction that is no length is refused.
    assert!(!correct(&mut limits, "veo", -1.0, at(6)));
    assert_eq!(limit(&limits, "veo"), Some(8.0));
}

#[test]
fn a_look_up_waits_a_month_after_nothing_and_a_day_after_a_failure() {
    let mut limits = Limits::new();
    assert!(to_look_up(&limits, "lyria", at(1)));
    note_lookup(&mut limits, "google/lyria", LookupState::Unknown, at(1));
    assert!(!to_look_up(&limits, "lyria", at(1) + Duration::days(29)));
    assert!(to_look_up(&limits, "lyria", at(1) + Duration::days(30)));
    note_lookup(&mut limits, "lyria", LookupState::Failed, at(1));
    assert!(!to_look_up(&limits, "lyria", at(1) + Duration::hours(23)));
    assert!(to_look_up(&limits, "lyria", at(1) + Duration::days(1)));
    assert_eq!(
        source(&limits, "lyria"),
        LimitSource::Failed { again: at(2) }
    );
    // A look-up under way (or lost to a restart) is tried again after a
    // day.
    note_lookup(&mut limits, "lyria", LookupState::Looking, at(1));
    assert_eq!(source(&limits, "lyria"), LimitSource::Looking);
    assert!(!to_look_up(&limits, "lyria", at(1)));
    assert!(to_look_up(&limits, "lyria", at(2)));
    // Found: never looked up again.
    note_documented(&mut limits, "lyria", (30.0, CARD), at(1));
    assert!(!to_look_up(&limits, "lyria", at(1) + Duration::days(300)));
    // A model seen short but never looked up is looked up.
    note_take(&mut limits, "veo", (8.0, 4.0), at(1));
    assert!(to_look_up(&limits, "veo", at(1)));
}

#[test]
fn look_ups_are_decided_and_stamped_together_so_none_is_begun_twice() {
    let mut limits = Limits::new();
    let wanted = [
        "lyria".to_string(),
        "google/lyria".to_string(),
        "veo".to_string(),
    ];
    assert_eq!(begin_lookups(&mut limits, &wanted, at(1)), ["lyria", "veo"]);
    assert_eq!(limits["lyria"].lookup.unwrap().state, LookupState::Looking);
    // A second design meanwhile begins nothing.
    assert!(begin_lookups(&mut limits, &wanted, at(1)).is_empty());
}

#[test]
fn only_the_models_a_design_is_routed_to_are_looked_up() {
    let all = models();
    let (providers, order) = (Vec::<ProviderInfo>::new(), Vec::<String>::new());
    let catalog = Catalog {
        models: &all,
        providers: &providers,
        order: &order,
    };
    let unfit = UnfitMarks::default();
    let want = |mime: &str, purpose: Option<&str>| (mime.to_string(), purpose.map(str::to_string));
    // Music goes to one model, not to every model that makes audio; the
    // same route twice names it once; speech and pictures are left out.
    let wants = [
        want("audio/*", Some("music")),
        want("audio/*", Some("music")),
        want("audio/*", Some("speech")),
        want("image/*", None),
        want("video/*", None),
    ];
    let routed = routed_makers(&catalog, &unfit, &wants);
    assert_eq!(routed.len(), 2, "{routed:?}");
    assert!(routed.iter().all(|name| name != "gpt-4o-mini-tts"));
    // Nothing routes when nothing makes it.
    let none: Vec<ModelInfo> = Vec::new();
    let empty = Catalog {
        models: &none,
        ..catalog
    };
    assert!(routed_makers(&empty, &unfit, &wants).is_empty());
    // A route to a speech model is left out.
    let tts = vec![model("gpt-4o-mini-tts", &["audio/*"])];
    let spoken = Catalog {
        models: &tts,
        ..catalog
    };
    assert!(routed_makers(&spoken, &unfit, &[want("audio/*", None)]).is_empty());
}

#[test]
fn every_timed_maker_and_every_record_has_a_row() {
    let all = models();
    let (providers, order) = (Vec::<ProviderInfo>::new(), Vec::<String>::new());
    let catalog = Catalog {
        models: &all,
        providers: &providers,
        order: &order,
    };
    let mut limits = Limits::new();
    note_take(&mut limits, "stable-audio", (60.0, 47.0), at(1));
    let rows = rows(&catalog, &UnfitMarks::default(), &limits);
    let names: Vec<&str> = rows.iter().map(|row| row.model.as_str()).collect();
    assert_eq!(
        names,
        [
            "lyria-002",
            "lyria-3-clip-preview",
            "omni-1",
            "stable-audio",
            "veo-3.1-lite"
        ]
    );
    assert_eq!(rows[0].source, LimitSource::Unknown);
    assert_eq!(rows[3].source, LimitSource::Seen);
    assert_eq!(rows[3].seconds, Some(47.0));
}

#[test]
fn an_older_record_loads_unchanged() {
    let old = r#"{"seconds":{"asked":60.0,"made":30.8,"at":"2026-10-29T10:00:00Z"}}"#;
    let seen: Observed = serde_json::from_str(old).unwrap();
    assert_eq!(seen.documented, None);
    assert_eq!(seen.lookup, None);
    assert_eq!(seen.limit(), Some(30.8));
    assert_eq!(serde_json::to_string(&seen).unwrap(), old);
}

#[test]
fn forgetting_what_takes_taught_keeps_a_documented_and_a_corrected_limit() {
    let mut limits = Limits::new();
    // A documented model seen short of it, and over a short ask.
    note_documented(&mut limits, "lyria-002", (40.0, CARD), at(1));
    note_take(&mut limits, "lyria-002", (60.0, 30.0), at(2));
    note_take(&mut limits, "lyria-002", (20.0, 35.0), at(3));
    let row = MediaLimit::of("lyria-002", &limits["lyria-002"]);
    assert_eq!(
        (row.seconds, row.least, row.learned),
        (Some(30.0), Some(35.0), true)
    );
    // A corrected one, looked up before, seen over an ask.
    correct(&mut limits, "omni-1", 25.0, at(1));
    note_lookup(&mut limits, "omni-1", LookupState::Unknown, at(2));
    note_take(&mut limits, "omni-1", (10.0, 14.0), at(3));
    assert!(forget_seen(&mut limits, "lyria-002"));
    assert!(forget_seen(&mut limits, "google/omni-1"));
    let docs = &limits["lyria-002"];
    assert_eq!((docs.seconds.as_ref(), docs.overrun.as_ref()), (None, None));
    assert_eq!(docs.limit(), Some(40.0));
    let row = MediaLimit::of("lyria-002", docs);
    let url = CARD.to_string();
    assert_eq!(row.source, LimitSource::Documented { source_url: url });
    assert_eq!((row.least, row.learned), (None, false));
    let fixed = &limits["omni-1"];
    assert_eq!(fixed.limit(), Some(25.0));
    assert_eq!(fixed.overrun, None);
    let state = fixed.lookup.map(|lookup| lookup.state);
    assert_eq!(state, Some(LookupState::Unknown));
}

#[test]
fn forgetting_a_model_with_nothing_learned_leaves_it_alone() {
    let mut limits = Limits::new();
    note_documented(&mut limits, "lyria-002", (40.0, CARD), at(1));
    let kept = limits.clone();
    assert!(!forget_seen(&mut limits, "lyria-002"));
    assert!(!forget_seen(&mut limits, "omni-1"));
    assert_eq!(limits, kept);
    // A record of takes alone goes whole.
    note_take(&mut limits, "omni-1", (60.0, 30.0), at(2));
    assert!(forget_seen(&mut limits, "omni-1"));
    assert!(!limits.contains_key("omni-1"));
}

#[test]
fn a_row_offers_to_forget_only_what_it_shows() {
    // A correction over a shortfall shows the correction: nothing seen.
    let mut limits = Limits::new();
    note_take(&mut limits, "lyria-002", (60.0, 30.0), at(1));
    correct(&mut limits, "lyria-002", 45.0, at(2));
    let row = MediaLimit::of("lyria-002", &limits["lyria-002"]);
    assert_eq!((row.seconds, row.learned), (Some(45.0), false));
    // A documented limit with an overrun shows the overrun.
    note_documented(&mut limits, "omni-1", (40.0, CARD), at(1));
    note_take(&mut limits, "omni-1", (20.0, 30.0), at(2));
    let row = MediaLimit::of("omni-1", &limits["omni-1"]);
    let url = CARD.to_string();
    assert_eq!(row.source, LimitSource::Documented { source_url: url });
    assert_eq!((row.least, row.learned), (Some(30.0), true));
    // A shortfall it shows.
    note_take(&mut limits, "veo-3.1-lite", (8.0, 6.0), at(1));
    let row = MediaLimit::of("veo-3.1-lite", &limits["veo-3.1-lite"]);
    assert_eq!((row.source, row.learned), (LimitSource::Seen, true));
}
