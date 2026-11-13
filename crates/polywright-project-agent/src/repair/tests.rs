//! The repairs, on the designs that failed in a real game project: the
//! sprite artist's draft (regions written flat) and the gameplay builder,
//! which consumes sprites and spells but had no region for their pictures.

use polywright_core::kind::{KindDef, KindId};
use polywright_core::specialist::{ProjectSpecialist, Purpose, StageDecl, StageRole};
use polywright_core::task::MADE_REGION;

use super::*;

const SPRITE_ARTIST: &str =
    include_str!("../../tests/fixtures/magic-game/sprite-artist-draft.json");
const GAMEPLAY_BUILDER: &str =
    include_str!("../../tests/fixtures/magic-game/gameplay-builder.toml");
const KINDS: [&str; 3] = [
    include_str!("../../tests/fixtures/magic-game/level.toml"),
    include_str!("../../tests/fixtures/magic-game/spell.toml"),
    include_str!("../../tests/fixtures/magic-game/sprite.toml"),
];

/// The game's kinds as their files define them: levels (JSON maps),
/// spells (effect pictures) and sprites (frames).
pub(crate) fn game_kind_defs() -> Vec<KindDef> {
    KINDS
        .iter()
        .map(|text| toml::from_str(text).expect("a kind"))
        .collect()
}

/// The game's kinds, as a catalog.
pub(crate) fn game_kinds() -> KindCatalog {
    KindCatalog::with_project(game_kind_defs()).0
}

/// The sprite artist's draft, as the agent creator answered.
pub(crate) fn sprite_artist() -> Value {
    serde_json::from_str(SPRITE_ARTIST).expect("the draft is JSON")
}

/// The gameplay builder, as it was saved.
pub(crate) fn gameplay_builder() -> ProjectSpecialist {
    toml::from_str(GAMEPLAY_BUILDER).expect("the agent reads")
}

fn kind(id: &str) -> KindRef {
    KindRef {
        kind: KindId::new(id).unwrap(),
        slot: None,
    }
}

fn need(stage: &str, reads: &[&str], writes: &[&str], tools: bool) -> StageNeed {
    StageNeed {
        purpose: None,
        stage: stage.to_string(),
        reads: reads.iter().map(|s| s.to_string()).collect(),
        writes: writes.iter().map(|s| s.to_string()).collect(),
        tools,
        clarity: Default::default(),
    }
}

fn region<'a>(graph: &'a Value, name: &str) -> &'a Value {
    graph["layout"]["regions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|region| region["name"] == name)
        .unwrap_or_else(|| unreachable!("no region {name}"))
}

#[test]
fn unknown_kind_fields_are_renamed_or_dropped_before_leviath_sees_them() {
    let mut graph = json!({
        "layout": {"regions": [
            {"name": "a", "kind": {"kind": "sliding_window", "max": 40}},
            {"name": "b", "kind": {"kind": "sliding_window", "max_items": 5, "junk": true}},
            {"name": "c", "kind": {"kind": "sliding_window", "limit": 7, "max": 9}},
            {"name": "d", "kind": "pinned"},
            {"name": "e", "kind": {"kind": "sliding_window"}},
            {"name": "f"}
        ]},
        "stages": [
            {"name": "s", "layout": {"regions": [{"name": "g", "kind": {"kind": "keyed", "max": 3}}]}},
            {"name": "t"}
        ]
    });
    let notes = kind_fields(&mut graph);
    assert_eq!(
        region(&graph, "a")["kind"],
        json!({"kind": "sliding_window", "max_items": 40})
    );
    assert_eq!(
        region(&graph, "b")["kind"],
        json!({"kind": "sliding_window", "max_items": 5})
    );
    assert_eq!(
        region(&graph, "c")["kind"],
        json!({"kind": "sliding_window", "max_items": 7})
    );
    assert_eq!(
        graph["stages"][0]["layout"]["regions"][0]["kind"],
        json!({"kind": "keyed", "max_entries": 3})
    );
    let note = |name: &str, text: &str| (name.to_string(), text.to_string());
    let renamed = |from: &str, to: &str| {
        format!("Renamed the kind's `{from}` to `{to}`, the field Leviath reads.")
    };
    assert_eq!(
        notes,
        vec![
            note("a", &renamed("max", "max_items")),
            note("b", "Dropped the kind's unknown field `junk`."),
            note("c", &renamed("limit", "max_items")),
            note("c", "Dropped the kind's unknown field `max`."),
            note(
                "e",
                "Gave the window `max_items` = 40, which it needs and lacked."
            ),
            note("g", &renamed("max", "max_entries")),
        ]
    );
    // Nothing to fix, nothing said; what is not a graph is left alone.
    assert!(kind_fields(&mut graph).is_empty());
    assert!(kind_fields(&mut Value::Null).is_empty());
    // A field of the wrong type is not this repair's to make.
    let mut typed = json!({"layout": {"regions": [
        {"name": "w", "kind": {"kind": "sliding_window", "max_items": "many"}}
    ]}});
    assert!(kind_fields(&mut typed).is_empty());
    assert_eq!(region(&typed, "w")["kind"]["max_items"], "many");
}

