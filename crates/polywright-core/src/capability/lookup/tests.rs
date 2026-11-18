use crate::clock::Timestamp;

use super::*;
use crate::capability::ProviderAuth;

fn model(provider: &str, id: &str, outputs: &[&str], configured: bool) -> ModelInfo {
    ModelInfo {
        provider: provider.to_string(),
        model: id.to_string(),
        display_name: None,
        input_types: vec!["text/*".to_string()],
        output_types: outputs.iter().map(|o| o.to_string()).collect(),
        supports_tools: false,
        context_window: None,
        configured,
        pricing: None,
    }
}

fn provider(id: &str, configured: bool) -> ProviderInfo {
    ProviderInfo {
        id: id.to_string(),
        name: id.to_uppercase(),
        auth: ProviderAuth::ApiKey,
        configured,
    }
}

fn write(mime: &str, purpose: Option<&str>) -> Query {
    Query {
        mime: mime.to_string(),
        direction: Direction::Write,
        purpose: purpose.map(str::to_string),
        needs_tools: false,
        family: None,
    }
}

fn snapshot(models: Vec<ModelInfo>, providers: Vec<ProviderInfo>) -> ModelSnapshot {
    ModelSnapshot {
        models,
        providers,
        order: vec!["google".to_string(), "openai".to_string()],
        unfit: Vec::new(),
        mime_rows: ModelSnapshot::rows_of(&MimeRegistry::builtin()),
    }
}

fn candidates(answer: &Answer) -> Vec<(String, Fitness, bool)> {
    match answer {
        Answer::Candidates { candidates, .. } => candidates
            .iter()
            .map(|c| (c.name.clone(), c.fitness, c.configured))
            .collect(),
        _ => Vec::new(),
    }
}

fn makers(answer: &Answer) -> Vec<String> {
    match answer {
        Answer::Candidates { makers, .. } => makers.iter().map(|m| m.provider.clone()).collect(),
        _ => Vec::new(),
    }
}

#[test]
fn lyria_is_unfit_for_sound_effects_and_listed_last() {
    let snap = snapshot(
        vec![
            model("google", "lyria-3-pro", &["audio/*"], true),
            model("acme", "foley-gen-1", &["audio/wav"], true),
        ],
        vec![provider("google", true), provider("acme", true)],
    );
    let answer = snap.find(&write("audio/*", Some("Sound Effect")));
    assert_eq!(
        candidates(&answer),
        vec![
            ("foley-gen-1".to_string(), Fitness::Unverified, true),
            ("lyria-3-pro".to_string(), Fitness::Unfit, true),
        ]
    );
    let words = answer.words();
    assert!(words.contains("lyria-3-pro (google): known not to do sound_effect: never declare it"));
    assert!(words.contains("foley-gen-1 (acme): not known to be made for sound_effect"));
    assert!(words.starts_with("Models that make audio/* for sound_effect, best first:"));
}

/// The families of a crowded catalog's models, by name.
const FAMILIES: [&str; 12] = [
    "alpha", "bravo", "charlie", "delta", "echo", "foxtrot", "golf", "hotel", "india", "juliet",
    "kilo", "lima",
];

/// A crowded catalog, as live run 10's: Muse on two providers, twelve
/// families of five models each on two, and ten models whose provider
/// isn't connected.
fn crowded() -> ModelSnapshot {
    let mut models = Vec::new();
    for provider in ["meta", "openrouter"] {
        for muse in ["muse-spark-1.3", "muse-wonder-1.0"] {
            models.push(model(provider, muse, &["image/*"], true));
        }
    }
    for family in FAMILIES {
        for n in 0..5 {
            for provider in ["openrouter", "acme"] {
                models.push(model(
                    provider,
                    &format!("{family}-{n}"),
                    &["image/*"],
                    true,
                ));
            }
        }
    }
    for n in 0..10 {
        models.push(model(
            "bedrock",
            &format!("painter-{n}"),
            &["image/*"],
            false,
        ));
    }
    let providers = ["meta", "openrouter", "acme"].map(|id| provider(id, true));
    let mut providers = providers.to_vec();
    providers.push(provider("bedrock", false));
    snapshot(models, providers)
}

