//! The models and media section, on the game project's kinds.

use polywright_core::clock::Timestamp;
const META: &str = "meta";
use polywright_core::capability::limits::Limits;
use polywright_core::capability::routing::UnfitMarks;
use polywright_core::capability::{ModelInfo, ProviderAuth, ProviderInfo};
use polywright_core::kind::{KindCatalog, KindId};
use polywright_core::specialist::SPECIALIST_SCHEMA;
use serde_json::json;

use super::*;
use crate::repair::tests::{game_kind_defs, game_kinds};
use crate::tests::support::{layout, pinned, taking, task_input};

fn model(provider: &str, id: &str, inputs: &[&str], outputs: &[&str], on: bool) -> ModelInfo {
    ModelInfo {
        provider: provider.to_string(),
        model: id.to_string(),
        display_name: None,
        input_types: inputs.iter().map(|s| s.to_string()).collect(),
        output_types: outputs.iter().map(|s| s.to_string()).collect(),
        supports_tools: outputs == ["text/*"],
        context_window: None,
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
        focus: None,
        needs: Vec::new(),
        consumes: consumes.iter().map(|k| kind(k)).collect(),
        produces: produces.iter().map(|k| kind(k)).collect(),
        route: None,
        regions: Vec::new(),
        model_reason: String::new(),
        graph: json!({
            "entry": "plan",
            "inputs": [task_input()],
            "layout": layout(vec![pinned("task"), taking("frames", "image/*")]),
            "stages": [
                {"name": "plan", "model": {"models": [{"model": "muse-spark-1.3"}]}},
                {"name": "render", "model": {"models": [{"model": model}]},
                 "output_routing": {"image/*": "frames"}}
            ],
            "edges": [{"name": "planned", "from": "plan", "to": "render"}],
        }),
        stages: Vec::new(),
        roles: Vec::new(),
        created_at: Timestamp::now(),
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
    let none = UnfitMarks::default();
    let text = section(&uses, (&snapshot(), None), &none, &Limits::new());
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(
        lines[1],
        "- image/* (sprite's frames): agents make it on muse-image-1.0 (meta, set up); \
         PolyWright reads it on muse-spark-1.3 (meta, set up). Made by sprite-artist. Used by \
         gameplay-builder."
    );
    assert_eq!(
        lines[2],
        "- video/* (cutscene's clip): agents make it on veo-3.1-fast once Google is \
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

#[test]
fn a_provider_that_makes_the_purpose_is_named_without_a_model_and_with_its_key_page() {
    let uses = [MediaUse {
        purpose: Some("music".to_string()),
        mime: "audio/*".to_string(),
        slots: vec!["track's clip".to_string()],
        makers: Vec::new(),
        users: Vec::new(),
    }];
    let none = UnfitMarks::default();
    let text = section(&uses, (&snapshot(), None), &none, &Limits::new());
    assert!(
        text.contains(
            "agents make it once Google is connected, key from https://aistudio.google.com/apikey"
        ),
        "{text}"
    );
}

#[test]
fn a_key_page_comes_from_the_guide_when_the_offer_has_none() {
    let offer = |how| StagePick::Connect {
        offer: polywright_core::capability::ProviderOffer {
            provider: ProviderInfo {
                id: "openai".to_string(),
                name: "OpenAI".to_string(),
                auth: ProviderAuth::ApiKey,
                configured: false,
            },
            models: Vec::new(),
            how,
        },
    };
    let how = ConnectHow::ApiKey {
        provider: "openai".to_string(),
        get_key_url: None,
        steps: Vec::new(),
    };
    assert_eq!(
        pick_words(&offer(how)),
        "once OpenAI is connected, key from https://platform.openai.com/api-keys"
    );
}

#[test]
fn an_agent_that_both_makes_and_uses_a_kind_is_listed_once_per_slot() {
    let registry = MimeRegistry::builtin();
    let agents = [agent(
        "sprite-artist",
        &["sprite"],
        &["sprite"],
        "muse-image-1.0",
    )];
    let mut defs = game_kind_defs();
    let sprite = defs
        .iter_mut()
        .find(|def| def.id.as_str() == "sprite")
        .unwrap();
    let mut alt = sprite.parts[0].clone();
    alt.name = "alt".to_string();
    sprite.parts.push(alt);
    let kinds = KindCatalog::with_project(defs).0;
    let uses = media_uses(&kinds, &registry, &agents);
    let frames = uses
        .iter()
        .find(|entry| entry.slots.len() == 2)
        .expect("one entry for both slots");
    assert_eq!(frames.makers, ["sprite-artist"]);
    assert_eq!(frames.users, ["sprite-artist"]);
}

#[test]
fn polywright_reads_only_on_the_project_agents_own_lists() {
    let uses = [MediaUse {
        purpose: None,
        mime: "video/*".to_string(),
        slots: vec!["cutscene's clip".to_string()],
        makers: Vec::new(),
        users: Vec::new(),
    }];
    let none = UnfitMarks::default();
    let order = vec!["google".to_string()];
    // Gemini reads video for Google, but is on none of its lists: an agent
    // reads it.
    let off = model(
        "google",
        "gemini-3-pro",
        &["text/*", "video/*"],
        &["text/*"],
        true,
    );
    let text = section(
        &uses,
        (&(vec![off.clone()], Vec::new(), order.clone()), None),
        &none,
        &Limits::new(),
    );
    assert!(
        text.contains("PolyWright can't read it itself; an agent does"),
        "{text}"
    );
    // The user's own pick reads it in the app.
    let picked = section(
        &uses,
        (
            &(vec![off], Vec::new(), order.clone()),
            Some("gemini-3-pro"),
        ),
        &none,
        &Limits::new(),
    );
    assert!(
        picked.contains("PolyWright reads it on gemini-3-pro"),
        "{picked}"
    );
    // gemini-4-argon is on its lists, and set up: it reads it in the app.
    let on = model(
        "google",
        "gemini-4-argon",
        &["text/*", "video/*"],
        &["text/*"],
        true,
    );
    let text = section(
        &uses,
        (&(vec![on], Vec::new(), order), None),
        &none,
        &Limits::new(),
    );
    assert!(
        text.contains("PolyWright reads it on gemini-4-argon"),
        "{text}"
    );
}

#[test]
fn the_section_says_why_when_the_models_or_the_kinds_can_t_be_read() {
    use polywright_context::testing::Seed;
    let unit = crate::tests::support::Rig::new(Vec::new()).unit();
    for kind in game_kind_defs() {
        unit.rig.store.inner.save_kind(&kind).unwrap();
    }
    unit.rig
        .backend
        .inner
        .on_models(Err(polywright_backend::BackendError::Unavailable(
            "down".to_owned(),
        )));
    let text = unit.service.media_text().unwrap();
    assert!(text.ends_with(MEDIA_RULE), "{text}");
    unit.rig.store.fail.set("load_kinds");
    assert_eq!(unit.service.media_text(), None);
    let need = polywright_core::capability::ContentNeed {
        mime: "image/png".to_owned(),
        direction: polywright_core::capability::Direction::Write,
        why: String::new(),
        purpose: None,
    };
    assert_eq!(unit.service.maker_line(&[need]), "");
}
