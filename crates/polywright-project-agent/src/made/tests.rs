//! Routing what a stage's model makes to where PolyWright reads it back.

use super::*;
use crate::tests::kinds::{brush, kind, muse, story_kinds};

fn maker(id: &str, outputs: &[&str]) -> ModelInfo {
    ModelInfo {
        model: id.to_string(),
        output_types: outputs.iter().map(|output| output.to_string()).collect(),
        supports_tools: false,
        ..muse()
    }
}

fn models() -> Vec<ModelInfo> {
    vec![
        muse(),
        brush(),
        maker("lyria-3-clip-preview", &["text/*", "audio/*"]),
        maker("veo-3", &["video/*"]),
    ]
}

/// The Sprite Artist's graph as its creator designed it, trimmed: a brief,
/// three picture stages that route nothing, and a report.
fn sprite_artist() -> Value {
    let spark = json!({"models": [{"model": "muse-spark-1.3"}]});
    let image = json!({"models": [{"provider": "acme", "model": "brush-1"}]});
    json!({
        "layout": {"regions": [{"name": "brief", "kind": "pinned", "budget": "4%"}]},
        "stages": [
            {"name": "brief", "tools": ["read_file", "context_write"], "model": spark},
            {"name": "make_sprite", "tools": [], "model": image},
            {"name": "make_icon", "model": image},
            {"name": "assemble_report", "mode": "output", "tools": ["submit_output"],
             "model": spark},
        ]
    })
}

#[test]
fn each_stage_whose_model_makes_the_agent_s_media_routes_it_to_the_made_region() {
    let mut graph = sprite_artist();
    let routed = route(&mut graph, &models(), &["image/*".to_string()]);
    assert_eq!(routed, ["make_sprite", "make_icon"]);
    for at in [1, 2] {
        assert_eq!(
            graph["stages"][at]["output_routing"],
            json!({"image/*": MADE_REGION})
        );
    }
    for at in [0, 3] {
        assert_eq!(graph["stages"][at].get("output_routing"), None);
    }
    let regions = graph["layout"]["regions"].as_array().unwrap();
    assert_eq!(
        regions[1],
        json!({
            "name": MADE_REGION,
            "kind": "pinned",
            "budget": MADE_BUDGET,
            "volatility": "grows",
            "accepts": ["image/*"],
            "description": "What this agent's media stages made, for PolyWright to land.",
        })
    );
    // Routed once, it is left as it is.
    let before = graph.clone();
    assert_eq!(
        route(&mut graph, &models(), &["image/*".to_string()]),
        Vec::<String>::new()
    );
    assert_eq!(graph, before);
    assert_eq!(
        makes(&graph, &MimeRegistry::builtin()),
        ["image/*".to_string()]
    );
}

#[test]
fn only_what_the_agent_keeps_and_a_known_model_makes_is_routed() {
    let mut graph = sprite_artist();
    // A sound agent keeps no pictures.
    assert_eq!(
        route(&mut graph, &models(), &["audio/*".to_string()]),
        Vec::<String>::new()
    );
    // A model nobody knows makes nothing PolyWright can tell.
    let mut graph = json!({"layout": {}, "stages": [
        {"name": "draw", "layout": {},
         "model": {"models": [{"model": "mystery-1"}, {"model": "brush-1"}]}},
        {"name": "bare"},
    ]});
    assert_eq!(
        route(&mut graph, &models(), &["image/*".to_string()]),
        ["draw"]
    );
    assert_eq!(graph["layout"], json!({}), "no regions to add it to");
    assert_eq!(graph["stages"][0]["layout"], json!({}));
    assert_eq!(route(&mut json!({}), &models(), &[]), Vec::<String>::new());
}