#[test]
fn flat_region_kinds_fold_into_the_table_leviath_reads() {
    let mut graph = sprite_artist()["graph"].clone();
    region_shapes(&mut graph);
    assert_eq!(
        region(&graph, "files_history")["kind"],
        json!({"kind": "compact_history", "source": "files"})
    );
    assert_eq!(region(&graph, "files_history").get("source"), None);
    assert_eq!(
        region(&graph, "conversation")["kind"],
        json!({"kind": "sliding_window", "max_items": 40, "eviction": {"bulk": 20}})
    );
    // A region already in shape, and one with no kind word, are left alone.
    assert_eq!(region(&graph, "files")["kind"], "compacting");
    assert_eq!(region(&graph, "files")["compact_at"], 0.8);
    let mut odd = json!({
        "layout": {"regions": [{"name": "x", "kind": {"kind": "keyed"}, "extra": 1}, "loose"]},
        "stages": [
            {"name": "s", "layout": {"regions": [{"name": "y", "kind": "sliding_window", "max_items": 3}]}},
            {"name": "t"}
        ]
    });
    region_shapes(&mut odd);
    assert_eq!(odd["layout"]["regions"][0]["extra"], 1);
    assert_eq!(
        odd["stages"][0]["layout"]["regions"][0]["kind"],
        json!({"kind": "sliding_window", "max_items": 3})
    );
    let mut nothing = Value::Null;
    region_shapes(&mut nothing);
    assert_eq!(nothing, Value::Null);
    // A bulk written straight in a kind table (Leviath: "unknown field
    // `bulk`") moves under its eviction, beside what is there already.
    let mut tables = json!({"layout": {"regions": [
        {"name": "a", "kind": {"kind": "sliding_window", "max_items": 20, "bulk": 5}},
        {"name": "b", "kind": {"kind": "sliding_window", "bulk": 5, "eviction": {"bulk": 9}}},
        {"name": "c", "kind": {"kind": "sliding_window", "bulk": 5, "eviction": "odd"}},
    ]}});
    region_shapes(&mut tables);
    assert_eq!(
        region(&tables, "a")["kind"],
        json!({"kind": "sliding_window", "max_items": 20, "eviction": {"bulk": 5}})
    );
    assert_eq!(
        region(&tables, "b")["kind"],
        json!({"kind": "sliding_window", "eviction": {"bulk": 9}})
    );
    assert_eq!(
        region(&tables, "c")["kind"],
        json!({"kind": "sliding_window", "eviction": {"bulk": 5}})
    );
}

#[test]
fn a_consumed_kind_s_pictures_get_a_region_named_after_it() {
    let registry = MimeRegistry::builtin();
    let kinds = game_kinds();
    let mut graph = gameplay_builder().graph;
    let consumed = [kind("spell"), kind("sprite"), kind("level")];
    let done = kind_regions(&mut graph, &consumed, &kinds, &registry);
    let added = |name: &str| {
        (
            name.to_string(),
            format!(
                "PolyWright added it for the {name} items a task works on: their image/* files \
                 land here, pinned so the agent sees them whole."
            ),
        )
    };
    assert_eq!(done, [added("spell"), added("sprite")]);
    for name in ["spell", "sprite"] {
        assert_eq!(
            region(&graph, name),
            &json!({"name": name, "kind": "pinned", "budget": KIND_REGION_BUDGET,
                    "volatility": "stable", "accepts": ["image/*"]})
        );
    }
    // Levels are JSON, which every model reads: no region for them.
    assert!(
        graph["layout"]["regions"]
            .as_array()
            .unwrap()
            .iter()
            .all(|region| region["name"] != "level")
    );
    // A region of the kind's name that takes nothing gets the types; one
    // that takes some keeps them; a graph with no layout gets nothing.
    let mut named = json!({"layout": {"regions": [{"name": "sprite", "kind": "pinned"}]}});
    let done = kind_regions(&mut named, &[kind("sprite")], &kinds, &registry);
    assert_eq!(
        done,
        [(
            "sprite".to_string(),
            "PolyWright made it take image/*: the files of the sprite items a task works on \
             land here."
                .to_string()
        )]
    );
    assert_eq!(named["layout"]["regions"][0]["accepts"], json!(["image/*"]));
    assert!(kind_regions(&mut named, &[kind("sprite")], &kinds, &registry).is_empty());
    let mut bare = json!({"stages": []});
    assert!(kind_regions(&mut bare, &[kind("sprite")], &kinds, &registry).is_empty());
    assert_eq!(bare, json!({"stages": []}));
    // A kind this catalog doesn't have takes nothing.
    assert_eq!(
        media_types(&kind("ghost"), &kinds, &registry),
        Vec::<String>::new()
    );
}

#[test]
fn each_stage_needs_what_it_sees_and_what_it_makes() {
    let registry = MimeRegistry::builtin();
    let mut graph = sprite_artist()["graph"].clone();
    region_shapes(&mut graph);
    assert_eq!(
        stage_needs(&graph, &registry),
        [
            need("plan", &["image/*"], &[], true),
            need("render", &["image/*"], &["image/*"], true),
        ]
    );
    // The gameplay builder reads the pictures it consumes once they have a
    // region; before that its stages see nothing but text.
    let builder = gameplay_builder();
    let before = stage_needs(&builder.graph, &registry);
    assert!(before.iter().all(StageNeed::text_only), "{before:?}");
    let mut graph = builder.graph.clone();
    kind_regions(&mut graph, &builder.consumes, &game_kinds(), &registry);
    assert_eq!(
        stage_needs(&graph, &registry),
        [
            need("implement", &["image/*"], &[], true),
            need("verify", &["image/*"], &[], true),
            need("report", &["image/*"], &[], true),
        ]
    );
    // A stage's own layout counts instead of the graph's, and a stage with
    // no name or no tools needs nothing it doesn't see.
    let own = json!({
        "layout": {"regions": [{"name": "a", "accepts": ["audio/*"]}]},
        "stages": [
            {"name": "own", "layout": {"regions": [{"name": "b", "accepts": ["video/*", "text/*"]}]}},
            {"output": {"artifacts": [{"mime_type": "model/*"}, {"mime_type": "text/markdown"}, {}]},
             "output_routing": {"text/*": "a"}}
        ]
    });
    assert_eq!(
        stage_needs(&own, &registry),
        [
            need("own", &["video/*"], &[], false),
            need("", &["audio/*"], &["model/*"], false),
        ]
    );
    // A generated-media region is a write target, not something the model
    // must also be able to read.
    let media_output = json!({
        "layout": {"regions": [{"name": "clip", "accepts": ["audio/*"]}]},
        "stages": [{"name": "render", "output_routing": {"audio/*": "clip"}}]
    });
    assert_eq!(
        stage_needs(&media_output, &registry),
        [need("render", &[], &["audio/*"], false)]
    );
    assert!(stage_needs(&Value::Null, &registry).is_empty());
}

