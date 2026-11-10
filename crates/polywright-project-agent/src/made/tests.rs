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

#[test]
fn a_stage_routed_to_the_made_region_runs_at_most_two_paid_generations() {
    // Live setup 2026-11-10: a media stage Leviath didn't recognise the
    // answer of ran ten iterations of about 17,500 tokens each.
    let lyria = json!({"models": [{"model": "lyria-3-clip-preview"}]});
    let veo = json!({"models": [{"model": "veo-3"}]});
    let mut graph = json!({"stages": [
        // Routed now, with no cap and with a larger one.
        {"name": "music", "model": lyria},
        {"name": "sting", "model": lyria, "max_iterations": 10},
        // A smaller cap is kept.
        {"name": "film", "model": veo, "max_iterations": 1},
        // Already routed to the made region by its design: capped too.
        {"name": "trailer", "model": veo, "output_routing": {"video/*": MADE_REGION}},
        // Routed elsewhere, or a text stage: left as they are.
        {"name": "clips", "model": veo, "output_routing": {"video/*": "clips"},
         "max_iterations": 9},
        {"name": "brief", "model": {"models": [{"model": "muse-spark-1.3"}]},
         "max_iterations": 12},
    ]});
    let wanted = ["audio/*", "video/*"].map(String::from);
    route(&mut graph, &models(), &wanted);
    let cap = |at: usize| graph["stages"][at].get("max_iterations").cloned();
    assert_eq!(cap(0), Some(json!(MEDIA_ITERATIONS)));
    assert_eq!(cap(1), Some(json!(2)));
    assert_eq!(cap(2), Some(json!(1)));
    assert_eq!(cap(3), Some(json!(2)));
    assert_eq!(cap(4), Some(json!(9)));
    assert_eq!(cap(5), Some(json!(12)));
}

#[test]
fn a_sound_s_or_clip_s_length_is_sent_to_the_stage_that_makes_it_in_whole_seconds() {
    let mut graph = json!({"stages": [
        // Its own settings stay; a baked-in length gives way to the spec's.
        {"name": "music", "tools": [], "output_routing": {"audio/*": MADE_REGION},
         "model": {"models": [{"model": "lyria-3-clip-preview"}],
                   "params": {"extra": {"duration": 4, "voice": "verse"}}}},
        {"name": "film", "mode": "output", "tools": ["submit_output"],
         "model": {"models": [{"model": "veo-3"}]},
         "output_routing": {"video/*": "clips"}},
        {"name": "draw", "tools": [], "output_routing": {"image/*": MADE_REGION},
         "model": {"models": [{"model": "brush-1"}]}},
        {"name": "brief", "tools": ["context_write"],
         "model": {"models": [{"model": "muse-spark-1.3"}]}},
    ]});
    let registry = MimeRegistry::builtin();
    let takes = |model: &str| model != "brush-1";
    assert_eq!(
        set_length(&mut graph, &registry, 60.4, &takes),
        ["music", "film"]
    );
    assert_eq!(
        graph["stages"][0]["model"]["params"]["extra"],
        json!({"duration": 61.0, "voice": "verse"})
    );
    assert_eq!(
        graph["stages"][1]["model"]["params"]["extra"][DURATION],
        json!(61.0)
    );
    assert_eq!(graph["stages"][2]["model"]["params"], Value::Null);
    assert_eq!(graph["stages"][3]["model"]["params"], Value::Null);
    // Never under a second: a provider refuses nothing, which is its own
    // default length.
    assert_eq!(
        set_length(&mut graph, &registry, 0.3, &takes),
        ["music", "film"]
    );
    assert_eq!(
        graph["stages"][1]["model"]["params"]["extra"][DURATION],
        json!(1.0)
    );
    // A stage whose first model isn't known to take it is sent none, and
    // one that names no model is sent none.
    let mut graph = json!({"stages": [
        {"name": "music", "tools": [], "output_routing": {"audio/*": MADE_REGION},
         "model": {"models": [{"model": "lyria-3-clip-preview"}]}},
        {"name": "film", "tools": [], "output_routing": {"video/*": MADE_REGION}},
    ]});
    let nothing = |_: &str| false;
    assert_eq!(
        set_length(&mut graph, &registry, 60.0, &nothing),
        Vec::<String>::new()
    );
    let anything = |_: &str| true;
    assert_eq!(
        set_length(&mut graph, &registry, 60.0, &anything),
        ["music"]
    );
}

