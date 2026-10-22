//! The repairs, on the designs that failed in a real game project: the
//! sprite artist's draft (regions written flat) and the gameplay builder,
//! which consumes sprites and spells but had no region for their pictures.

use polywright_core::capability::ModelRoute;
use polywright_core::kind::{KindDef, KindId};
use polywright_core::specialist::ProjectSpecialist;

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
        stage: stage.to_string(),
        reads: reads.iter().map(|s| s.to_string()).collect(),
        writes: writes.iter().map(|s| s.to_string()).collect(),
        tools,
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
            need("render", &["image/*"], &["image/*"], false),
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
            need("report", &["image/*"], &[], false),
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
    assert!(stage_needs(&Value::Null, &registry).is_empty());
}

#[test]
fn declared_needs_go_to_the_stages_that_use_them() {
    let registry = MimeRegistry::builtin();
    let graph = json!({
        "stages": [
            {"name": "inspect", "tools": ["read_file"]},
            {"name": "quiet"},
            {"name": "report", "mode": "output", "tools": ["submit_output"]}
        ]
    });
    let declared = [
        ContentNeed {
            mime: "model/obj".to_string(),
            direction: Direction::Read,
            why: "it reads the meshes".to_string(),
        },
        ContentNeed {
            mime: "audio/*".to_string(),
            direction: Direction::Write,
            why: "it speaks".to_string(),
        },
        ContentNeed {
            mime: "text/plain".to_string(),
            direction: Direction::Read,
            why: "notes".to_string(),
        },
        ContentNeed {
            mime: "nonsense".to_string(),
            direction: Direction::Read,
            why: "not a type".to_string(),
        },
    ];
    let needs = stage_needs_with(&graph, &registry, &declared);
    assert_eq!(
        needs,
        [
            need("inspect", &["model/obj"], &[], true),
            need("quiet", &[], &[], false),
            need("report", &[], &["audio/*"], false),
        ]
    );
    let all = all_content(&[needs[0].clone(), needs[0].clone(), needs[2].clone()]);
    let mimes: Vec<(&str, Direction)> =
        all.iter().map(|n| (n.mime.as_str(), n.direction)).collect();
    assert_eq!(
        mimes,
        [
            ("model/obj", Direction::Read),
            ("audio/*", Direction::Write)
        ]
    );
}

fn model(provider: &str, model: &str, bare: bool) -> StagePick {
    StagePick::Model {
        route: ModelRoute {
            provider: provider.to_string(),
            model: model.to_string(),
        },
        bare,
    }
}

#[test]
fn picks_become_each_stage_s_only_model() {
    let mut graph = sprite_artist()["graph"].clone();
    let picks = [
        ("plan".to_string(), model("meta", "muse-spark-1.3", true)),
        ("render".to_string(), model("openai", "gpt-image-2", false)),
        ("missing".to_string(), model("x", "y", true)),
    ];
    apply_picks(&mut graph, &picks);
    // A Muse model on Meta: Meta pinned first, the bare name behind it.
    assert_eq!(
        graph["stages"][0]["model"],
        json!({
            "models": [
                {"provider": "meta", "model": "muse-spark-1.3"},
                {"model": "muse-spark-1.3"}
            ],
            "allow_user_default": false
        })
    );
    assert_eq!(
        graph["stages"][1]["model"]["models"],
        json!([{"provider": "openai", "model": "gpt-image-2"}])
    );
    // Any other Muse pick is its one entry, as before.
    let mut gateway = sprite_artist()["graph"].clone();
    apply_picks(
        &mut gateway,
        &[(
            "plan".to_string(),
            model("openrouter", "meta/muse-spark-1.3", true),
        )],
    );
    assert_eq!(
        gateway["stages"][0]["model"]["models"],
        json!([{"model": "muse-spark-1.3"}])
    );
    // A pick with no model leaves the stage as it was.
    let unknown = StagePick::Unknown {
        mime: "model/*".to_string(),
    };
    let before = graph.clone();
    apply_picks(&mut graph, &[("plan".to_string(), unknown)]);
    assert_eq!(graph, before);
    let mut nothing = Value::Null;
    apply_picks(&mut nothing, &picks);
    assert_eq!(nothing, Value::Null);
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
