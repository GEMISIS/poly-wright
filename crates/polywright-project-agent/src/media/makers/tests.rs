//! The section names every maker set up, PolyWright's first pick first,
//! each with what is known of it, in the words the agent reads.

use polywright_core::capability::limits::{Limits, documented, note_take};
use polywright_core::capability::routing::UnfitMarks;
use polywright_core::capability::{ModelInfo, ProviderAuth, ProviderInfo};
use polywright_core::clock::Timestamp;

use super::*;
use crate::media::{MediaUse, section};

/// A model of `provider` that makes sound, set up when `on`.
fn sound_model(provider: &str, id: &str, on: bool) -> ModelInfo {
    ModelInfo {
        provider: provider.to_string(),
        model: id.to_string(),
        display_name: None,
        input_types: vec!["text/*".to_string()],
        output_types: vec!["audio/*".to_string()],
        supports_tools: false,
        context_window: None,
        configured: on,
        pricing: None,
    }
}

/// The one sound type of a project, for `purpose`, made by the composer.
fn sound_use(purpose: Option<&str>) -> [MediaUse; 1] {
    [MediaUse {
        purpose: purpose.map(str::to_string),
        mime: "audio/*".to_string(),
        slots: vec!["track's clip".to_string()],
        makers: vec!["composer".to_string()],
        users: Vec::new(),
    }]
}

/// The section's line for the sound type of `purpose`, with `models`
/// known and `limits` recorded.
fn line_for(purpose: Option<&str>, models: Vec<ModelInfo>, limits: &Limits) -> String {
    let providers = vec![ProviderInfo {
        id: "acme".to_string(),
        name: "Acme".to_string(),
        auth: ProviderAuth::ApiKey,
        configured: true,
    }];
    let snapshot = (models, providers, vec!["acme".to_string()]);
    let uses = sound_use(purpose);
    let text = section(&uses, (&snapshot, None), &UnfitMarks::default(), limits);
    text.lines().nth(1).unwrap().to_string()
}

/// [`line_for`] a sound for no purpose in particular.
fn line(models: Vec<ModelInfo>, limits: &Limits) -> String {
    line_for(None, models, limits)
}

/// `limits` with `short` recorded at 30.8 s of 60, `long` at 55 s of 45.
fn recorded(short: &str, long: &str) -> Limits {
    let mut limits = Limits::new();
    note_take(&mut limits, short, (60.0, 30.8), Timestamp::now());
    note_take(&mut limits, long, (45.0, 55.0), Timestamp::now());
    limits
}

/// Two sound models of Acme, both set up.
fn both() -> Vec<ModelInfo> {
    vec![
        sound_model("acme", "tune-clip", true),
        sound_model("acme", "tune-pro", true),
    ]
}

#[test]
fn two_makers_set_up_are_both_named_the_first_as_the_first_pick_each_with_what_is_known() {
    let limits = recorded("tune-clip", "tune-pro");
    assert_eq!(
        line(both(), &limits),
        "- audio/* (track's clip): agents make it on tune-clip (acme, set up), PolyWright's \
         first pick, or on tune-pro (acme, set up); tune-clip makes up to 30.8 s and tune-pro \
         makes 55 s or more; PolyWright can't read it itself; an agent does. Made by composer."
    );
}

#[test]
fn a_model_with_no_record_is_named_with_nothing_said_of_it() {
    let line = line(both(), &Limits::new());
    assert!(
        line.contains(
            "agents make it on tune-clip (acme, set up), PolyWright's first pick, or on tune-pro \
             (acme, set up); PolyWright can't"
        ),
        "{line}"
    );
    assert!(!line.contains("only"), "{line}");
    assert!(!line.contains("starts"), "{line}");
}

#[test]
fn one_maker_documented_reads_as_before_with_the_most_it_makes() {
    let models = vec![
        sound_model("acme", "tune-clip", true),
        sound_model("acme", "tune-pro", false),
    ];
    let mut limits = Limits::new();
    documented::note_documented(
        &mut limits,
        "tune-clip",
        (184.0, "https://a"),
        Timestamp::now(),
    );
    assert_eq!(
        line(models, &limits),
        "- audio/* (track's clip): agents make it on tune-clip (acme, set up); tune-clip makes \
         up to 184 s; PolyWright can't read it itself; an agent does. Made by composer."
    );
}

#[test]
fn more_makers_than_the_bound_are_counted_not_named() {
    let names = ["tune-a", "tune-b", "tune-c", "tune-d", "tune-e"];
    let models = names
        .iter()
        .map(|name| sound_model("acme", name, true))
        .collect();
    let line = line(models, &recorded("tune-d", "tune-e"));
    assert_eq!(NAMED, 3);
    assert!(
        line.contains(
            "agents make it on tune-a (acme, set up), PolyWright's first pick, or on tune-b \
             (acme, set up), or on tune-c (acme, set up), or on 2 more set up; PolyWright can't"
        ),
        "{line}"
    );
    // What is known of a model not named is not said.
    assert!(!line.contains("tune-d"), "{line}");
}

