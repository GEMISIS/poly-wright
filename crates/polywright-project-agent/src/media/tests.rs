//! The models and media section, on the game project's kinds.

use chrono::Utc;
use polywright_core::capability::resolve::META;
use polywright_core::capability::routing::MediaRouting;
use polywright_core::capability::{ModelInfo, ProviderAuth, ProviderInfo};
use polywright_core::kind::KindId;
use polywright_core::specialist::SPECIALIST_SCHEMA;
use serde_json::json;

use super::*;
use crate::repair::tests::game_kinds;

fn model(provider: &str, id: &str, inputs: &[&str], outputs: &[&str], on: bool) -> ModelInfo {
    ModelInfo {
        provider: provider.to_string(),
        model: id.to_string(),
        display_name: None,
        input_types: inputs.iter().map(|s| s.to_string()).collect(),
        output_types: outputs.iter().map(|s| s.to_string()).collect(),
        supports_tools: false,
        configured: on,
        pricing: None,
    }
}

/// Muse Spark and Muse Image set up; Google's Veo known, not set up.
pub(crate) fn snapshot() -> Snapshot {
    let models = vec![
        model(
            META,
            "muse-spark-1.3",
            &["text/*", "image/*", "video/*"],
            &["text/*"],
            true,
        ),
        model(
            META,
            "muse-image-1.0",
            &["text/*", "image/*"],
            &["image/*"],
            true,
        ),
        model(
            "google",
            "veo-3.1-fast",
            &["text/*", "image/*"],
            &["video/*"],
            false,
        ),
    ];
    let providers = vec![
        ProviderInfo {
            id: META.to_string(),
            name: "Meta".to_string(),
            auth: ProviderAuth::ApiKey,
            configured: true,
        },
        ProviderInfo {
            id: "google".to_string(),
            name: "Google".to_string(),
            auth: ProviderAuth::ApiKey,
            configured: false,
        },
    ];
    (models, providers, vec![META.to_string()])
}

fn kind(id: &str) -> KindRef {
    KindRef {
        kind: KindId::new(id).unwrap(),
        slot: None,
    }
}

/// An agent that makes `produces` and works from `consumes`, its `render`
/// stage on `model`.
pub(crate) fn agent(
    id: &str,
    consumes: &[&str],
    produces: &[&str],
    model: &str,
) -> ProjectSpecialist {
    ProjectSpecialist {
        schema: SPECIALIST_SCHEMA,
        id: id.to_string(),
        name: id.to_string(),
        description: String::new(),
        read_only: false,
        needs: Vec::new(),
        consumes: consumes.iter().map(|k| kind(k)).collect(),
        produces: produces.iter().map(|k| kind(k)).collect(),
        route: None,
        regions: Vec::new(),
        model_reason: String::new(),
        graph: json!({"stages": [
            {"name": "plan", "model": {"models": [{"model": "muse-spark-1.3"}]}},
            {"name": "render", "model": {"models": [{"model": model}]},
             "output_routing": {"image/*": "frames"}}
        ]}),
        created_at: Utc::now(),
    }
}

#[test]
fn the_game_keeps_pictures_made_by_one_agent_and_used_by_another() {
    let registry = MimeRegistry::builtin();
    let agents = [
        agent("sprite-artist", &["sprite"], &["sprite"], "muse-image-1.0"),
        agent(
            "gameplay-builder",
            &["spell", "sprite"],
            &["level"],
            "muse-spark-1.3",
        ),
    ];
    let uses = media_uses(&game_kinds(), &registry, &agents);
    // The sprite's frames say what they are for; the spell's effect doesn't.
    assert_eq!(
        uses,
        [
            MediaUse {
                purpose: None,
                mime: "image/*".to_string(),
                slots: vec!["spell's effect".to_string()],
                makers: Vec::new(),
                users: vec!["gameplay-builder".to_string()],
            },
            MediaUse {
                purpose: Some("sprite".to_string()),
                mime: "image/*".to_string(),
                slots: vec!["sprite's frames".to_string()],
                makers: vec!["sprite-artist".to_string()],
                users: vec!["sprite-artist".to_string(), "gameplay-builder".to_string()],
            },
        ]
    );
    assert!(is_media("video/mp4", &registry));
    assert!(!is_media("application/json", &registry));
    assert!(!is_media("text/*", &registry));
}

#[test]
fn the_section_names_the_model_that_makes_each_type_or_the_provider_to_connect() {
    let uses = [
        MediaUse {
            purpose: None,
            mime: "image/*".to_string(),
            slots: vec!["sprite's frames".to_string()],
            makers: vec!["sprite-artist".to_string()],
            users: vec!["gameplay-builder".to_string()],
        },
        MediaUse {
            purpose: None,
            mime: "video/*".to_string(),
            slots: vec!["cutscene's clip".to_string()],
            makers: Vec::new(),
            users: Vec::new(),
        },
        MediaUse {
            purpose: None,
            mime: "model/gltf-binary".to_string(),
            slots: vec!["prop's mesh".to_string()],
            makers: Vec::new(),
            users: Vec::new(),
        },
    ];
    let none = MediaRouting::default();
    let text = section(&uses, &snapshot(), (&none, &none));
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(
        lines[1],
        "- image/* (sprite's frames): agents make it on muse-image-1.0 (meta, set up); \
         PolyWright reads it on muse-spark-1.3 (meta, set up). Made by sprite-artist. Used by \
         gameplay-builder."
    );
    assert_eq!(
        lines[2],
        "- video/* (cutscene's clip): agents make it on google/veo-3.1-fast once Google is \
         connected, key from https://aistudio.google.com/apikey; PolyWright reads it on \
         muse-spark-1.3 (meta, set up). No agent makes it yet: create one with \
         create_specialist."
    );
    assert_eq!(
        lines[3],
        "- model/gltf-binary (prop's mesh): agents make it with nothing Leviath offers yet; the \
         provider scout can find or write a provider for one; PolyWright can't read it itself; \
         an agent does. No agent makes it yet: create one with create_specialist."
    );
    assert!(text.ends_with(MEDIA_RULE), "{text}");
}