#[test]
fn stages_get_media_needs_from_their_visible_regions() {
    let registry = MimeRegistry::builtin();
    let graph = json!({
        "layout": {"regions": [{"name": "mesh", "accepts": ["model/stl"]}]},
        "stages": [
            {"name": "inspect", "tools": ["read_file"], "layout": {"regions": [{"name": "mesh", "accepts": ["model/*"]}]}},
            {"name": "quiet", "layout": {"regions": []}},
            {"name": "report", "mode": "output", "tools": ["submit_output"], "layout": {"regions": []}},
            {"name": "plan", "tools": ["context_write"], "layout": {"regions": [{"name": "anything", "accepts": ["*/*"]}]}},
            {"name": "blind", "layout": {"regions": [{"accepts": ["model/*"]}]}}
        ]
    });
    let declared = [
        ContentNeed {
            purpose: None,
            mime: "model/gltf-binary".to_string(),
            direction: Direction::Read,
            why: "it reads the meshes".to_string(),
        },
        // Text the registry knows (an .obj is lines of text) needs no model.
        ContentNeed {
            purpose: None,
            mime: "model/obj".to_string(),
            direction: Direction::Read,
            why: "it reads the meshes".to_string(),
        },
        ContentNeed {
            purpose: None,
            mime: "audio/*".to_string(),
            direction: Direction::Write,
            why: "it speaks".to_string(),
        },
        ContentNeed {
            purpose: None,
            mime: "text/plain".to_string(),
            direction: Direction::Read,
            why: "notes".to_string(),
        },
        ContentNeed {
            purpose: None,
            mime: "nonsense".to_string(),
            direction: Direction::Read,
            why: "not a type".to_string(),
        },
    ];
    let needs = stage_needs_with(&graph, &registry, &declared);
    assert_eq!(
        needs,
        [
            need("inspect", &["model/*", "model/gltf-binary"], &[], true),
            need("quiet", &[], &[], false),
            need("report", &[], &[], true),
            // A region that takes anything attaches no reads.
            need("plan", &[], &[], true),
            // A declared need never attaches to a region with no name.
            need("blind", &["model/*"], &[], false),
        ]
    );
    let stages = [needs[0].clone(), needs[0].clone(), needs[2].clone()];
    let all = own_needs(&[], &stages, &[]);
    let mimes: Vec<(&str, Direction)> =
        all.iter().map(|n| (n.mime.as_str(), n.direction)).collect();
    assert_eq!(
        mimes,
        [
            ("model/*", Direction::Read),
            ("model/gltf-binary", Direction::Read)
        ]
    );
}

/// The live setup's Sound Designer: its sound stage's prompt is its brief,
/// and the regions PolyWright added for the spells and levels it consumes
/// take pictures. Its request asked for a model that reads image/* and
/// writes sound effects, which no sound model does.
#[test]
fn a_media_stage_reads_only_the_regions_its_prompt_is_made_of() {
    let registry = MimeRegistry::builtin();
    let pictures = |name: &str| json!({"name": name, "kind": "pinned", "accepts": ["image/*"]});
    let graph = json!({
        "layout": {"regions": [
            {"name": "brief", "kind": "pinned"},
            {"name": "sound", "kind": "pinned", "accepts": ["audio/*"]},
            pictures("spell"),
            pictures("level"),
        ]},
        "stages": [
            {"name": "brief", "tools": ["context_write"]},
            {"name": "generate", "mode": "output", "tools": ["submit_output"],
             "prompt_regions": ["brief"], "hide": ["conversation"],
             "output_routing": {"audio/*": "sound"},
             "output": {"artifacts": [{"name": "audio", "mime_type": "audio/*"}]}},
        ]
    });
    let declared = [ContentNeed {
        purpose: None,
        mime: "image/*".to_string(),
        direction: Direction::Read,
        why: "its spells and levels have pictures".to_string(),
    }];
    let needs = stage_needs_with(&graph, &registry, &declared);
    assert_eq!(
        needs[1],
        need("generate", &[], &["audio/*"], true),
        "a sound stage prompted from its brief reads no pictures"
    );
    // The planning stage is given every region, so it still reads them.
    assert_eq!(needs[0].reads, ["audio/*", "image/*"]);
    // A prompt that names a picture region still reads it.
    let mut drawn = graph.clone();
    drawn["stages"][1]["prompt_regions"] = json!(["brief", "spell"]);
    assert_eq!(stage_needs(&drawn, &registry)[1].reads, ["image/*"]);
}

