use image::RgbaImage;
use leviath_core::mime::MimeRegistry;
use polywright_core::kind::Layout;
use polywright_core::kind::animation::files::{Animation, Strip};
use polywright_core::kind::animation::job::{AnimationAsk, Budget};

use super::*;
use crate::tests::animation::{animated_kinds, animator};
use crate::tests::kinds::*;

fn catalog() -> KindCatalog {
    KindCatalog::with_project(animated_kinds()).0
}

fn asking(animation: Option<AnimationAsk>) -> DispatchArgs {
    DispatchArgs {
        animation,
        ..handing("hero-animator", &[], Some("hero/knight"))
    }
}

fn walk() -> AnimationAsk {
    AnimationAsk {
        state: Some("walk".to_owned()),
        frame: None,
        budget: Budget::Cheap,
        redraw: None,
        ..AnimationAsk::default()
    }
}

/// The knight, with a key pose and a walk of three frames, in `root`.
fn knight(root: &Path) -> ItemRecord {
    let mut knight = item("hero/knight");
    let catalog = catalog();
    let spec = catalog
        .slot("hero", "sprite")
        .unwrap()
        .animation
        .clone()
        .unwrap();
    let frame = || RgbaImage::new(4, 4);
    let animation = Animation {
        key: Some(frame()),
        states: vec![Strip {
            name: "walk".to_owned(),
            fps: None,
            looping: true,
            frames: vec![frame(), frame(), frame()],
        }],
    };
    let layout = Layout::new("art/heroes", "{id}/{slot}.{ext}");
    let registry = MimeRegistry::builtin();
    files::write(
        root,
        &mut knight,
        ("sprite", &spec),
        &layout,
        &animation,
        &registry,
    )
    .unwrap();
    knight
}

#[test]
fn a_job_is_planned_against_the_target_s_part_and_seeded() {
    let (root, copy) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let knight = knight(root.path());
    let mut ask = walk();
    ask.frame = Some(2);
    let at = (root.path(), copy.path());
    let job = prepare(
        &animator("hero"),
        &asking(Some(ask)),
        (&catalog(), Some(&knight.key()), Some(&knight)),
        at,
    )
    .unwrap()
    .unwrap();
    assert_eq!(job.key, KeyPose::Keep);
    assert_eq!(job.rules, "pixel art, transparent background");
    assert_eq!(job.states[0].count, 3);
    assert!(copy.path().join(".pw-animation/key.png").exists());
    assert!(copy.path().join(".pw-animation/previous.png").exists());
    // Another kind's item is no target of the animation.
    let other = item("shot/opening");
    let whole = prepare(
        &animator("hero"),
        &asking(None),
        (&catalog(), Some(&other.key()), Some(&other)),
        at,
    )
    .unwrap()
    .unwrap();
    assert_eq!((whole.key, whole.budget), (KeyPose::Draw, Budget::Full));
    // A kind with no picture rules says none.
    let slime = prepare(
        &animator("slime"),
        &asking(None),
        (&catalog(), None, None),
        at,
    )
    .unwrap()
    .unwrap();
    assert_eq!(slime.rules, "");
    // An agent that makes nothing animated has no job, and a wrong ask is
    // refused.
    assert_eq!(
        prepare(&artist(), &asking(None), (&catalog(), None, None), at),
        Ok(None)
    );
    let mut wrong = walk();
    wrong.state = Some("fly".to_owned());
    assert!(
        prepare(
            &animator("hero"),
            &asking(Some(wrong)),
            (&catalog(), None, None),
            at
        )
        .is_err()
    );
}

/// An agent that makes both `kinds`, in that order, as one illustrator
/// draws a level's background and a spell's effect.
fn of_two(kinds: [&str; 2]) -> ProjectSpecialist {
    let mut agent = animator(kinds[0]);
    agent.produces.extend(animator(kinds[1]).produces);
    agent
}

#[test]
fn a_task_aimed_at_one_kind_animates_only_that_kind() {
    let (root, copy) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let at = (root.path(), copy.path());
    let mut kinds = animated_kinds();
    kinds.extend(story_kinds());
    let catalog = KindCatalog::with_project(kinds).0;
    // A shot's frame is still: a task for one draws no hero's animation,
    // though its agent animates heroes too.
    let agent = of_two(["shot", "hero"]);
    let shot = key("shot/opening");
    let aimed = (&catalog, Some(&shot), None);
    assert_eq!(prepare(&agent, &asking(None), aimed, at), Ok(None));
    // With no target, the agent's animated kind is the job's.
    let job = prepare(&agent, &asking(None), (&catalog, None, None), at);
    assert_eq!(job.unwrap().unwrap().kind, kind("hero"));
    // Aimed at the second of two animated kinds, that one is drawn.
    let agent = of_two(["slime", "hero"]);
    let knight = key("hero/knight");
    let job = prepare(&agent, &asking(None), (&catalog, Some(&knight), None), at);
    assert_eq!(job.unwrap().unwrap().kind, kind("hero"));
}

