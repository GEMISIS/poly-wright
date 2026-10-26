//! Models are chosen by what the media is for, not only by its type.

use chrono::DateTime;

use super::resolve::{
    Catalog, META, Scope, StageNeed, StagePick, reason, reason_in, resolve, stand_ins,
};
use super::routing::{MediaRouting, RouteRule, RuleSource, resolve_routed};
use super::*;

fn model(provider: &str, id: &str, outputs: &[&str], configured: bool) -> ModelInfo {
    ModelInfo {
        provider: provider.to_string(),
        model: id.to_string(),
        display_name: None,
        input_types: vec!["text/*".to_string()],
        output_types: outputs.iter().map(|s| s.to_string()).collect(),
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

fn music(stage: &str) -> StageNeed {
    StageNeed {
        stage: stage.to_string(),
        writes: vec!["audio/*".to_string()],
        purpose: Some("music".to_string()),
        ..StageNeed::default()
    }
}

fn want(purpose: Option<&str>) -> Vec<ContentNeed> {
    vec![ContentNeed {
        mime: "audio/*".to_string(),
        direction: Direction::Write,
        why: "it makes a track".to_string(),
        purpose: purpose.map(str::to_string),
    }]
}

fn speech_chat() -> ModelInfo {
    model("openai", "gpt-audio-mini", &["text/*", "audio/*"], true)
}

fn speech_tts() -> ModelInfo {
    model("openai", "gpt-4o-mini-tts", &["audio/*"], true)
}

fn lyria(configured: bool) -> ModelInfo {
    model("google", "lyria-3-pro-preview", &["audio/*"], configured)
}

fn mystery() -> ModelInfo {
    model("acme", "tunesmith-1", &["audio/*"], true)
}

fn catalog<'a>(models: &'a [ModelInfo], providers: &'a [ProviderInfo]) -> Catalog<'a> {
    Catalog {
        models,
        providers,
        order: &[],
    }
}

fn old_rule(models: &[&str], purpose: Option<&str>) -> RouteRule {
    RouteRule {
        mime: "audio/*".to_string(),
        direction: Direction::Write,
        scope: Scope::Agent,
        models: models.iter().map(|s| s.to_string()).collect(),
        source: RuleSource::Auto,
        reason: "chosen before".to_string(),
        decided_at: DateTime::from_timestamp(1_800_000_000, 0).unwrap(),
        purpose: purpose.map(str::to_string),
    }
}

fn tables(project: MediaRouting) -> (MediaRouting, MediaRouting) {
    (project, MediaRouting::default())
}

#[test]
fn a_speech_chat_model_does_not_handle_music_but_does_handle_speech() {
    let gpt = speech_chat();
    assert!(handles(&gpt, &want(None)));
    assert!(!handles(&gpt, &want(Some("music"))));
    assert!(handles(&gpt, &want(Some("speech"))));
    assert_eq!(suits_all(&gpt, &[]), Fitness::Verified);
}

#[test]
fn a_lyria_model_is_accepted_for_music() {
    let models = [speech_chat(), lyria(true)];
    let providers = [provider("openai", true), provider("google", true)];
    let pick = resolve(
        &music("render"),
        &catalog(&models, &providers),
        Scope::Agent,
    );
    assert_eq!(pick.route().unwrap().model, "lyria-3-pro-preview");
    assert_eq!(
        check(&want(Some("music")), &models, &providers, &[], false),
        CapabilityStatus::Available {
            route: ModelRoute {
                provider: "google".to_string(),
                model: "lyria-3-pro-preview".to_string()
            }
        }
    );
}

#[test]
fn a_music_model_is_never_picked_for_a_sound_effect() {
    let models = [lyria(true)];
    let providers = [provider("google", true)];
    let effect = StageNeed {
        stage: "render_effect".to_string(),
        writes: vec!["audio/*".to_string()],
        purpose: Some("sound_effect".to_string()),
        ..StageNeed::default()
    };

    assert_eq!(
        resolve(&effect, &catalog(&models, &providers), Scope::Agent),
        StagePick::Unknown {
            mime: "audio/*".to_string()
        }
    );
    assert_eq!(
        check(&want(Some("sound_effect")), &models, &providers, &[], false,),
        CapabilityStatus::Unknown
    );
}

#[test]
fn a_tts_model_is_not_picked_for_sound_effects_even_when_it_is_the_only_audio_maker() {
    let models = [speech_tts()];
    let providers = [provider("openai", true)];
    let effect = StageNeed {
        stage: "generate_effect".to_string(),
        writes: vec!["audio/*".to_string()],
        purpose: Some("sound_effect".to_string()),
        ..StageNeed::default()
    };
    let catalog = catalog(&models, &providers);
    let expected = StagePick::Unknown {
        mime: "audio/*".to_string(),
    };

    assert_eq!(resolve(&effect, &catalog, Scope::Agent), expected);
    let stale = MediaRouting {
        rules: vec![old_rule(&["gpt-4o-mini-tts"], Some("sound_effect"))],
        unfit: Vec::new(),
    };
    let routed = resolve_routed(
        &effect,
        &catalog,
        Scope::Agent,
        (&stale, &MediaRouting::default()),
    );
    assert_eq!(routed.pick, expected);
}

#[test]
fn with_nothing_made_for_music_set_up_google_is_offered_with_its_key_page() {
    let models = [speech_chat()];
    let providers = [provider("openai", true), provider("google", false)];
    let need = music("render");
    let pick = resolve(&need, &catalog(&models, &providers), Scope::Agent);
    let StagePick::Connect { offer } = &pick else {
        panic!("{pick:?}");
    };
    assert_eq!(offer.provider.id, "google");
    assert_eq!(
        offer.how,
        ConnectHow::ApiKey {
            provider: "google".to_string(),
            get_key_url: Some("https://aistudio.google.com/apikey".to_string())
        }
    );
    let said = reason(&need, &pick);
    assert!(said.contains("needs a provider for music"), "{said}");
    assert!(said.contains("GOOGLE (Lyria)"), "{said}");
    let status = check(&want(Some("music")), &models, &providers, &[], false);
    assert_eq!(
        status,
        CapabilityStatus::NeedsProvider {
            offer: offer.clone()
        }
    );
}

#[test]
fn the_offer_lists_the_catalogs_models_of_that_provider() {
    let models = [speech_chat(), lyria(false)];
    let providers = [provider("openai", true), provider("google", false)];
    let pick = resolve(
        &music("render"),
        &catalog(&models, &providers),
        Scope::Agent,
    );
    let StagePick::Connect { offer } = pick else {
        panic!("not an offer");
    };
    assert_eq!(offer.models, vec![lyria(false)]);
}

#[test]
fn an_unknown_model_is_used_when_nothing_verified_is_set_up_and_flagged() {
    let models = [speech_chat(), mystery()];
    let providers = [provider("openai", true), provider("acme", true)];
    let cat = catalog(&models, &providers);
    let need = music("render");
    let pick = resolve(&need, &cat, Scope::Agent);
    assert_eq!(pick.route().unwrap().model, "tunesmith-1");
    let said = reason_in(&need, &pick, &cat);
    assert!(said.contains("makes audio/* for music"), "{said}");
    assert!(said.contains("can't confirm tunesmith-1"), "{said}");
    // A model made for it needs no flag.
    let models = [mystery(), lyria(true)];
    let cat = catalog(&models, &providers);
    let pick = resolve(&need, &cat, Scope::Agent);
    assert_eq!(pick.route().unwrap().model, "lyria-3-pro-preview");
    assert!(!reason_in(&need, &pick, &cat).contains("can't confirm"));
    // Nor does a stage with no purpose, or a pick that is no model.
    let plain = StageNeed {
        purpose: None,
        ..need.clone()
    };
    let pick = resolve(&plain, &cat, Scope::Agent);
    assert!(!reason_in(&plain, &pick, &cat).contains("can't confirm"));
    assert!(
        stand_ins(
            &plain,
            &StagePick::Unknown {
                mime: String::new()
            },
            &cat
        )
        .is_empty()
    );
}

#[test]
fn a_provider_the_catalog_does_not_list_is_not_offered() {
    let models = [speech_chat()];
    let providers = [provider("openai", true)];
    let pick = resolve(
        &music("render"),
        &catalog(&models, &providers),
        Scope::Agent,
    );
    assert_eq!(
        pick,
        StagePick::Unknown {
            mime: "audio/*".to_string()
        }
    );
    assert_eq!(
        check(&want(Some("music")), &models, &providers, &[], false),
        CapabilityStatus::Unknown
    );
}

#[test]
fn a_stale_rule_for_a_speech_model_is_replaced_when_the_rules_are_read() {
    let models = [speech_chat(), lyria(true)];
    let providers = [provider("openai", true), provider("google", true)];
    let cat = catalog(&models, &providers);
    let stale = old_rule(&["gpt-audio-mini"], None);
    let mut project = MediaRouting {
        rules: vec![stale],
        unfit: Vec::new(),
    };
    let (user, _) = tables(MediaRouting::default());
    let routed = resolve_routed(&music("render"), &cat, Scope::Agent, (&project, &user));
    assert_eq!(routed.pick.route().unwrap().model, "lyria-3-pro-preview");
    let fresh = routed.record.unwrap();
    assert_eq!(fresh.purpose.as_deref(), Some("music"));
    // Recording it takes the stale purpose-less rule out.
    assert!(project.record(fresh));
    assert_eq!(project.rules.len(), 1);
    assert_eq!(project.rules[0].models, vec!["google/lyria-3-pro-preview"]);
    // The same choice kept next time.
    let again = resolve_routed(&music("render"), &cat, Scope::Agent, (&project, &user));
    assert_eq!(again.pick, routed.pick);
    assert_eq!(again.record, None);
    // And a speech need for the same type still uses the speech model.
    let speech = StageNeed {
        purpose: Some("speech".to_string()),
        ..music("narrate")
    };
    let narrated = resolve_routed(&speech, &cat, Scope::Agent, (&project, &user));
    assert_eq!(narrated.pick.route().unwrap().model, "gpt-audio-mini");
}

#[test]
fn a_kept_rule_for_an_unverified_model_gives_way_to_a_verified_one() {
    let providers = [provider("acme", true), provider("google", true)];
    let kept = MediaRouting {
        rules: vec![old_rule(&["tunesmith-1"], Some("music"))],
        unfit: Vec::new(),
    };
    let user = MediaRouting::default();
    let only = [mystery()];
    let routed = resolve_routed(
        &music("render"),
        &catalog(&only, &providers),
        Scope::Agent,
        (&kept, &user),
    );
    assert_eq!(routed.pick.route().unwrap().model, "tunesmith-1");
    assert_eq!(routed.record, None);
    let both = [mystery(), lyria(true)];
    let routed = resolve_routed(
        &music("render"),
        &catalog(&both, &providers),
        Scope::Agent,
        (&kept, &user),
    );
    assert_eq!(routed.pick.route().unwrap().model, "lyria-3-pro-preview");
    assert!(routed.record.is_some());
}

#[test]
fn a_model_a_run_showed_cannot_do_it_is_no_longer_chosen() {
    let models = [mystery()];
    let providers = [provider("acme", true), provider("google", false)];
    let mut project = MediaRouting::default();
    assert!(project.mark_unfit("acme/tunesmith-1", "Music", "400 unsupported request"));
    assert!(!project.mark_unfit("tunesmith-1", "music", "again"));
    assert!(project.is_unfit("tunesmith-1", "music"));
    assert!(!project.is_unfit("tunesmith-1", "speech"));
    assert!(!project.is_empty());
    let user = MediaRouting::default();
    let routed = resolve_routed(
        &music("render"),
        &catalog(&models, &providers),
        Scope::Agent,
        (&project, &user),
    );
    let StagePick::Connect { offer } = routed.pick else {
        panic!("not an offer");
    };
    assert_eq!(offer.provider.id, "google");
    // A need with no purpose is not held to the mark.
    let plain = StageNeed {
        purpose: None,
        ..music("render")
    };
    let routed = resolve_routed(
        &plain,
        &catalog(&models, &providers),
        Scope::Agent,
        (&project, &user),
    );
    assert_eq!(routed.pick.route().unwrap().model, "tunesmith-1");
}

#[test]
fn rules_for_different_purposes_sit_side_by_side_and_the_users_governs_all() {
    let mut table = MediaRouting::default();
    let music_rule = old_rule(&["lyria-3-pro-preview"], Some("music"));
    let speech_rule = old_rule(&["gpt-audio-mini"], Some("speech"));
    assert!(table.record(music_rule.clone()));
    assert!(table.record(speech_rule));
    assert_eq!(table.rules.len(), 2);
    // Nothing new to record.
    assert!(!table.record(music_rule));
    // A purpose-less automatic rule whose model suits the purpose stays.
    let fine = old_rule(&["lyria-3-pro-preview"], None);
    table.set(fine);
    assert!(table.record(old_rule(&["lyria-3-pro-preview", "x"], Some("music"))));
    assert_eq!(table.rules.len(), 3);
    // One a run showed cannot do it goes.
    table.set(old_rule(&["tunesmith-1"], None));
    table.mark_unfit("tunesmith-1", "music", "no");
    assert!(table.record(old_rule(&["google/lyria-3-pro-preview"], Some("music"))));
    assert!(
        table
            .rules
            .iter()
            .all(|rule| rule.models != ["tunesmith-1"])
    );
    // The user's rule has no purpose and governs every need of its type.
    let mut user = old_rule(&["muse-audio-1"], None);
    user.source = RuleSource::User;
    let models = [model(META, "muse-audio-1", &["audio/*"], true), lyria(true)];
    let providers = [provider("google", true), provider(META, true)];
    let none = MediaRouting::default();
    let routed = resolve_routed(
        &music("render"),
        &catalog(&models, &providers),
        Scope::Agent,
        (
            &MediaRouting::default(),
            &MediaRouting {
                rules: vec![user.clone()],
                unfit: Vec::new(),
            },
        ),
    );
    assert_eq!(routed.pick.route().unwrap().model, "muse-audio-1");
    // And hides an automatic rule of the same type in what is in effect.
    let both = MediaRouting {
        rules: vec![user, old_rule(&["lyria-3-pro-preview"], Some("music"))],
        unfit: Vec::new(),
    };
    assert_eq!(super::routing::effective(&both, &none).len(), 1);
    assert_eq!(super::routing::effective(&table, &none).len(), 2);
}

#[test]
fn a_stage_that_reads_its_own_output_type_still_gets_the_provider_offered() {
    // The model that makes music takes only text in, and the stage sees an
    // audio region too: the read stands in as text.
    let models = [speech_chat(), lyria(false)];
    let providers = [provider("openai", true), provider("google", false)];
    let need = StageNeed {
        reads: vec!["audio/*".to_string()],
        ..music("render")
    };
    let pick = resolve(&need, &catalog(&models, &providers), Scope::Agent);
    let StagePick::Connect { offer } = pick else {
        panic!("not an offer");
    };
    assert_eq!(offer.provider.id, "google");
    assert_eq!(offer.models, vec![lyria(false)]);
}

#[test]
fn a_connect_card_names_what_the_provider_is_for_without_a_purpose() {
    let models = [lyria(false)];
    let providers = [provider("google", false)];
    let plain = StageNeed {
        purpose: None,
        ..music("render")
    };
    let pick = resolve(&plain, &catalog(&models, &providers), Scope::Agent);
    assert!(reason(&plain, &pick).contains("needs GOOGLE connected"));
    // A purpose its provider's families don't list has no family to name.
    let sound = StageNeed {
        purpose: Some("yodeling".to_string()),
        ..music("render")
    };
    let pick = resolve(&sound, &catalog(&models, &providers), Scope::Agent);
    assert!(reason(&sound, &pick).contains("connect GOOGLE. It makes"));
}

#[test]
fn the_providers_unverified_models_ride_along_in_the_offer_the_table_makes() {
    let other = model("google", "tunes-1", &["audio/*"], false);
    let elsewhere = model("acme", "tunes-2", &["audio/*"], false);
    let models = [other.clone(), elsewhere];
    let providers = [provider("google", false), provider("acme", false)];
    let pick = resolve(
        &music("render"),
        &catalog(&models, &providers),
        Scope::Agent,
    );
    let StagePick::Connect { offer } = pick else {
        panic!("not an offer");
    };
    assert_eq!(offer.provider.id, "google");
    assert_eq!(offer.models, vec![other]);
}

fn user_rule(models: &[&str], purpose: Option<&str>) -> RouteRule {
    RouteRule {
        source: RuleSource::User,
        ..old_rule(models, purpose)
    }
}

fn effect() -> StageNeed {
    StageNeed {
        stage: "render_effect".to_string(),
        writes: vec!["audio/*".to_string()],
        purpose: Some("sound_effect".to_string()),
        ..StageNeed::default()
    }
}

fn routed_model(need: &StageNeed, rules: Vec<RouteRule>, models: &[ModelInfo]) -> Option<String> {
    let providers = [provider("google", true), provider("acme", true)];
    let user = MediaRouting {
        rules,
        unfit: Vec::new(),
    };
    let routed = resolve_routed(
        need,
        &catalog(models, &providers),
        Scope::Agent,
        (&MediaRouting::default(), &user),
    );
    routed.pick.route().map(|route| route.model.clone())
}

#[test]
fn a_purposeless_rule_for_a_music_model_does_not_take_sound_effects() {
    let models = [lyria(true), mystery()];
    let rule = user_rule(&["lyria-3-pro-preview"], None);
    assert_eq!(
        routed_model(&effect(), vec![rule.clone()], &models),
        Some("tunesmith-1".to_string())
    );
    assert_eq!(
        routed_model(&music("render"), vec![rule], &models),
        Some("lyria-3-pro-preview".to_string())
    );
}

#[test]
fn a_purposeless_rule_that_only_names_unfit_models_yields_to_the_next_rule() {
    let models = [lyria(true), mystery()];
    let rules = vec![
        user_rule(&["lyria-3-pro-preview"], None),
        user_rule(&["tunesmith-1"], None),
    ];
    assert_eq!(
        routed_model(&effect(), rules, &models),
        Some("tunesmith-1".to_string())
    );
}

#[test]
fn a_rule_for_a_purpose_never_picks_a_model_unfit_for_it() {
    let models = [lyria(true)];
    let rule = user_rule(&["lyria-3-pro-preview"], Some("sound_effect"));
    assert_eq!(routed_model(&effect(), vec![rule], &models), None);
}