#[test]
fn a_declared_text_read_never_becomes_a_stage_need() {
    let registry = MimeRegistry::builtin();
    let graph = |accepts: &[&str]| {
        json!({
            "layout": {"regions": [{"name": "files", "accepts": accepts}]},
            "stages": [{"name": "code", "tools": ["read_file"]}]
        })
    };
    let read = |mime: &str| ContentNeed {
        purpose: None,
        mime: mime.to_string(),
        direction: Direction::Read,
        why: "the Game Coder reads it".to_string(),
    };
    let text = ["application/toml", "application/vnd.foo+json"];
    let declared = [read("application/toml"), read("application/vnd.foo+json")];
    let needs = stage_needs_with(&graph(&text), &registry, &declared);
    assert!(needs[0].reads.is_empty(), "{:?}", needs[0].reads);
    let declared = [read("application/toml"), read("audio/wav")];
    let needs = stage_needs_with(
        &graph(&["application/toml", "audio/*"]),
        &registry,
        &declared,
    );
    assert!(needs[0].reads.contains(&"audio/wav".to_string()));
    assert!(!needs[0].reads.contains(&"application/toml".to_string()));
}

#[test]
fn a_media_writer_does_not_make_the_final_tool_stage_a_media_writer() {
    let registry = MimeRegistry::builtin();
    let graph = json!({
        "layout": {"regions": [
            {"name": "brief"},
            {"name": "sound", "accepts": ["audio/*"]}
        ]},
        "stages": [
            {"name": "generate", "output_routing": {"audio/*": "sound"}},
            {"name": "verify", "mode": "output", "require_output": true,
             "allow_complete": true, "tools": ["submit_output"]}
        ]
    });
    let declared = [ContentNeed {
        purpose: Some("sound_effect".to_string()),
        mime: "audio/*".to_string(),
        direction: Direction::Write,
        why: "the agent makes spell sounds".to_string(),
    }];

    let needs = stage_needs_with(&graph, &registry, &declared);
    assert_eq!(needs[0].writes, ["audio/*"]);
    assert_eq!(needs[1].reads, ["audio/*"]);
    assert!(needs[1].writes.is_empty());
    assert!(needs[1].tools);
}

#[test]
fn a_project_agent_gets_a_text_input_of_its_own_once() {
    let mut graph = json!({"layout": {"regions": [{"name": "task"}]}});
    text_input(&mut graph, "media", "Media.", "2%");
    assert_eq!(graph["inputs"][0]["name"], "media");
    assert_eq!(graph["inputs"][0]["binds"], json!([{"region": "media"}]));
    assert_eq!(region(&graph, "media")["kind"], "pinned");
    let once = graph.clone();
    text_input(&mut graph, "media", "Media.", "2%");
    assert_eq!(graph, once);
    let mut more = json!({"inputs": [{"name": "task"}], "layout": {"regions": []}});
    text_input(&mut more, "media", "Media.", "2%");
    assert_eq!(more["inputs"][1]["name"], "media");
    // A region of that name already there, or no layout: nothing changes.
    let mut taken = json!({"layout": {"regions": [{"name": "media"}]}});
    text_input(&mut taken, "media", "Media.", "2%");
    assert_eq!(taken.get("inputs"), None);
    let mut bare = json!({"stages": []});
    text_input(&mut bare, "media", "Media.", "2%");
    assert_eq!(bare, json!({"stages": []}));
}

/// A plan stage into a render stage that makes `audio/*`, the way the Music
/// Maker was saved: every declared input visible to the render stage, and
/// the plan's outcomes edging straight into it.
fn music_graph() -> Value {
    let region = |name: &str| json!({"name": name, "kind": "pinned"});
    json!({
        "layout": {"regions": [
            region("task"), region("brief"), region("items"), region("media"),
            region("panel"), region("maintained"), region("drawing"),
            region("live_view_protocol"),
            {"name": "clip", "kind": "pinned", "accepts": ["audio/*"]},
        ]},
        "edges": [
            {"name": "done", "from": "plan", "to": "render",
             "gate": {"require_regions": ["brief"], "message": "m"}},
            {"name": "failed", "from": "plan", "to": "render", "when": "error"},
            {"name": "stuck", "from": "plan", "to": "render", "when": "dead_end"},
            {"name": "report", "from": "plan", "to": "report", "when": "error"},
        ],
        "stages": [
            {"name": "plan", "tools": ["context_write"]},
            {"name": "render", "mode": "output", "tools": ["submit_output"],
             "hide": ["task"],
             "output_routing": {"audio/*": "clip"}},
            {"name": "report", "mode": "output", "tools": ["submit_output"]},
        ],
    })
}

