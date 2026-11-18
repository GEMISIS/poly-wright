//! A media model's stage names no tools and is prompted from its brief, on
//! the Sound Designer of a real project setup: its music stage on Lyria
//! named `context_read` and routed nothing, so PolyWright left it alone,
//! Leviath asked Lyria for no audio, Lyria answered `<instrumental>` four
//! times as text, and the agent was saved with no needs.

use leviath_runtime::spec::graph::RunGraph;
use leviath_runtime::spec::issues::SpecPath;
use polywright_backend::tools::DISPATCH_SPECIALIST;
use polywright_context::testing::Seed;
use polywright_core::capability::{Direction, ModelInfo};
use polywright_core::clock::Timestamp;
use polywright_core::decision::AutonomyLevel;
use polywright_core::kind::{KindDef, KindRef};
use polywright_core::settings::UserSettings;
use polywright_core::specialist::{ProjectSpecialist, SPECIALIST_SCHEMA};
use polywright_core::store::StateStore;
use polywright_core::task::MADE_REGION;
use serde_json::{Value, json};

use super::kinds::{kind, muse};
use super::media_routing::{asked, designing, saved};
use super::support::*;

/// The Sound Designer's graph as its creator designed it, its prompts
/// shortened: a brief stage that writes `briefs`, a music stage on Lyria
/// that names `context_read` and routes nothing, a sound-effect stage
/// waiting for a model, and a verify stage.
const GRAPH: &str = include_str!("fixtures/sound_designer_graph.json");

const SPELL: &str = r#"
id = "spell"
name = "Spell"
description = "A spell a mage casts."
[[parts]]
name = "icon"
accepts = ["image/*"]
[[parts]]
name = "sound"
accepts = ["audio/*"]
[layout]
folder = "art/spells"
file = "{id}-{slot}.{ext}"
"#;

const LEVEL: &str = r#"
id = "level"
name = "Level"
description = "A playable level."
[[parts]]
name = "map"
accepts = ["application/json"]
[[parts]]
name = "music"
accepts = ["audio/*"]
[layout]
folder = "art/levels"
file = "{id}-{slot}.{ext}"
"#;

fn graph() -> Value {
    serde_json::from_str(GRAPH).unwrap()
}

fn lyria() -> ModelInfo {
    ModelInfo {
        provider: "openrouter".to_string(),
        model: "google/lyria-3-clip-preview".to_string(),
        display_name: None,
        input_types: vec!["text/*".to_string()],
        output_types: vec!["text/*".to_string(), "audio/*".to_string()],
        supports_tools: false,
        context_window: None,
        configured: true,
        pricing: None,
    }
}

fn produces() -> Vec<KindRef> {
    vec![
        KindRef {
            kind: kind("spell"),
            slot: Some("sound".to_string()),
        },
        KindRef {
            kind: kind("level"),
            slot: Some("music".to_string()),
        },
    ]
}

fn sound_designer() -> ProjectSpecialist {
    ProjectSpecialist {
        schema: SPECIALIST_SCHEMA,
        id: "sound-designer".to_string(),
        name: "Sound Designer".to_string(),
        description: "Makes spell sound effects and level music themes.".to_string(),
        read_only: true,
        focus: None,
        needs: Vec::new(),
        consumes: Vec::new(),
        produces: produces(),
        route: None,
        regions: Vec::new(),
        model_reason: "Lyria makes music.".to_string(),
        graph: graph(),
        stages: Vec::new(),
        roles: Vec::new(),
        created_at: Timestamp::now(),
    }
}

/// `rig` with the project's spell and level kinds, and Muse Spark and
/// Lyria set up.
fn with_audio_kinds(rig: Rig) -> Rig {
    for text in [SPELL, LEVEL] {
        let def: KindDef = toml::from_str(text).unwrap();
        rig.store.inner.save_kind(&def).unwrap();
    }
    rig.backend.inner.on_models(Ok(vec![muse(), lyria()]));
    rig
}

fn stage<'a>(graph: &'a Value, name: &str) -> &'a Value {
    let stages = graph["stages"].as_array().unwrap();
    stages.iter().find(|stage| stage["name"] == name).unwrap()
}