#[test]
fn a_making_output_stage_declares_what_it_makes_and_its_own_layout_takes_it() {
    let mut graph = json!({
        "layout": {"regions": [{"name": MADE_REGION, "accepts": ["image/*"]}]},
        "stages": [
            {"name": "score", "mode": "output", "tools": ["submit_output"],
             "model": {"models": [{"model": "lyria-3-clip-preview"}]},
             "layout": {"regions": [{"name": "task"}]}},
            {"name": "film", "mode": "output",
             "model": {"models": [{"model": "veo-3"}]},
             "output": {"artifacts": [{"name": "clip", "mime_type": "video/*"}]}},
            {"name": "notes", "model": {"models": [{"model": "lyria-3-clip-preview"}]},
             "output_routing": {"audio/*": "clips"}},
        ]
    });
    let wanted = ["audio/*".to_string(), "video/*".to_string()];
    assert_eq!(route(&mut graph, &models(), &wanted), ["score", "film"]);
    assert_eq!(
        graph["stages"][0]["output"]["artifacts"],
        json!([{
            "name": "audio",
            "mime_type": "audio/*",
            "required": true,
            "description": "The audio this stage makes.",
        }])
    );
    assert_eq!(
        graph["stages"][0]["layout"]["regions"][1]["accepts"],
        json!(["audio/*"])
    );
    assert_eq!(
        graph["stages"][1]["output"]["artifacts"],
        json!([{"name": "clip", "mime_type": "video/*"}]),
        "what it declared stands"
    );
    // The graph's region takes everything routed to it.
    assert_eq!(
        graph["layout"]["regions"][0]["accepts"],
        json!(["image/*", "audio/*", "video/*"])
    );
}

#[test]
fn the_families_an_agent_keeps_come_from_its_produced_slots() {
    let catalog = KindCatalog::with_project(story_kinds()).0;
    let produces = [
        KindRef {
            kind: kind("shot"),
            slot: Some("frame".to_string()),
        },
        KindRef {
            kind: kind("character"),
            slot: None,
        },
    ];
    assert_eq!(
        wanted(&produces, &catalog, &MimeRegistry::builtin()),
        ["image/*".to_string()]
    );
    assert_eq!(family("audio/mpeg"), "audio/*");
}

#[test]
fn a_stage_whose_model_makes_the_media_names_no_tool_but_submit_output() {
    let mut graph = json!({"stages": [
        // Lyria, told it may read context: it answers with text, never audio.
        {"name": "music", "tools": ["context_read"], "allow_blocking_tools": false,
         "tool_routing": {"default_region": "conversation", "tool_regions": {"context_read": "conversation"}},
         "model": {"models": [{"model": "lyria-3-clip-preview"}]}},
        // Already routing what it makes, and an output stage.
        {"name": "film", "mode": "output", "tools": ["submit_output", "read_file"],
         "tool_routing": {"default_region": "conversation"},
         "model": {"models": [{"model": "veo-3"}]},
         "output_routing": {"video/*": "clips"}},
        // Nothing to drop.
        {"name": "draw", "tools": [], "model": {"models": [{"model": "brush-1"}]}},
        {"name": "plain", "model": {"models": [{"model": "brush-1"}]}},
        // A text model keeps its tools.
        {"name": "brief", "tools": ["context_write"],
         "model": {"models": [{"model": "muse-spark-1.3"}]}},
    ]});
    let wanted = ["audio/*", "video/*", "image/*"].map(String::from);
    assert_eq!(
        route(&mut graph, &models(), &wanted),
        ["music", "draw", "plain"]
    );
    let music = &graph["stages"][0];
    assert_eq!(music["tools"], json!([]));
    assert_eq!(music.get("tool_routing"), None);
    assert_eq!(music.get("allow_blocking_tools"), None);
    assert_eq!(music["output_routing"], json!({"audio/*": MADE_REGION}));
    let film = &graph["stages"][1];
    assert_eq!(film["tools"], json!(["submit_output"]));
    assert_eq!(film.get("tool_routing"), None);
    assert_eq!(film["output_routing"], json!({"video/*": "clips"}));
    assert_eq!(graph["stages"][2]["tools"], json!([]));
    assert_eq!(graph["stages"][3].get("tools"), None);
    assert_eq!(graph["stages"][4]["tools"], json!(["context_write"]));
}
