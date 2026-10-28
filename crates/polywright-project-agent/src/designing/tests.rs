//! The pieces of a design and a dispatch that need no service.

use polywright_core::capability::ConnectHow;
use polywright_core::capability::{ModelRoute, ProviderAuth, ProviderInfo, ProviderOffer};

use super::*;
use crate::media::tests::snapshot;

fn model(provider: &str, id: &str) -> StagePick {
    StagePick::Model {
        route: ModelRoute {
            provider: provider.to_string(),
            model: id.to_string(),
        },
        bare: true,
    }
}

fn offer() -> ProviderOffer {
    ProviderOffer {
        provider: ProviderInfo {
            id: "google".to_string(),
            name: "Google".to_string(),
            auth: ProviderAuth::ApiKey,
            configured: false,
        },
        models: Vec::new(),
        how: ConnectHow::ApiKey {
            provider: "google".to_string(),
            get_key_url: None,
            steps: Vec::new(),
        },
    }
}

#[test]
fn a_stage_waits_for_a_provider_or_for_anything_at_all() {
    assert_eq!(waits(&model("meta", "muse-image-1.0")), None);
    assert_eq!(
        waits(&StagePick::Connect { offer: offer() }),
        Some(CapabilityStatus::NeedsProvider { offer: offer() })
    );
    for nothing in [
        StagePick::Unknown {
            mime: "model/*".to_string(),
        },
        StagePick::Offload {
            mime: "video/*".to_string(),
        },
    ] {
        assert_eq!(waits(&nothing), Some(CapabilityStatus::Unknown));
    }
}

#[test]
fn a_stage_is_covered_by_a_model_it_names_that_is_set_up_and_fits() {
    let snapshot = snapshot();
    let tables = &UnfitMarks::default();
    let render = StageNeed {
        purpose: None,
        stage: "render".to_string(),
        reads: vec!["image/*".to_string()],
        writes: vec!["image/*".to_string()],
        tools: false,
        clarity: Default::default(),
    };
    let named = |models: &[&str]| {
        vec![StageModels {
            stage: "render".to_string(),
            models: models.iter().map(|m| m.to_string()).collect(),
        }]
    };
    assert!(covered(
        &render,
        &named(&["muse-image-1.0"]),
        &snapshot,
        tables
    ));
    assert!(covered(
        &render,
        &named(&["meta/muse-image-1.0"]),
        &snapshot,
        tables
    ));
    assert!(!covered(
        &render,
        &named(&["muse-spark-1.3"]),
        &snapshot,
        tables
    ));
    assert!(!covered(
        &render,
        &named(&["google/muse-image-1.0"]),
        &snapshot,
        tables
    ));
    // Veo is known but not set up.
    let film = StageNeed {
        writes: vec!["video/*".to_string()],
        reads: Vec::new(),
        ..render.clone()
    };
    assert!(!covered(
        &film,
        &named(&["veo-3.1-fast"]),
        &snapshot,
        tables
    ));
    assert!(!covered(&render, &[], &snapshot, tables));
}

#[test]
fn a_browsing_stage_is_not_covered_by_a_model_without_tools_or_room() {
    let (mut models, providers, order) = snapshot();
    let tables = &UnfitMarks::default();
    let browse = StageNeed {
        stage: "explore".to_string(),
        tools: true,
        ..StageNeed::default()
    };
    let named = vec![StageModels {
        stage: "explore".to_string(),
        models: vec!["quick-1".to_string()],
    }];
    let quick = |tools: bool, window: Option<u32>| ModelInfo {
        provider: "acme".to_string(),
        model: "quick-1".to_string(),
        display_name: None,
        input_types: vec!["text/*".to_string()],
        output_types: vec!["text/*".to_string()],
        supports_tools: tools,
        context_window: window,
        configured: true,
        pricing: None,
    };
    for (tools, window, covers) in [
        (true, None, true),
        (true, Some(200_000), true),
        (false, None, false),
        (true, Some(8_000), false),
    ] {
        models.push(quick(tools, window));
        let snapshot = (models.clone(), providers.clone(), order.clone());
        assert_eq!(
            covered(&browse, &named, &snapshot, tables),
            covers,
            "{tools} {window:?}"
        );
        models.pop();
    }
    // A stage that uses no tools may use it either way.
    let quiet = StageNeed {
        tools: false,
        ..browse
    };
    models.push(quick(false, Some(8_000)));
    let snapshot = (models, providers, order);
    assert!(covered(&quiet, &named, &snapshot, tables));
}