#[test]
fn the_length_a_task_makes_is_its_target_s_spec_s_seconds() {
    use crate::tests::support::Rig;
    use polywright_context::testing::Seed;
    use polywright_core::item::ItemRecord;
    let rig = Rig::new(Vec::new());
    let kinds: Vec<polywright_core::kind::KindDef> = [
        "id = \"sound\"\nname = \"Sound\"\n[[parts]]\nname = \"audio\"\naccepts = [\"audio/*\"]\n\
         contract = \"audio@1\"\nspec = { seconds = 60, loop = true }\n",
        "id = \"clip\"\nname = \"Clip\"\n[[parts]]\nname = \"cover\"\naccepts = [\"image/*\"]\n\
         contract = \"image@1\"\nspec = { width = 64, height = 64 }\n[[parts]]\nname = \"film\"\n\
         accepts = [\"video/*\"]\ncontract = \"video@1\"\n\
         spec = { width = 640, height = 360, seconds = 4 }\n",
        "id = \"jingle\"\nname = \"Jingle\"\n[[parts]]\nname = \"audio\"\naccepts = [\"audio/*\"]\n\
         contract = \"audio@1\"\n",
    ]
    .iter()
    .map(|text| toml::from_str(text).unwrap())
    .collect();
    for def in &kinds {
        rig.store.inner.save_kind(def).unwrap();
    }
    // A clip whose own fields say how long it runs.
    let mut reel = ItemRecord::new(kind("clip"), polywright_core::ItemId("reel".into()));
    reel.fields.insert("seconds".to_string(), json!(8));
    rig.store.inner.save_item(&reel).unwrap();
    let unit = rig.unit();
    let length = |target: Option<&str>, slot: Option<&str>| unit.service.spec_length(target, slot);
    // The kind's seconds for an item not saved yet; the item's own when
    // it says; the timed part found past a still one when no slot is named.
    assert_eq!(length(Some("sound/theme"), Some("audio")), Some(60.0));
    assert_eq!(length(Some("clip/reel"), None), Some(8.0));
    assert_eq!(length(Some("clip/reel"), Some("film")), Some(8.0));
    // No length: a slot that holds no sound or clip, a spec with no
    // seconds, a kind there isn't, a key that isn't one, no target.
    assert_eq!(length(Some("clip/reel"), Some("cover")), None);
    assert_eq!(length(Some("jingle/hit"), None), None);
    assert_eq!(length(Some("ghost/x"), None), None);
    assert_eq!(length(Some("reel"), None), None);
    assert_eq!(length(None, None), None);
    // An item whose own field breaks the spec says none either.
    let mut odd = ItemRecord::new(kind("sound"), polywright_core::ItemId("odd".into()));
    odd.fields.insert("seconds".to_string(), json!("long"));
    unit.rig.store.inner.save_item(&odd).unwrap();
    assert_eq!(length(Some("sound/odd"), None), None);
    // A dispatch sends it to the stage that makes the sound, and nothing
    // to one whose target says none.
    let mut graph = json!({"stages": [
        {"name": "music", "tools": [], "output_routing": {"audio/*": MADE_REGION},
         "model": {"models": [{"model": "lyria-3-clip-preview"}]}}]});
    let args = |target: &str| {
        let mut args = crate::setup_flow::setup_args("composer", "Theme", "A theme.".to_string());
        args.target = Some(target.to_string());
        args
    };
    unit.service.send_length(&args("jingle/hit"), &mut graph);
    assert_eq!(graph["stages"][0]["model"]["params"], Value::Null);
    // A model the catalog lists no duration for is sent none, whatever the
    // spec says.
    unit.rig
        .backend
        .take_parameters(&[("lyria-3-clip-preview", &["seed"])]);
    unit.service.send_length(&args("sound/theme"), &mut graph);
    assert_eq!(graph["stages"][0]["model"]["params"], Value::Null);
    unit.rig
        .backend
        .take_parameters(&[("lyria-3-clip-preview", &["seed", "duration"])]);
    unit.service.send_length(&args("sound/theme"), &mut graph);
    assert_eq!(
        graph["stages"][0]["model"]["params"]["extra"][DURATION],
        json!(60.0)
    );
    // A catalog that can't be read lists none: nothing is sent.
    unit.rig
        .backend
        .take_parameters(&[("lyria-3-clip-preview", &["duration"])]);
    unit.rig.backend.fail.set("model_parameters");
    let mut silent = json!({"stages": [
        {"name": "music", "tools": [], "output_routing": {"audio/*": MADE_REGION},
         "model": {"models": [{"model": "lyria-3-clip-preview"}]}}]});
    unit.service.send_length(&args("sound/theme"), &mut silent);
    assert_eq!(silent["stages"][0]["model"]["params"], Value::Null);
    // Kinds that can't be read say nothing either.
    unit.rig.store.fail.set("load_kinds");
    assert_eq!(length(Some("sound/theme"), Some("audio")), None);
}