#[test]
fn a_media_stage_prompts_from_the_brief_and_hides_what_polywright_declares() {
    let registry = MimeRegistry::builtin();
    let mut graph = music_graph();
    assert!(media_stages(&mut graph, &registry));
    let render = &graph["stages"][1];
    assert_eq!(render["prompt_regions"], json!(["brief"]));
    // What it hid already stays; every declared input it sees joins it.
    assert_eq!(
        render["hide"],
        json!([
            "task",
            "items",
            "media",
            "panel",
            "maintained",
            "drawing",
            "live_view_protocol"
        ])
    );
    // The plan stage and the report stage that reports are left alone.
    assert_eq!(graph["stages"][0].get("hide"), None);
    assert_eq!(graph["stages"][2].get("prompt_regions"), None);
    // The outcome edges that skipped the gate are gone; the gated edge and
    // the plan's way to its report stay, and a plan cut off at its limit
    // renders from the seeded brief.
    let names: Vec<&str> = graph["edges"]
        .as_array()
        .unwrap()
        .iter()
        .map(|edge| edge["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["done", "report", "render_on_seed"]);
    assert_eq!(graph["edges"][2]["when"], "max_iterations");
    // A second pass changes nothing.
    assert!(!media_stages(&mut graph, &registry));
}

#[test]
fn an_ungated_edge_into_a_media_stage_is_gated_on_the_brief() {
    let registry = MimeRegistry::builtin();
    let mut graph = music_graph();
    graph["edges"] = json!([
        {"name": "go", "from": "plan", "to": "render"},
        {"name": "again", "from": "render", "to": "render", "when": "error"},
    ]);
    assert!(media_stages(&mut graph, &registry));
    assert_eq!(
        graph["edges"][0]["gate"]["require_regions"],
        json!(["brief"])
    );
    // A stage entering itself is not the planner failing.
    assert_eq!(graph["edges"][1].get("gate"), None);
    // A stage with no brief to wait for is not gated on one, and names no
    // prompt regions.
    let mut unbriefed = music_graph();
    unbriefed["layout"]["regions"]
        .as_array_mut()
        .unwrap()
        .retain(|region| region["name"] != "brief");
    unbriefed["edges"] = json!([{"name": "go", "from": "plan", "to": "render"}]);
    assert!(media_stages(&mut unbriefed, &registry));
    assert_eq!(unbriefed["edges"][0].get("gate"), None);
    assert_eq!(unbriefed["stages"][1].get("prompt_regions"), None);
}

#[test]
fn a_media_stage_keeps_the_prompt_regions_it_names_and_its_own_layout_counts() {
    let registry = MimeRegistry::builtin();
    let mut graph = music_graph();
    graph["stages"][1]["prompt_regions"] = json!(["brief", "clip"]);
    graph["stages"][1]["hide"] = json!(["items", "media", "panel", "maintained", "drawing"]);
    graph["stages"][1]["layout"] = json!({"regions": [{"name": "brief"}, {"name": "items"}]});
    assert!(media_stages(&mut graph, &registry));
    assert_eq!(
        graph["stages"][1]["prompt_regions"],
        json!(["brief", "clip"])
    );
    assert_eq!(
        graph["stages"][1]["hide"],
        json!(["items", "media", "panel", "maintained", "drawing"])
    );
    // Only the regions it sees are hidden: its own layout has no
    // live_view_protocol, so none is added.
    assert!(!media_stages(&mut graph, &registry));
}

#[test]
fn a_graph_that_makes_no_media_or_has_no_edges_is_left_alone() {
    let registry = MimeRegistry::builtin();
    let mut text = json!({"layout": {"regions": [{"name": "brief"}]}, "stages": [{"name": "a"}]});
    let before = text.clone();
    assert!(!media_stages(&mut text, &registry));
    assert_eq!(text, before);
    let mut bare = music_graph();
    bare.as_object_mut().unwrap().remove("edges");
    assert!(media_stages(&mut bare, &registry));
    assert_eq!(bare.get("edges"), None);
    let mut nothing = Value::Null;
    assert!(!media_stages(&mut nothing, &registry));
}

fn track_kinds() -> KindCatalog {
    let track = r#"
id = "track"
name = "Track"
description = "Sounds for levels."
[[parts]]
name = "clip"
accepts = ["audio/*"]
purpose = "music"
[[parts]]
name = "notes"
accepts = ["text/markdown"]
purpose = "ignored"
[[parts]]
name = "voice"
accepts = ["audio/*"]
description = "A spoken line."
"#;
    KindCatalog::with_project(vec![toml::from_str(track).unwrap()]).0
}

#[test]
fn the_slots_of_the_kinds_an_agent_makes_say_what_the_media_is_for() {
    let registry = MimeRegistry::builtin();
    let found = slot_purposes(&[kind("track")], &track_kinds(), &registry);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].mime, "audio/*");
    assert_eq!(found[0].direction, Direction::Write);
    assert_eq!(found[0].purpose.as_deref(), Some("music"));
    assert_eq!(found[0].why, "it makes a track's clip");
    assert!(slot_purposes(&[kind("nope")], &track_kinds(), &registry).is_empty());
}

/// A declaration of stage `name` for `purpose`, making `outputs`.
fn decl(name: &str, role: StageRole, purpose: Purpose, outputs: &[&str]) -> StageDecl {
    StageDecl {
        name: name.to_string(),
        role,
        purpose,
        outputs: outputs.iter().map(|mime| mime.to_string()).collect(),
        kind: None,
    }
}

#[test]
fn each_stage_takes_the_purpose_its_declaration_says_never_its_words() {
    // Live run 8's "Score composer" said no music word, and was routed by
    // type alone; its declaration says music.
    let mut stages = [
        need("plan", &[], &[], false),
        need("score", &[], &["audio/*"], false),
        need("other", &[], &["audio/*"], false),
    ];
    let declared = [
        decl("plan", StageRole::Plan, Purpose::Prose, &[]),
        decl("score", StageRole::Make, Purpose::Music, &["audio/*"]),
    ];
    declared_purposes(&mut stages, &declared);
    let purposes: Vec<Option<&str>> = stages
        .iter()
        .map(|stage| stage.purpose.as_deref())
        .collect();
    assert_eq!(purposes, [Some("prose"), Some("music"), None]);
}