#[test]
fn a_crowded_answer_names_each_model_once_and_the_best_few_of_each_family() {
    // Live run 10's answer for "read image/*" ran to 22,634 characters:
    // every one of 413 connected models, many of them twice, once per
    // provider that serves them.
    let snap = crowded();
    let words = snap.find(&write("image/*", None)).words();
    assert!(words.len() < 2_500, "{} characters: {words}", words.len());
    let lines_with = |name: &str| words.lines().filter(|line| line.contains(name)).count();
    assert_eq!(lines_with("- muse-spark-1.3 ("), 1, "{words}");
    let first = words.lines().nth(1).unwrap_or_default();
    assert!(first.starts_with("- muse-"), "Muse first: {words}");
    for family in FAMILIES {
        assert!(lines_with(&format!("- {family}-")) <= PER_FAMILY, "{words}");
    }
    let listed = FAMILIES
        .iter()
        .filter(|family| lines_with(&format!("- {family}-")) > 0)
        .count();
    assert_eq!(
        listed + 1,
        MAX_FAMILIES,
        "Muse is one of the families: {words}"
    );
    assert!(words.contains("2 more alpha"), "{words}");
    assert!(words.contains("more families:"), "{words}");
    assert!(words.contains("painter (10)"), "{words}");
    assert!(words.contains(r#"Ask again with "family""#), "{words}");
    // One family asked for is listed whole, and nothing else.
    let mut alpha = write("image/*", None);
    alpha.family = Some("Alpha".to_string());
    let words = snap.find(&alpha).words();
    let alphas = words
        .lines()
        .filter(|line| line.starts_with("- alpha-"))
        .count();
    assert_eq!(alphas, 5, "{words}");
    assert!(!words.contains("muse-"), "{words}");
    assert!(
        words.starts_with("Models of the alpha family that make image/*"),
        "{words}"
    );
    // A family none of the models is in says so, and which there are.
    let mut none = write("image/*", None);
    none.family = Some("zulu".to_string());
    let words = snap.find(&none).words();
    assert!(words.contains("- none in the zulu family"), "{words}");
}

#[test]
fn a_family_is_the_letters_a_name_starts_with_and_a_big_one_is_listed_to_its_cap() {
    assert_eq!(family_of("Qwen2.5-VL"), "qwen");
    assert_eq!(family_of("3d-mesher"), "3d");
    assert_eq!(family_of("42"), "42");
    let models = (0..MAX_IN_FAMILY + 2)
        .map(|n| model("acme", &format!("big-{n}"), &["image/*"], true))
        .collect();
    let snap = snapshot(models, vec![provider("acme", true)]);
    let mut big = write("image/*", None);
    big.family = Some("big".to_string());
    let words = snap.find(&big).words();
    let listed = words
        .lines()
        .filter(|line| line.starts_with("- big-"))
        .count();
    assert_eq!(listed, MAX_IN_FAMILY, "{words}");
    assert!(words.ends_with("- and 2 more, not listed"), "{words}");
}

#[test]
fn a_tts_model_is_unfit_for_music_and_lyria_is_verified() {
    let snap = snapshot(
        vec![
            model("openai", "gpt-4o-mini-tts", &["audio/mpeg"], true),
            model("google", "lyria-3", &["audio/*"], true),
        ],
        vec![provider("google", true), provider("openai", true)],
    );
    let answer = snap.find(&write("audio/mpeg", Some("music")));
    assert_eq!(
        candidates(&answer),
        vec![
            ("lyria-3".to_string(), Fitness::Verified, true),
            ("gpt-4o-mini-tts".to_string(), Fitness::Unfit, true),
        ]
    );
    assert!(
        answer
            .words()
            .contains("lyria-3 (google): made for music; connected")
    );
}

#[test]
fn toml_and_other_text_formats_take_no_model() {
    let snap = snapshot(Vec::new(), Vec::new());
    for mime in ["application/toml", "text/x-weird; charset=utf-8", "text/*"] {
        let answer = snap.find(&write(mime, None));
        assert_eq!(
            answer,
            Answer::Text {
                mime: essence(mime)
            }
        );
    }
    let words = snap.find(&write("application/toml", None)).words();
    assert!(words.contains("application/toml is text"));
    assert!(words.contains("Declare no model"));
}

#[test]
fn a_made_up_type_is_unknown_and_asks_to_be_registered() {
    let snap = snapshot(Vec::new(), Vec::new());
    for mime in [
        "application/x-polywright-made-up",
        "chemical/*",
        "not a type",
    ] {
        assert_eq!(
            snap.find(&write(mime, None)),
            Answer::Unknown {
                mime: essence(mime)
            }
        );
    }
    let words = snap
        .find(&write("application/x-polywright-made-up", None))
        .words();
    assert!(words.contains("unknown type"));
    assert!(words.contains("register_mime_type"));
}

#[test]
fn known_families_and_structured_suffixes_are_media_or_text() {
    let snap = snapshot(
        vec![model("acme", "mesher", &["model/*"], true)],
        vec![provider("acme", true)],
    );
    // A family row knows the type; a suffix row knows a `+json` type.
    assert_eq!(
        candidates(&snap.find(&write("model/x-new-mesh", None))),
        vec![("mesher".to_string(), Fitness::Verified, true)]
    );
    assert_eq!(
        snap.find(&write("application/ld+json", None)),
        Answer::Text {
            mime: "application/ld+json".to_string()
        }
    );
    assert_eq!(
        candidates(&snap.find(&write("image/*", None))),
        Vec::<(String, Fitness, bool)>::new()
    );
    assert!(
        snap.find(&write("image/*", None))
            .words()
            .contains("- none PolyWright knows of")
    );
}

#[test]
fn an_unconnected_maker_shows_up_to_connect() {
    let snap = snapshot(
        vec![model("acme", "audio-any", &["audio/*"], true)],
        vec![
            provider("acme", true),
            provider("google", false),
            provider("openai", true),
        ],
    );
    let answer = snap.find(&write("audio/*", Some("music")));
    assert_eq!(makers(&answer), vec!["google".to_string()]);
    let words = answer.words();
    assert!(words.contains("Providers made for it that are not connected:"));
    assert!(
        words.contains(
            "- Lyria on google: connect to use (key: https://aistudio.google.com/apikey)"
        )
    );
}

#[test]
fn an_unconnected_model_says_connect_to_use_and_comes_after_connected_ones() {
    let mut speaker = model("acme", "speaker", &["audio/*"], false);
    speaker.supports_tools = true;
    let snap = snapshot(
        vec![speaker, model("openai", "tts-1", &["audio/*"], true)],
        vec![provider("acme", false), provider("openai", true)],
    );
    let answer = snap.find(&write("audio/*", Some("speech")));
    assert_eq!(
        candidates(&answer),
        vec![
            ("tts-1".to_string(), Fitness::Verified, true),
            ("speaker".to_string(), Fitness::Unverified, false),
        ]
    );
    assert!(answer.words().contains(
        "speaker (acme): not known to be made for speech; connect acme to use; takes tools"
    ));
    // A maker with no key page says none.
    let maker = MakerOption {
        provider: "meta".to_string(),
        family: "Muse image".to_string(),
        key_url: None,
    };
    let answer = Answer::Candidates {
        mime: "image/*".to_string(),
        direction: Direction::Write,
        purpose: None,
        family: None,
        candidates: Vec::new(),
        makers: vec![maker],
    };
    assert!(
        answer
            .words()
            .contains("- Muse image on meta: connect to use")
    );
}

#[test]
fn a_model_a_run_showed_unfit_is_never_to_be_declared() {
    let mut snap = snapshot(
        vec![model("acme", "acme/maybe-music", &["audio/*"], true)],
        vec![provider("acme", true)],
    );
    snap.unfit.push(UnfitModel {
        model: "maybe-music".to_string(),
        purpose: "music".to_string(),
        reason: "It refused to sing.".to_string(),
        decided_at: Timestamp::now(),
        until: None,
    });
    let answer = snap.find(&write("audio/*", Some("music")));
    assert_eq!(
        candidates(&answer),
        vec![("maybe-music".to_string(), Fitness::Unfit, true)]
    );
    assert!(
        answer
            .words()
            .contains("a run showed it can't do music (It refused to sing): never declare it")
    );
    // A mark that lapsed counts as none.
    snap.unfit[0].until = Some(Timestamp::now() - crate::clock::Duration::hours(1));
    let answer = snap.find(&write("audio/*", Some("music")));
    assert_eq!(
        candidates(&answer),
        vec![("maybe-music".to_string(), Fitness::Unverified, true)]
    );
}

#[test]
fn reads_and_blank_purposes_rank_by_type_alone_and_tools_filter_browsers() {
    let mut seer = model("acme", "seer", &["text/*"], true);
    seer.input_types.push("image/*".to_string());
    let mut browser = seer.clone();
    browser.model = "browser".to_string();
    browser.supports_tools = true;
    let snap = snapshot(vec![seer, browser], vec![provider("acme", true)]);
    let read = Query {
        mime: "image/png".to_string(),
        direction: Direction::Read,
        purpose: Some("music".to_string()),
        needs_tools: true,
        family: None,
    };
    let answer = snap.find(&read);
    assert_eq!(
        candidates(&answer),
        vec![("browser".to_string(), Fitness::Verified, true)]
    );
    assert!(
        answer
            .words()
            .starts_with("Models that read image/png, best first:")
    );
    let blank = snap.find(&write("image/png", Some("  ")));
    assert_eq!(
        blank,
        Answer::Candidates {
            mime: "image/png".to_string(),
            direction: Direction::Write,
            purpose: None,
            family: None,
            candidates: Vec::new(),
            makers: Vec::new(),
        }
    );
}

#[test]
fn a_snapshot_round_trips_as_json_and_bad_rows_leave_the_builtin_registry() {
    let snap = snapshot(
        vec![model("acme", "a", &["audio/*"], true)],
        vec![provider("acme", true)],
    );
    let text = serde_json::to_string(&snap).unwrap();
    let back: ModelSnapshot = serde_json::from_str(&text).unwrap();
    assert_eq!(back, snap);
    let mut bad = ModelSnapshot::default();
    bad.mime_rows
        .insert("not a key".to_string(), MimeRow::default());
    assert!(bad.registry().row("image/png").is_some());
    let query: Query =
        serde_json::from_str(r#"{"mime": "audio/*", "direction": "write"}"#).unwrap();
    assert_eq!(query, write("audio/*", None));
}

#[test]
fn grok_video_makers_rank_beside_sora_for_video_and_an_unknown_maker_still_shows() {
    let mut snap = snapshot(
        vec![
            model("openai", "sora-2", &["video/*"], true),
            model("grok", "grok-imagine-video-1.5", &["video/*"], true),
            model("acme", "clipgen-1", &["video/mp4"], true),
        ],
        vec![
            provider("openai", true),
            provider("grok", true),
            provider("acme", true),
        ],
    );
    snap.order = vec!["openai".to_string(), "grok".to_string()];
    let answer = snap.find(&write("video/*", Some("video")));
    assert_eq!(
        candidates(&answer),
        vec![
            ("sora-2".to_string(), Fitness::Verified, true),
            (
                "grok-imagine-video-1.5".to_string(),
                Fitness::Verified,
                true
            ),
            ("clipgen-1".to_string(), Fitness::Unverified, true),
        ]
    );
    assert!(
        answer
            .words()
            .contains("grok-imagine-video-1.5 (grok): made for video; connected")
    );
}