#[test]
fn a_task_that_fills_a_still_slot_of_its_target_animates_nothing() {
    // A spell keeps a still icon and an animated effect: the icon's task
    // draws one picture, and only the effect's draws frames.
    let (root, copy) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let at = (root.path(), copy.path());
    let spell: polywright_core::kind::KindDef = toml::from_str(
        "id = \"spell\"\nname = \"Spell\"\n[[parts]]\nname = \"icon\"\naccepts = [\"image/*\"]\n\
         [[parts]]\nname = \"effect\"\naccepts = [\"image/*\"]\n[parts.animation]\n\
         frame_size = \"4x4\"\nstates = [{ name = \"cast\", frames = 2 }]\n",
    )
    .unwrap();
    let catalog = KindCatalog::with_project(vec![spell]).0;
    let agent = animator("spell");
    let ember = key("spell/ember");
    let mut args = handing("spell-animator", &[], Some("spell/ember"));
    args.slot = Some("icon".to_owned());
    let aimed = (&catalog, Some(&ember), None);
    assert_eq!(prepare(&agent, &args, aimed, at), Ok(None));
    args.slot = Some("effect".to_owned());
    let job = prepare(&agent, &args, aimed, at).unwrap().unwrap();
    assert_eq!(job.slot, "effect");
    // With no target, a slot names nothing: the animated one is drawn.
    let job = prepare(&agent, &args, (&catalog, None, None), at);
    assert_eq!(job.unwrap().unwrap().slot, "effect");
}

fn job(key: KeyPose) -> AnimationJob {
    let catalog = catalog();
    let spec = catalog
        .slot("hero", "sprite")
        .unwrap()
        .animation
        .as_ref()
        .unwrap();
    let mut job = AnimationJob::plan((&kind("hero"), "sprite"), spec, &walk(), None).unwrap();
    job.key = key;
    job.states[0].name = "walk-left".to_owned();
    job
}

fn stage<'a>(graph: &'a Value, name: &str) -> &'a Value {
    graph["stages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|stage| stage["name"] == name)
        .unwrap()
}

fn edges(graph: &Value) -> Vec<(String, String)> {
    graph["edges"]
        .as_array()
        .unwrap()
        .iter()
        .map(|edge| {
            let end = |at: &str| edge[at].as_str().unwrap().to_owned();
            (end("from"), end("to"))
        })
        .collect()
}