#[test]
fn a_design_s_declarations_must_agree_with_its_graph() {
    let graph = json!({"stages": [
        {"name": "plan"},
        {"name": "draw"},
        {"name": "check"},
        {"name": "deliver", "mode": "output", "output": {"artifacts": [{"name": "art"}]}},
    ]});
    let needs = [
        need("plan", &[], &[], false),
        need("draw", &[], &["image/*"], false),
        need("check", &["image/*"], &[], false),
        need("deliver", &[], &[], false),
    ];
    let produces = [kind("character")];
    let mut declared = vec![
        decl("plan", StageRole::Plan, Purpose::Prose, &[]),
        StageDecl {
            kind: Some(kind("tileset")),
            ..decl("draw", StageRole::Make, Purpose::Sprite, &["image/*"])
        },
        decl("check", StageRole::Check, Purpose::Prose, &[]),
        decl("check", StageRole::Check, Purpose::Prose, &[]),
        decl("ghost", StageRole::Work, Purpose::Code, &[]),
    ];
    assert_eq!(
        stage_problems(&needs, &declared, &graph, &produces),
        [
            "Stage 'check' is declared more than once in `stages`.",
            "Stage 'deliver' has no entry in `stages`: declare its role, purpose and outputs.",
            "Stage 'draw' makes the kind tileset, which the specialist doesn't produce: name one \
             of `produces`.",
            "`stages` declares 'ghost', which the graph has no stage called.",
            "Stage 'check' checks the work, but no report stage ends the run to hand its verdict \
             back: end the run in an output stage that reports.",
        ]
    );
    // Declared whole and true, with a report stage ending the run, it is
    // clean; a declaration that says other than its stage makes is not.
    let mut ended = graph.clone();
    ended["stages"][3]["output"] = json!({"format": "markdown"});
    declared.truncate(3);
    declared[1].kind = Some(kind("character"));
    declared.push(decl("deliver", StageRole::Report, Purpose::Prose, &[]));
    assert!(stage_problems(&needs, &declared, &ended, &produces).is_empty());
    declared[1].outputs.clear();
    let said = stage_problems(&needs, &declared, &ended, &produces);
    assert!(
        said[0].starts_with("Stage 'draw' declares outputs none"),
        "{said:?}"
    );
    assert!(stage_problems(&[], &[], &json!({}), &[]).is_empty());
}

#[test]
fn the_declarations_follow_what_the_wiring_repairs_dropped_and_added() {
    let before = ["plan".to_string(), "spare".to_string()];
    let graph = json!({"stages": [{"name": "plan"}, {"name": "report"}]});
    let mut stages = vec![
        decl("plan", StageRole::Plan, Purpose::Prose, &[]),
        decl("spare", StageRole::Check, Purpose::Prose, &[]),
        decl("ghost", StageRole::Work, Purpose::Code, &[]),
    ];
    follow_wiring(&before, &graph, &mut stages);
    let names: Vec<&str> = stages.iter().map(|decl| decl.name.as_str()).collect();
    // The dropped stage's goes; one for a stage that never was stays, to be
    // refused; the added report is declared.
    assert_eq!(names, ["plan", "ghost", "report"]);
    assert_eq!(
        stages[2],
        decl("report", StageRole::Report, Purpose::Prose, &[])
    );
    assert_eq!(stage_names(&json!({})), Vec::<String>::new());
}

#[test]
fn an_old_agent_s_purposes_come_from_its_needs_and_its_kinds_never_its_words() {
    let registry = MimeRegistry::builtin();
    let mut graph = music_graph();
    media_stages(&mut graph, &registry);
    let mut agent = gameplay_builder();
    agent.name = "Music Maker".to_string();
    agent.description = "Makes things".to_string();
    agent.needs.clear();
    agent.consumes.clear();
    agent.produces = Vec::new();
    let kinds = track_kinds();
    let purposes = |agent: &ProjectSpecialist| -> Vec<Option<String>> {
        stage_needs_for(agent, &graph, &kinds, &registry)
            .into_iter()
            .map(|stage| stage.purpose)
            .collect()
    };
    // Its name says music, which is no purpose.
    assert_eq!(purposes(&agent), [None, None, None]);
    // The kinds it makes say so in a slot's own purpose; a slot's words
    // say nothing.
    agent.produces = vec![KindRef {
        kind: KindId::new("track").unwrap(),
        slot: Some("voice".to_string()),
    }];
    assert_eq!(purposes(&agent), [None, None, None]);
    agent.produces = vec![kind("track")];
    assert_eq!(purposes(&agent), [None, Some("music".to_string()), None]);
    // A need the agent names itself wins.
    agent.needs = vec![ContentNeed {
        mime: "audio/*".to_string(),
        direction: Direction::Write,
        why: String::new(),
        purpose: Some("sound_effect".to_string()),
    }];
    assert_eq!(
        purposes(&agent),
        [None, Some("sound_effect".to_string()), None]
    );
    // A declared agent takes its declarations.
    agent.stages = vec![decl(
        "render",
        StageRole::Make,
        Purpose::Music,
        &["audio/*"],
    )];
    assert_eq!(purposes(&agent), [None, Some("music".to_string()), None]);
}

