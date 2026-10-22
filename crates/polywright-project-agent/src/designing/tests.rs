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
    let render = StageNeed {
        purpose: None,
        stage: "render".to_string(),
        reads: vec!["image/*".to_string()],
        writes: vec!["image/*".to_string()],
        tools: false,
    };
    let named = |models: &[&str]| {
        vec![StageModels {
            stage: "render".to_string(),
            models: models.iter().map(|m| m.to_string()).collect(),
        }]
    };
    assert!(covered(&render, &named(&["muse-image-1.0"]), &snapshot));
    assert!(covered(
        &render,
        &named(&["meta/muse-image-1.0"]),
        &snapshot
    ));
    assert!(!covered(&render, &named(&["muse-spark-1.3"]), &snapshot));
    assert!(!covered(
        &render,
        &named(&["google/muse-image-1.0"]),
        &snapshot
    ));
    // Veo is known but not set up.
    let film = StageNeed {
        writes: vec!["video/*".to_string()],
        reads: Vec::new(),
        ..render.clone()
    };
    assert!(!covered(&film, &named(&["veo-3.1-fast"]), &snapshot));
    assert!(!covered(&render, &[], &snapshot));
}

#[test]
fn routing_reads_as_each_stage_and_its_model() {
    let picks = [
        ("plan".to_string(), model("meta", "muse-spark-1.3")),
        (
            "render".to_string(),
            StagePick::Unknown {
                mime: "model/*".to_string(),
            },
        ),
    ];
    assert_eq!(
        routing_words(&picks),
        "PolyWright chose each stage's model: plan on muse-spark-1.3, render waits for a model."
    );
}
