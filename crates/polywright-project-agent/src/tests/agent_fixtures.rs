//! The agents a live run's creator designed (run 15's hop game), each
//! saved into a project and dispatched the way the Project Agent
//! dispatches one, through the real launch: the fake backend resolves it
//! as Leviath would, so a design the launch sends something it does not
//! take, or that Leviath's reader does not take, fails to start here.

use polywright_backend::tools::DISPATCH_SPECIALIST;
use polywright_core::capability::{ModelInfo, ProviderAuth, ProviderInfo};
use polywright_core::decision::AutonomyLevel;
use polywright_core::settings::UserSettings;
use polywright_core::specialist::ProjectSpecialist;
use polywright_core::store::StateStore;
use serde_json::json;

use super::support::*;

/// The five designs, as the run saved them.
const DESIGNS: [(&str, &str); 5] = [
    ("composer", include_str!("fixtures/agents/composer.toml")),
    (
        "godot-developer",
        include_str!("fixtures/agents/godot-developer.toml"),
    ),
    (
        "level-designer",
        include_str!("fixtures/agents/level-designer.toml"),
    ),
    (
        "sound-designer",
        include_str!("fixtures/agents/sound-designer.toml"),
    ),
    (
        "sprite-artist",
        include_str!("fixtures/agents/sprite-artist.toml"),
    ),
];

/// A model `provider` serves that reads `inputs` and makes `outputs`.
fn model(provider: &str, id: &str, inputs: &[&str], outputs: &[&str], tools: bool) -> ModelInfo {
    ModelInfo {
        provider: provider.to_string(),
        model: id.to_string(),
        display_name: None,
        input_types: inputs.iter().map(|s| s.to_string()).collect(),
        output_types: outputs.iter().map(|s| s.to_string()).collect(),
        supports_tools: tools,
        context_window: None,
        configured: true,
        pricing: None,
    }
}

/// The models the designs name, as the run's machine had them: Meta's
/// Muse models and Google's music models.
fn models() -> Vec<ModelInfo> {
    let text = ["text/*"];
    vec![
        model(
            "meta",
            "muse-spark-1.3",
            &["text/*", "image/*"],
            &text,
            true,
        ),
        model(
            "meta",
            "muse-wonder-1.0",
            &["text/*", "image/*", "audio/*"],
            &text,
            true,
        ),
        model(
            "meta",
            "muse-image-1.0",
            &["text/*", "image/*"],
            &["image/*"],
            false,
        ),
        model("google", "lyria-3-clip-preview", &text, &["audio/*"], false),
        model("google", "lyria-3-pro-preview", &text, &["audio/*"], false),
        model("google", "lyria-3.5", &text, &["audio/*"], false),
    ]
}

/// Both providers, connected, Meta first.
fn providers() -> (Vec<ProviderInfo>, Vec<String>) {
    let provider = |id: &str| ProviderInfo {
        id: id.to_string(),
        name: id.to_uppercase(),
        auth: ProviderAuth::ApiKey,
        configured: true,
    };
    (
        vec![provider("meta"), provider("google")],
        vec!["meta".to_string(), "google".to_string()],
    )
}

/// Nothing of the run's machine came along with the designs.
#[test]
fn the_designs_carry_nothing_of_the_machine_they_were_made_on() {
    for (id, text) in DESIGNS {
        for secret in ["/Users/", "api_key", "API_KEY", "token=", "sk-"] {
            assert!(!text.contains(secret), "{id} holds {secret}");
        }
    }
}

/// Each design reads as a saved agent, and dispatched by the Project Agent
/// with a brief (a task, constraints and acceptance), its launch starts on
/// the backend: Leviath's resolver takes what PolyWright sends it.
#[test]
fn every_agent_a_live_run_designed_starts_as_the_project_agent_dispatches_it() {
    for (id, text) in DESIGNS {
        let design: ProjectSpecialist = toml::from_str(text).expect(id);
        assert_eq!(design.id, id);
        let args = json!({
            "specialist": id,
            "title": format!("Try the {id}"),
            "task": "Do one piece of its work on the first level.",
            "constraints": ["Keep it small."],
            "acceptance": ["It reports what it did."]
        });
        let rig = Rig::new(vec![
            calls(vec![call("d", DISPATCH_SPECIALIST, args)]),
            reply("Started."),
        ])
        .settings(UserSettings {
            autonomy: AutonomyLevel::Autonomous,
            ..UserSettings::default()
        });
        rig.store.inner.save_specialist(&design).unwrap();
        rig.backend.inner.on_models(Ok(models()));
        rig.backend.inner.on_providers(Ok(providers()));
        let mut h = rig.start();
        let conversation = h.open();
        h.say(&conversation, &format!("Run the {id}"));
        let started = h.rig.backend.wait_started(1);
        assert_eq!(started[0].specialist, id);
        assert!(
            started[0].graph.get("entry").is_some(),
            "{id} launches its own design"
        );
        h.stop();
    }
}