#[test]
fn only_a_planner_s_failures_are_cut_from_a_media_stage_and_a_way_out_is_kept() {
    let registry = MimeRegistry::builtin();
    let mut graph = music_graph();
    graph["edges"] = json!([
        {"name": "done", "from": "plan", "to": "render", "when": "always"},
        {"name": "pick", "from": "plan", "to": "render", "when": {"llm_choice": "go"}},
        {"name": "failed", "from": "plan", "to": "render", "when": "error"},
        {"name": "maxed", "from": "plan", "to": "render", "when": "max_iterations"},
        {"name": "stuck", "from": "plan", "to": "render", "when": "stuck"},
    ]);
    assert!(media_stages(&mut graph, &registry));
    let edges = graph["edges"].as_array().unwrap();
    let names: Vec<&str> = edges.iter().map(|e| e["name"].as_str().unwrap()).collect();
    // The ones that go on from a plan that worked are gated, not dropped;
    // those at its limit stay ungated, to render from the seeded brief, so
    // no fallback is added.
    assert_eq!(names, ["done", "pick", "maxed", "stuck"]);
    assert!(
        edges[..2]
            .iter()
            .all(|edge| edge["gate"]["require_regions"] == json!(["brief"]))
    );
    assert!(edges[2..].iter().all(|edge| edge.get("gate").is_none()));

    // When the failure is the planner's only way out, it stays, gated.
    let mut only = music_graph();
    only["edges"] = json!([{"name": "failed", "from": "plan", "to": "render", "when": "error"}]);
    assert!(media_stages(&mut only, &registry));
    assert_eq!(only["edges"].as_array().unwrap().len(), 2);
    assert_eq!(only["edges"][1]["name"], "render_on_seed");
    assert_eq!(
        only["edges"][0]["gate"]["require_regions"],
        json!(["brief"])
    );

    // When the media stage has no other way in, its edge stays too.
    let mut lone = music_graph();
    lone["edges"] = json!([
        {"name": "failed", "from": "plan", "to": "render", "when": "error"},
        {"name": "report", "from": "plan", "to": "report"},
    ]);
    media_stages(&mut lone, &registry);
    let names: Vec<&str> = lone["edges"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["failed", "report", "render_on_seed"]);
}

#[test]
fn a_region_without_a_kind_is_pinned() {
    let mut graph = json!({
        "layout": {"regions": [{"name": "error_report", "budget": "1%"}]},
        "stages": [{"layout": {"regions": [{"name": "x", "budget": "2%"}]}}]
    });
    region_shapes(&mut graph);
    assert_eq!(graph["layout"]["regions"][0]["kind"], "pinned");
    assert_eq!(graph["stages"][0]["layout"]["regions"][0]["kind"], "pinned");
}

#[test]
fn a_region_missing_what_cannot_be_defaulted_is_told_by_pointer() {
    let graph = json!({
        "layout": {"regions": [{"name": "ok"}, {"name": "error_report", "kind": "pinned"}]},
        "stages": [{"layout": {"regions": [{"budget": "2%"}]}}, {}]
    });
    assert_eq!(
        region_problems(&graph),
        vec![
            "stages[0].layout.regions[0] (unnamed) has no `name`: add \"name\": \"<a short snake_case name>\"",
        ]
    );
    assert!(region_problems(&json!({})).is_empty());
}

#[test]
fn sprite_artist_workflow_has_a_single_callable_final_output() {
    let graph = sprite_artist()["graph"].clone();
    assert!(
        workflow_problems(&graph).is_empty(),
        "{:?}",
        workflow_problems(&graph)
    );
    let needs = stage_needs(&graph, &MimeRegistry::builtin());
    let output = needs.iter().find(|need| need.stage == "render").unwrap();
    assert!(
        output.tools,
        "submit_output must count as a tool requirement"
    );
}

#[test]
fn workflow_review_accepts_multiple_callable_worker_outputs_and_rejects_unreachable_stages() {
    let valid = json!({
        "entry": "plan",
        "stages": [
            {"name": "plan", "tools": ["context_write"]},
            {"name": "finish", "mode": "output", "require_output": true, "allow_complete": true, "tools": ["submit_output"]},
            {"name": "worker_done", "mode": "output", "require_output": true, "allow_complete": true, "tools": ["list_dir", "submit_output"]}
        ],
        "edges": [{"from": "plan", "to": "finish"}, {"from": "plan", "to": "worker_done"}]
    });
    assert!(workflow_problems(&valid).is_empty());

    let mut invalid = valid.clone();
    invalid["stages"].as_array_mut().unwrap().push(json!({
        "name": "stray", "mode": "output", "require_output": true, "allow_complete": true,
        "tools": ["submit_output"]
    }));
    invalid["edges"]
        .as_array_mut()
        .unwrap()
        .push(json!({"from": "plan", "to": "stray"}));
    invalid["stages"][2]["tools"] = json!(["list_dir"]);
    invalid["stages"].as_array_mut().unwrap().push(json!({
        "name": "unreachable", "mode": "output", "require_output": true, "allow_complete": true,
        "tools": ["submit_output"]
    }));
    let problems = workflow_problems(&invalid);
    assert!(
        problems.iter().any(
            |problem| problem.contains("output stage 'worker_done' must include submit_output")
        )
    );
    assert!(
        problems
            .iter()
            .any(|problem| problem.contains("not reachable from graph.entry"))
    );
}

