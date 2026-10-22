//! The models and media section, and which files are a kind's media, on
//! the game project's kinds.

use chrono::Utc;
use polywright_core::capability::resolve::META;
use polywright_core::capability::routing::MediaRouting;
use polywright_core::capability::{ProviderAuth, ProviderInfo};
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
    assert_eq!(
        uses,
        [MediaUse {
            mime: "image/*".to_string(),
            slots: vec!["spell's effect".to_string(), "sprite's frames".to_string()],
            makers: vec!["sprite-artist".to_string()],
            users: vec!["gameplay-builder".to_string(), "sprite-artist".to_string()],
        }]
    );
    assert!(is_media("video/mp4", &registry));
    assert!(!is_media("application/json", &registry));
    assert!(!is_media("text/*", &registry));
}

#[test]
fn the_section_names_the_model_that_makes_each_type_or_the_provider_to_connect() {
    let uses = [
        MediaUse {
            mime: "image/*".to_string(),
            slots: vec!["sprite's frames".to_string()],
            makers: vec!["sprite-artist".to_string()],
            users: vec!["gameplay-builder".to_string()],
        },
        MediaUse {
            mime: "video/*".to_string(),
            slots: vec!["cutscene's clip".to_string()],
            makers: Vec::new(),
            users: Vec::new(),
        },
        MediaUse {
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

#[test]
fn a_file_is_a_kind_s_media_by_its_folder_or_its_type() {
    let registry = MimeRegistry::builtin();
    let kinds = game_kinds();
    let sprite = |mime: &str| {
        Some(MediaFile {
            mime: mime.to_string(),
            kind: "sprite".to_string(),
        })
    };
    // In the sprites' folder, whatever it is called or Leviath knows of it.
    assert_eq!(
        media_for("art/sprites/x.ppm", &kinds, &registry),
        sprite("image/*")
    );
    assert_eq!(
        media_for("art/sprites/hero.txt", &kinds, &registry),
        sprite("image/*")
    );
    // A picture anywhere is a picture a kind keeps.
    assert_eq!(
        media_for("src/hero.png", &kinds, &registry),
        Some(MediaFile {
            mime: "image/png".to_string(),
            kind: "spell".to_string(),
        })
    );
    // Code, a level's JSON map and a file near the folder are not media.
    assert_eq!(media_for("src/main.cpp", &kinds, &registry), None);
    assert_eq!(media_for("levels/one-map.json", &kinds, &registry), None);
    assert_eq!(media_for("art/spritesheet.txt", &kinds, &registry), None);
    // A hidden file that keeps the folder is no picture.
    assert_eq!(media_for("art/sprites/.keep", &kinds, &registry), None);
    assert_eq!(media_for("art/sprites/.gitkeep", &kinds, &registry), None);
    // The folder's notes describe its media rather than pose as it.
    assert_eq!(media_for("art/sprites/README.md", &kinds, &registry), None);
    assert_eq!(media_for("art/sprites/style.md", &kinds, &registry), None);
    assert_eq!(media_for("art/sprites/NOTES.txt", &kinds, &registry), None);
    assert_eq!(media_for("art/sprites/LICENSE", &kinds, &registry), None);
    assert_eq!(
        media_for("art/sprites/changelog.rst", &kinds, &registry),
        None
    );
}

#[test]
fn bytes_must_be_the_media_they_claim() {
    let registry = MimeRegistry::builtin();
    let png = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0];
    assert!(real(&png, "image/png", &registry));
    assert!(real(&png, "image/*", &registry));
    assert!(!real(b"@@@@\n@..@\n", "image/png", &registry));
    // Bytes Leviath recognizes as another family are not a picture.
    let wav = *b"RIFF\0\0\0\0WAVEfmt ";
    assert!(!real(&wav, "image/*", &registry));
    // A type with no known leading bytes is taken on trust.
    assert!(real(
        b"P6 1 1 255 abc",
        "image/x-portable-pixmap",
        &registry
    ));
}

#[test]
fn only_a_model_the_stage_names_that_makes_the_type_counts() {
    let (models, _, _) = snapshot();
    let names = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    assert!(makes(&names(&["muse-image-1.0"]), "image/png", &models));
    assert!(makes(&names(&["meta/muse-image-1.0"]), "image/*", &models));
    assert!(!makes(&names(&["muse-spark-1.3"]), "image/png", &models));
    assert!(!makes(
        &names(&["other/muse-image-1.0"]),
        "image/png",
        &models
    ));
    assert!(!makes(&[], "image/png", &models));
}

#[test]
fn a_refusal_names_the_agent_that_makes_the_kind() {
    let registry = MimeRegistry::builtin();
    let sprite = MediaFile {
        mime: "image/*".to_string(),
        kind: "sprite".to_string(),
    };
    let mut artist = agent("sprite-artist", &["sprite"], &["sprite"], "muse-image-1.0");
    artist.graph["stages"][1]["output_routing"] = json!({"image/*": "frames"});
    assert_eq!(
        maker_words(&sprite, (&[artist.clone()], &[]), &registry),
        "sprite files are made by sprite-artist (muse-image-1.0); dispatch it instead."
    );
    let mut quiet = artist.clone();
    quiet.graph["stages"][1]
        .as_object_mut()
        .unwrap()
        .remove("output_routing");
    assert_eq!(
        maker_words(&sprite, (&[quiet], &[]), &registry),
        "sprite files are made by sprite-artist; dispatch it instead."
    );
    assert_eq!(
        maker_words(&sprite, (&[], &[]), &registry),
        "No agent makes sprite yet: have the Project Agent create one that produces it, and \
         PolyWright picks a model that makes image/*."
    );
    // One being set up is named too, once: a saved one goes by its models.
    let proposed = |id: &str| polywright_backend::tools::ProposedAgent {
        id: id.to_string(),
        name: id.to_string(),
        purpose: String::new(),
        consumes: Vec::new(),
        produces: vec![polywright_core::kind::KindRef {
            kind: polywright_core::kind::KindId::new("sprite").unwrap(),
            slot: None,
        }],
        read_only: false,
        why: String::new(),
    };
    let starting = [proposed("sprite-artist"), proposed("tile-artist")];
    assert_eq!(
        maker_words(&sprite, (&[artist], &starting), &registry),
        "sprite files are made by sprite-artist (muse-image-1.0) or tile-artist (being set \
         up); dispatch it instead."
    );
}