#[test]
fn the_frames_graph_draws_a_key_pose_then_each_state_from_it() {
    let graph = graph(&artist_graph(), &job(KeyPose::Draw)).unwrap();
    let names: Vec<&str> = graph["stages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|stage| stage["name"].as_str().unwrap())
        .collect();
    assert_eq!(
        names,
        [
            "plan",
            "key_pose",
            "keep_key",
            "states",
            "load_walk_left",
            "draw_walk_left",
            "keep_walk_left",
            "done_walk_left",
            "report"
        ]
    );
    // Pictures on the design's picture model, the rest on its text model.
    assert_eq!(
        stage(&graph, "key_pose")["model"]["models"][0]["model"],
        "brush-1"
    );
    assert_eq!(
        stage(&graph, "draw_walk_left")["model"]["models"][0]["model"],
        "brush-1"
    );
    assert_eq!(
        stage(&graph, "plan")["model"]["models"][0]["model"],
        "muse-spark-1.3"
    );
    // The design's references stay; its own working space is replaced.
    let regions: Vec<&str> = graph["layout"]["regions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|region| region["name"].as_str().unwrap())
        .collect();
    assert_eq!(
        regions,
        [
            "character",
            "shot",
            "animation",
            "brief",
            "poses",
            "key_pose",
            "reference",
            "frames",
            "worker_results",
            "conversation"
        ]
    );
    assert_eq!(graph["inputs"][0]["name"], "animation");
    // The key pose sees the brief and the references alone.
    let hidden = stage(&graph, "key_pose")["hide"]
        .as_array()
        .unwrap()
        .clone();
    assert!(hidden.contains(&json!("animation")) && hidden.contains(&json!("poses")));
    assert!(!hidden.contains(&json!("character")) && !hidden.contains(&json!("brief")));
    // Each worker loads the key pose and the frame before into reference
    // (never a seed, which holds text alone), draws from them, and saves.
    let load = stage(&graph, "load_walk_left");
    assert_eq!(load["allow_as_worker"], true);
    assert_eq!(
        load["tools"],
        json!(["list_dir", "context_attach", "context_write"])
    );
    let prompt = load["system_prompt"].as_str().unwrap();
    assert!(prompt.contains("under the key \"previous\""), "{prompt}");
    assert!(prompt.contains(".pw-animation/walk-left-1.png, .pw-animation/walk-left-2.png"));
    assert_eq!(region(&graph, "reference").get("seed"), None);
    let draw = stage(&graph, "draw_walk_left");
    assert_eq!(draw["prompt_regions"], json!(["brief"]));
    let hidden = draw["hide"].as_array().unwrap();
    assert!(!hidden.contains(&json!("reference")) && hidden.contains(&json!("frames")));
    assert_eq!(draw["max_revisits"], 4);
    let fan = &stage(&graph, "states")["mode"]["fan_out"];
    assert_eq!(fan["workers_available"][0]["stage"], "load_walk_left");
    assert_eq!(fan["max_items"], 1);
    assert_eq!(
        stage(&graph, "keep_walk_left")["tools"],
        json!(["list_dir", "context_list", "context_export"])
    );
    let key_handoff = graph["edges"]
        .as_array()
        .unwrap()
        .iter()
        .find(|edge| edge["from"] == "keep_key" && edge["to"] == "states")
        .unwrap();
    assert!(key_handoff.get("gate").is_none());
    let gate = |from: &str, to: &str| {
        graph["edges"]
            .as_array()
            .unwrap()
            .iter()
            .find(|edge| edge["from"] == from && edge["to"] == to && edge.get("gate").is_some())
            .unwrap()["gate"]
            .clone()
    };
    let loaded = gate("load_walk_left", "draw_walk_left");
    assert_eq!(
        loaded["require_region_entries"],
        json!({"region": "reference", "at_least": 1})
    );
    // A retry for each frame before the gate gives up.
    assert_eq!(gate("draw_walk_left", "keep_walk_left")["max_attempts"], 3);
    let all = edges(&graph);
    for (from, to) in [
        ("plan", "key_pose"),
        ("keep_walk_left", "load_walk_left"),
        ("draw_walk_left", "keep_walk_left"),
    ] {
        assert!(
            all.contains(&(from.to_owned(), to.to_owned())),
            "{from} -> {to}"
        );
    }
    // A draw cut off at its limit still saves what there is.
    let short = graph["edges"]
        .as_array()
        .unwrap()
        .iter()
        .any(|edge| edge["from"] == "draw_walk_left" && edge["when"] == "max_iterations");
    assert!(short);
}

fn region<'a>(graph: &'a Value, name: &str) -> &'a Value {
    graph["layout"]["regions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|region| region["name"] == name)
        .unwrap()
}

#[test]
fn a_kept_key_pose_goes_straight_to_the_states() {
    let graph = graph(&artist_graph(), &job(KeyPose::Keep)).unwrap();
    assert!(edges(&graph).contains(&("plan".to_owned(), "states".to_owned())));
    assert!(
        graph["stages"]
            .as_array()
            .unwrap()
            .iter()
            .all(|s| s["name"] != "key_pose")
    );
}

#[test]
fn a_design_without_a_text_stage_does_not_invent_a_model_or_build_an_animation_graph() {
    let mut design = artist_graph();
    design["stages"].as_array_mut().unwrap().remove(0);
    assert_eq!(graph(&design, &job(KeyPose::Draw)), None);
    design["stages"][0]
        .as_object_mut()
        .unwrap()
        .remove("output_routing");
    assert_eq!(super::graph(&design, &job(KeyPose::Draw)), None);
    assert_eq!(super::graph(&json!({}), &job(KeyPose::Draw)), None);
}

#[test]
fn a_key_pose_whose_file_is_gone_is_drawn_anew() {
    let (root, copy) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let knight = knight(root.path());
    std::fs::remove_file(root.path().join("art/heroes/knight/sprite-key.png")).unwrap();
    let at = (root.path(), copy.path());
    let job = prepare(
        &animator("hero"),
        &asking(Some(walk())),
        (&catalog(), Some(&knight.key()), Some(&knight)),
        at,
    )
    .unwrap()
    .unwrap();
    assert_eq!((job.key, job.key_missing), (KeyPose::Draw, true));
    assert!(
        job.brief()
            .contains("Key pose: the part has none, so draw it first")
    );
    assert!(!copy.path().join(".pw-animation/key.png").exists());
}

#[test]
fn a_frame_costs_two_small_spark_steps_and_only_the_plan_runs_on_the_design_s_model() {
    // The design plans on Wonder: the open concept step keeps it.
    let mut design = artist_graph();
    design["stages"][0]["model"] = json!({"models": [{"model": "muse-wonder-1.0"}]});
    design["inputs"] = json!([{"name": "items"}, {"name": "task"}]);
    design["layout"]["regions"]
        .as_array_mut()
        .unwrap()
        .push(json!({"name": "items", "kind": "pinned"}));
    let graph = graph(&design, &job(KeyPose::Draw)).unwrap();
    assert_eq!(
        stage(&graph, "plan")["model"]["models"][0]["model"],
        "muse-wonder-1.0"
    );
    // Every defined step runs on Spark, at low effort.
    for name in [
        "keep_key",
        "states",
        "load_walk_left",
        "keep_walk_left",
        "done_walk_left",
        "report",
    ] {
        let model = &stage(&graph, name)["model"];
        assert_eq!(
            model["models"],
            json!([{"model": "muse-spark-1.3"}]),
            "{name}"
        );
        assert_eq!(model["effort"], "low", "{name}");
    }
    // A frame's text steps see no picture and none of the task's big context:
    // the load stage its state's lines, the keep stage nothing but its turn.
    let hides = |name: &str, region: &str| {
        stage(&graph, name)["hide"]
            .as_array()
            .unwrap()
            .contains(&json!(region))
    };
    for name in [
        "load_walk_left",
        "keep_walk_left",
        "done_walk_left",
        "keep_key",
    ] {
        for region in [
            "reference",
            "frames",
            "key_pose",
            "character",
            "items",
            "animation",
            "poses",
        ] {
            assert!(hides(name, region), "{name} shows {region}");
        }
        assert!(!hides(name, "conversation"), "{name}");
        // Each frame's turn starts afresh, never re-reading the last.
        assert_eq!(
            stage(&graph, name)["reset"],
            json!(["conversation"]),
            "{name}"
        );
    }
    assert!(!hides("load_walk_left", "task"));
    assert!(hides("keep_walk_left", "task") && hides("keep_walk_left", "brief"));
    // The hand-out reads the plan, the report the workers' results.
    assert!(!hides("states", "animation") && !hides("states", "poses"));
    assert!(hides("states", "reference") && hides("states", "items"));
    assert!(!hides("report", "worker_results") && hides("report", "frames"));
}

/// The regions stage `name` of `graph` shows its model.
fn shown(graph: &Value, name: &str) -> Vec<String> {
    let hidden = stage(graph, name)["hide"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    graph["layout"]["regions"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|region| region["name"].as_str())
        .filter(|name| !hidden.contains(&json!(name)))
        .map(str::to_owned)
        .collect()
}

#[test]
fn live_run_5_s_pixel_artist_draws_a_frame_on_spark_from_its_state_s_lines_alone() {
    // Live run 5: the Pixel Artist's brief stage plans on Wonder, so every
    // load and keep stage of the frame loop ran on Wonder too, seeing the
    // key pose, the frame before and the frames region: about 37K prompt
    // tokens a load visit, $0.28 a frame for a $0.01 picture.
    let design: Value =
        serde_json::from_str(include_str!("../tests/fixtures/pixel_artist_graph.json")).unwrap();
    let graph = graph(&design, &job(KeyPose::Draw)).unwrap();
    assert_eq!(
        stage(&graph, "plan")["model"]["models"][0]["model"],
        "muse-wonder-1.0",
        "the one open step keeps the design's model"
    );
    for name in [
        "load_walk_left",
        "keep_walk_left",
        "done_walk_left",
        "keep_key",
        "states",
        "report",
    ] {
        assert_eq!(
            stage(&graph, name)["model"]["models"],
            json!([{"model": "muse-spark-1.3"}]),
            "{name}"
        );
    }
    assert_eq!(shown(&graph, "load_walk_left"), ["task", "conversation"]);
    for name in ["keep_walk_left", "done_walk_left", "keep_key"] {
        assert_eq!(shown(&graph, name), ["conversation"], "{name}");
    }
    // The picture stage still sees the brief, the references and its
    // reference frames, and nothing of the task's context.
    let draw = shown(&graph, "draw_walk_left");
    assert_eq!(draw, ["artwork", "brief", "reference"]);
}