#[test]
fn a_model_known_by_two_providers_is_named_once() {
    let models = vec![
        sound_model("acme", "tune-clip", true),
        sound_model("other", "tune-clip", true),
    ];
    let line = line(models, &Limits::new());
    assert!(
        line.contains("agents make it on tune-clip (acme, set up); PolyWright"),
        "{line}"
    );
}

#[test]
fn a_provider_to_connect_reads_as_before() {
    let models = vec![sound_model("acme", "tune-clip", false)];
    let line = line(models, &recorded("tune-clip", "tune-pro"));
    assert!(
        line.contains("agents make it on tune-clip once Acme is connected; PolyWright"),
        "{line}"
    );
    assert!(!line.contains(" makes "), "{line}");
}

#[test]
fn a_spoken_line_carries_no_lengths() {
    let line = line_for(Some("speech"), both(), &recorded("tune-clip", "tune-pro"));
    assert!(
        line.contains("or on tune-pro (acme, set up); PolyWright can't"),
        "{line}"
    );
    assert!(!line.contains("makes up to"), "{line}");
    assert!(!line.contains("or more"), "{line}");
}

#[test]
fn what_a_model_is_known_to_make_is_said_by_each_side_or_both() {
    let mut limits = recorded("tune-clip", "tune-pro");
    note_take(&mut limits, "tune-clip", (20.0, 25.0), Timestamp::now());
    assert_eq!(
        said_known("tune-clip", &limits["tune-clip"]).as_deref(),
        Some("tune-clip makes 25 to 30.8 s")
    );
    assert_eq!(
        said_known("tune-pro", &limits["tune-pro"]).as_deref(),
        Some("tune-pro makes 55 s or more")
    );
    assert_eq!(said_known("tune-x", &Observed::default()), None);
}

#[test]
fn a_run_is_told_the_lengths_a_model_landed_beside_what_it_missed() {
    // tune-pro made 60 s as asked, then 55 s of a 30 s ask, which the
    // landed take does not show wrong.
    let mut limits = Limits::new();
    note_take(&mut limits, "tune-pro", (60.0, 61.0), Timestamp::now());
    note_take(&mut limits, "tune-pro", (30.0, 55.0), Timestamp::now());
    assert_eq!(
        said_known("tune-pro", &limits["tune-pro"]).as_deref(),
        Some("tune-pro makes 55 s or more, though it made 60 s as asked")
    );
    // Takes landed at 30 s and 12.5 s clear the overrun they contradict.
    note_take(&mut limits, "tune-pro", (30.0, 30.5), Timestamp::now());
    note_take(&mut limits, "tune-pro", (12.5, 12.0), Timestamp::now());
    assert_eq!(
        said_known("tune-pro", &limits["tune-pro"]).as_deref(),
        Some("tune-pro made 12.5, 30 and 60 s as asked")
    );
    // A model with only landed takes.
    let mut landed = Limits::new();
    note_take(&mut landed, "tune-x", (45.0, 46.0), Timestamp::now());
    assert_eq!(
        said_known("tune-x", &landed["tune-x"]).as_deref(),
        Some("tune-x made 45 s as asked")
    );
    // Under a correction to less, the landed length is not said.
    documented::correct(&mut landed, "tune-x", 30.0, Timestamp::now());
    assert_eq!(
        said_known("tune-x", &landed["tune-x"]).as_deref(),
        Some("tune-x makes up to 30 s")
    );
}

#[test]
fn records_that_disagree_are_each_said_as_known_never_as_a_span() {
    // Documented up to 30 s, yet it made 55 s of a 45 s ask.
    let mut limits = Limits::new();
    documented::note_documented(
        &mut limits,
        "tune-pro",
        (30.0, "https://a"),
        Timestamp::now(),
    );
    note_take(&mut limits, "tune-pro", (45.0, 55.0), Timestamp::now());
    let line = line(both(), &limits);
    assert!(
        line.contains(
            "; tune-pro is known to make up to 30 s, yet made 55 s or more when asked for less; \
             PolyWright can't"
        ),
        "{line}"
    );
    assert!(!line.contains("30 to 55"), "{line}");
}

#[test]
fn a_type_that_is_no_sound_or_clip_says_nothing_known() {
    let pick = StagePick::Model {
        route: polywright_core::capability::ModelRoute {
            provider: "acme".to_string(),
            model: "tune-clip".to_string(),
        },
    };
    let made = made_words(&pick, &[], None);
    assert_eq!(made, "on tune-clip (acme, set up)");
}