/// The music stage as PolyWright sends it: no tools for Lyria to be asked
/// to call, its audio routed so Leviath asks for audio, and its prompt the
/// briefs.
fn assert_music_is_held_to_its_brief(graph: &Value) {
    let music = stage(graph, "music");
    assert_eq!(music["tools"], json!([]), "{music}");
    assert_eq!(music.get("tool_routing"), None, "{music}");
    assert_eq!(music["output_routing"], json!({"audio/*": MADE_REGION}));
    assert_eq!(music["prompt_regions"], json!(["briefs"]));
    // The stages that work by tools keep them (beside the store's, when it
    // is dispatched).
    let own: Vec<&Value> = stage(graph, "brief")["tools"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|tool| !tool.as_str().unwrap().starts_with("items__"))
        .collect();
    assert_eq!(
        json!(own),
        json!([
            "read_file",
            "read_files",
            "list_dir",
            "context_write",
            "context_append",
            "context_read"
        ])
    );
    assert_eq!(stage(graph, "verify")["tools"], json!(["submit_output"]));
}

#[test]
fn a_saved_sound_designer_s_music_stage_is_sent_with_no_tools_and_its_audio_asked_for() {
    let args = json!({
        "specialist": "sound-designer",
        "title": "Slice: level/frozen-spring",
        "task": "Calm-but-cold looping background music theme for the Frozen Spring.",
    });
    let rig = Rig::new(vec![
        calls(vec![call("d", DISPATCH_SPECIALIST, args)]),
        reply("Started."),
    ])
    .settings(UserSettings {
        autonomy: AutonomyLevel::Autonomous,
        ..UserSettings::default()
    });
    let rig = with_audio_kinds(rig);
    rig.store.inner.save_specialist(&sound_designer()).unwrap();
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Score the Frozen Spring");
    let request = h.rig.backend.wait_started(1)[0].clone();
    assert_music_is_held_to_its_brief(&request.graph);
    // The store's readers go without asking (a graph's permissions can
    // only tighten Leviath's); its writers still ask.
    let allow = &request.allow;
    assert!(
        allow.iter().any(|tool| tool == "items__read_item"),
        "{allow:?}"
    );
    assert!(
        !allow.iter().any(|tool| tool.starts_with("items__propose")),
        "{allow:?}"
    );
    // And Leviath takes the graph as it is sent.

    let mut sent = request.graph.clone();
    sent["layout"]["total_budget_tokens"] = json!(100_000);
    let parsed: RunGraph = serde_json::from_value(sent).expect("Leviath reads the graph");
    let checked = parsed.validate(&SpecPath::root().field("graph"));
    assert!(checked.is_ok(), "{checked:?}");
    h.stop();
}

#[test]
fn a_designed_sound_designer_is_saved_with_its_music_stage_repaired_and_its_need() {
    let rig = Rig::new(vec![
        calls(vec![call(
            "c",
            polywright_backend::tools::CREATE_SPECIALIST,
            asked("sound-designer", &[], &["spell", "level"]),
        )]),
        reply("Done."),
    ])
    .settings(UserSettings {
        autonomy: AutonomyLevel::Autonomous,
        ..UserSettings::default()
    });
    let rig = with_audio_kinds(rig);
    let draft = json!({
        "id": "sound-designer",
        "name": "Sound Designer",
        "description": "Makes spell sound effects and level music themes.",
        "read_only": true,
        "needs": [],
        "consumes": [],
        "produces": produces(),
        "model_reason": "Lyria makes music.",
        "stages": [
            {"name": "brief", "role": "plan", "purpose": "prose", "outputs": []},
            {"name": "music", "role": "make", "purpose": "music", "outputs": ["audio/*"],
             "kind": {"kind": "level", "slot": "music"}},
            {"name": "spell_sound", "role": "work", "purpose": "prose", "outputs": []},
            {"name": "verify", "role": "report", "purpose": "prose", "outputs": []}
        ],
        "graph": graph(),
    });
    let mut h = designing(rig, &draft);
    let agent = saved(&mut h, "sound-designer");
    assert_music_is_held_to_its_brief(&agent.graph);
    // What its music stage makes is a need, so its model is checked and a
    // missing one offered.
    assert!(
        agent
            .needs
            .iter()
            .any(|need| need.mime == "audio/*" && need.direction == Direction::Write),
        "{:?}",
        agent.needs
    );
    h.stop();
}