fn audio_model(provider: &str, id: &str) -> ModelInfo {
    ModelInfo {
        provider: provider.to_string(),
        model: id.to_string(),
        display_name: None,
        input_types: vec!["text/*".to_string()],
        output_types: vec!["audio/*".to_string()],
        supports_tools: false,
        context_window: None,
        configured: true,
        pricing: None,
    }
}

#[test]
fn a_pinned_model_marked_unfit_or_outdone_by_one_made_for_the_purpose_is_not_covered() {
    let music = StageNeed {
        purpose: Some("music".to_string()),
        stage: "render".to_string(),
        reads: Vec::new(),
        writes: vec!["audio/*".to_string()],
        tools: false,
        clarity: Default::default(),
    };
    let pinned = |name: &str| {
        vec![StageModels {
            stage: "render".to_string(),
            models: vec![name.to_string()],
        }]
    };
    let none = UnfitMarks::default();
    let (models, providers, order) = snapshot();
    let with = |extra: &[ModelInfo]| {
        let mut all = models.clone();
        all.extend(extra.iter().cloned());
        (all, providers.clone(), order.clone())
    };
    let mystery = audio_model("acme", "tunesmith-1");
    let lyria = audio_model("google", "lyria-3-pro-preview");
    let speech = audio_model("openai", "gpt-audio-mini");
    let speech_tts = audio_model("openai", "gpt-4o-mini-tts");

    // An unknown model covers the stage while nothing made for music is set up.
    let alone = with(std::slice::from_ref(&mystery));
    assert!(covered(&music, &pinned("tunesmith-1"), &alone, &none));
    // A speech model is known not to make music.
    let speechy = with(std::slice::from_ref(&speech));
    assert!(!covered(&music, &pinned("gpt-audio-mini"), &speechy, &none));
    let tts_only = with(std::slice::from_ref(&speech_tts));
    let effect = StageNeed {
        purpose: Some("sound_effect".to_string()),
        ..music.clone()
    };
    assert!(!covered(
        &effect,
        &pinned("gpt-4o-mini-tts"),
        &tts_only,
        &none
    ));
    // A run showed the model can't: its mark uncovers it.
    let mut marked = UnfitMarks::default();
    marked.mark_unfit("tunesmith-1", "music", "refused");
    assert!(!covered(&music, &pinned("tunesmith-1"), &alone, &marked));
    assert!(!covered(
        &music,
        &pinned("acme/tunesmith-1"),
        &alone,
        &marked
    ));
    // A mark for another purpose changes nothing.
    assert!(covered(
        &StageNeed {
            purpose: Some("sound_effect".to_string()),
            ..music.clone()
        },
        &pinned("tunesmith-1"),
        &alone,
        &marked
    ));
    // Once a model made for music is set up, the unknown one gives way.
    let both = with(&[mystery, lyria]);
    assert!(!covered(&music, &pinned("tunesmith-1"), &both, &none));
    assert!(covered(
        &music,
        &pinned("lyria-3-pro-preview"),
        &both,
        &none
    ));
}

#[test]
fn a_stage_that_names_no_models_is_routed_over_the_whole_catalog() {
    let snapshot = snapshot();
    let render = StageNeed {
        purpose: None,
        stage: "render".to_string(),
        reads: Vec::new(),
        writes: vec!["image/*".to_string()],
        tools: false,
        clarity: Default::default(),
    };
    let routed = stage_status_declared(&render, &[], &snapshot, &UnfitMarks::default());
    assert_eq!(routed.stage, "render");
    assert!(
        matches!(routed.status, CapabilityStatus::Available { .. }),
        "{:?}",
        routed.status
    );
}

#[test]
fn a_saved_agent_whose_output_workflow_is_broken_is_not_run() {
    let unit = crate::tests::support::Rig::new(Vec::new()).unit();
    let mut agent = crate::tests::routing::mine("tidy", Vec::new(), true);
    // It hands back, but names no first stage.
    agent.graph["entry"] = serde_json::json!("");
    let refused = unit.service.ready(&agent).err().unwrap_or_default();
    assert!(
        refused.starts_with("This saved agent has an invalid output workflow: "),
        "{refused}"
    );
}