#[test]
fn workflow_review_names_every_way_a_workflow_can_be_wrong() {
    // Too few stages, and no output at all: nothing more to check.
    let bare = workflow_problems(&json!({"stages": [{"name": "only"}]}));
    assert_eq!(bare.len(), 3, "{bare:?}");
    assert!(bare[0].starts_with("graph.stages has 1 stages"));
    assert!(bare[1].starts_with("graph must have at least one output stage"));
    assert!(bare[2].starts_with("at least one stage must be able to call submit_output"));
    // Half-declared outputs, and no entry.
    let half = workflow_problems(&json!({"stages": [
        {"name": "kept", "require_output": true, "tools": ["submit_output"]},
        {"name": "said", "mode": "output", "tools": ["submit_output"]}
    ]}));
    for want in [
        "output stage 'kept' must set mode = \"output\"",
        "output stage 'said' must require its output",
        "output stage 'kept' must allow completion after submit_output",
        "stage 'said' can call submit_output but does not declare a required, completable output",
        "graph.entry must name the workflow's first stage",
    ] {
        assert!(
            half.iter().any(|problem| problem == want),
            "{want}: {half:?}"
        );
    }
    // A stage reached that leads nowhere.
    let done = json!({"name": "done", "mode": "output", "require_output": true,
        "allow_complete": true, "tools": ["submit_output"]});
    let dead_end = workflow_problems(&json!({
        "entry": "plan",
        "stages": [{"name": "plan"}, {"name": "aside"}, done],
        "edges": [{"from": "plan", "to": "done"}, {"from": "plan", "to": "aside"}]
    }));
    assert_eq!(dead_end, ["stage 'aside' has no route to an output stage"]);
}

#[test]
fn a_media_stage_with_no_brief_region_prompts_from_what_leads_into_it() {
    let registry = MimeRegistry::builtin();
    let region = |name: &str| json!({"name": name, "kind": "pinned"});
    let mut graph = json!({
        "layout": {"regions": [
            region("task"), region("briefs"), region("review"), region("items"),
            region(MADE_REGION), region("notes"),
            {"name": "clip", "kind": "pinned", "accepts": ["audio/*"]},
        ]},
        "edges": [
            {"name": "ready", "from": "plan", "to": "render",
             "gate": {"require_region_updated": "notes"}},
            {"name": "again", "from": "check", "to": "render",
             "gate": {"require_regions": ["review"]}},
            {"name": "self", "from": "render", "to": "render"},
            {"name": "on", "from": "render", "to": "check"},
        ],
        "stages": [
            {"name": "plan", "tool_routing": {"tool_regions": {
                "context_write": "briefs", "context_append": "items", "read_file": "files"}}},
            {"name": "render", "prompt_regions": ["ghost"], "output_routing": {"audio/*": "clip"}},
            {"name": "check", "tool_routing": {"tool_regions": {"context_append": MADE_REGION}}},
        ],
    });
    assert!(media_stages(&mut graph, &registry));
    // What the planner writes and the gates wait for, in the layout's order;
    // never what PolyWright declares on every agent, nor where made media lands.
    assert_eq!(
        graph["stages"][1]["prompt_regions"],
        json!(["briefs", "review", "notes"])
    );
    assert!(!media_stages(&mut graph, &registry));
    // With nothing leading into it, a prompt of regions it can't see is dropped.
    graph["edges"] = json!([]);
    graph["stages"][1]["prompt_regions"] = json!(["ghost"]);
    assert!(media_stages(&mut graph, &registry));
    assert_eq!(graph["stages"][1].get("prompt_regions"), None);
}

#[test]
fn a_check_stage_after_a_media_stage_without_check_made_is_refused() {
    // It lists one of the store's tools and not check_made, so at launch it
    // gets only the one it lists.
    let graph = json!({
        "stages": [
            {"name": "draw", "tools": []},
            {"name": "check", "tools": ["read_file", "items__read_item"]},
            {"name": "deliver", "mode": "output", "output": {"format": "markdown"}},
        ],
        "edges": [
            {"name": "drawn", "from": "draw", "to": "check"},
            {"name": "checked", "from": "check", "to": "deliver"},
        ],
    });
    let needs = [
        need("draw", &[], &["image/*"], false),
        need("check", &["image/*"], &[], true),
        need("deliver", &[], &[], true),
    ];
    let declared = [
        decl("draw", StageRole::Make, Purpose::Sprite, &["image/*"]),
        decl("check", StageRole::Check, Purpose::Prose, &[]),
        decl("deliver", StageRole::Report, Purpose::Prose, &[]),
    ];
    let problems = stage_problems(&needs, &declared, &graph, &[]);
    assert_eq!(
        problems,
        [
            "Stage 'check' checks what 'draw' makes, but isn't given items__check_made: a check \
          stage sees stand-ins for the run's media, and only that tool measures a made file \
          and holds it to its part's contract. A stage that calls tools has every items__ tool \
          unless it lists some, then only those it lists."
        ]
    );
    // Given the tool, by hand or by the wiring, it passes; so does one that
    // lists none of the store's tools, which gets them all at launch.
    let mut given = graph.clone();
    given["stages"][1]["tools"] = json!(["read_file", "items__check_made"]);
    assert!(stage_problems(&needs, &declared, &given, &[]).is_empty());
    let mut wired = graph.clone();
    assert_eq!(wiring::check_made(&mut wired, &declared).len(), 1);
    assert!(stage_problems(&needs, &declared, &wired, &[]).is_empty());
    let mut open = graph.clone();
    open["stages"][1]["tools"] = json!(["read_file"]);
    assert!(stage_problems(&needs, &declared, &open, &[]).is_empty());
    // A check stage that calls no tools gets none at launch: still refused,
    // and the wiring leaves it as it is rather than make it call tools.
    let mut bare = graph;
    bare["stages"][1]["tools"] = json!([]);
    assert!(wiring::check_made(&mut bare, &declared).is_empty());
    assert_eq!(bare["stages"][1]["tools"], json!([]));
    assert_eq!(stage_problems(&needs, &declared, &bare, &[]).len(), 1);
}
