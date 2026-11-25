use image::RgbaImage;
use leviath_core::mime::MimeRegistry;
use polywright_core::kind::Layout;
use polywright_core::kind::animation::files::{Animation, Strip};
use polywright_core::kind::animation::job::AnimationAsk;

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
        redraw: None,
        ..AnimationAsk::default()
    }
}

/// The knight, with a key pose and a walk of three frames, in `root`.
fn knight(root: &Path) -> ItemRecord {
    let mut knight = item("hero/knight");
    let catalog = catalog();
    let spec = catalog.slot("hero", "sprite").unwrap().animation().unwrap();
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
    assert_eq!(job.rules, "4x4 pixels, pixel art, transparent background");
    // An item whose own states break its spec can't be animated.
    let mut odd = knight.clone();
    odd.fields
        .insert("states".to_owned(), serde_json::json!("walk"));
    let refused = prepare(
        &animator("hero"),
        &asking(None),
        (&catalog(), Some(&odd.key()), Some(&odd)),
        at,
    )
    .unwrap_err()
    .to_string();
    assert!(refused.contains("/states"), "{refused}");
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
    assert_eq!(whole.key, KeyPose::Draw);
    // A kind that names no rules of its own keeps the contract's: frames of
    // their size on a transparent background.
    let slime = prepare(
        &animator("slime"),
        &asking(None),
        (&catalog(), None, None),
        at,
    )
    .unwrap()
    .unwrap();
    assert_eq!(slime.rules, "4x4 pixels, transparent background");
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

#[test]
fn a_panel_s_remake_of_a_part_redraws_the_states_it_has() {
    // A panel's Regenerate names no states (live run 7): the knight's walk
    // is remade, never the idle its kind declares and it never had.
    let (root, copy) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let knight = knight(root.path());
    let job = prepare(
        &animator("hero"),
        &asking(None),
        (&catalog(), Some(&knight.key()), Some(&knight)),
        (root.path(), copy.path()),
    )
    .unwrap()
    .unwrap();
    let states: Vec<&str> = job.states.iter().map(|state| state.name.as_str()).collect();
    assert_eq!(states, ["walk"]);
    assert_eq!(job.key, KeyPose::Draw);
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
         [[parts]]\nname = \"effect\"\naccepts = [\"image/*\"]\ncontract = \"sprite_animation@1\"\n[parts.spec]\n\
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
    let spec = catalog.slot("hero", "sprite").unwrap().animation().unwrap();
    let mut job = AnimationJob::plan((&kind("hero"), "sprite"), &spec, &walk(), None).unwrap();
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
            "load_walk_left_1",
            "draw_walk_left_1",
            "keep_walk_left_1",
            "load_walk_left_2",
            "draw_walk_left_2",
            "keep_walk_left_2",
            "load_walk_left_3",
            "draw_walk_left_3",
            "keep_walk_left_3",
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
        stage(&graph, "draw_walk_left_1")["model"]["models"][0]["model"],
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
            "task",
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
    let inputs: Vec<&str> = graph["inputs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|input| input["name"].as_str().unwrap())
        .collect();
    assert_eq!(inputs, ["task", "animation"]);
    // The key pose sees the brief and the references alone.
    let hidden = stage(&graph, "key_pose")["hide"]
        .as_array()
        .unwrap()
        .clone();
    assert!(hidden.contains(&json!("animation")) && hidden.contains(&json!("poses")));
    assert!(!hidden.contains(&json!("character")) && !hidden.contains(&json!("brief")));
    // Each worker loads the key pose and the frame before into reference
    // (never a seed, which holds text alone), draws from them, and saves.
    let load = stage(&graph, "load_walk_left_1");
    assert_eq!(load["allow_as_worker"], true);
    assert_eq!(stage(&graph, "load_walk_left_2")["allow_as_worker"], false);
    assert_eq!(
        load["tools"],
        json!(["list_dir", "context_attach", "context_write"])
    );
    // Each frame's load step names its frame and the frames before it.
    let prompt = load["system_prompt"].as_str().unwrap();
    assert!(
        prompt.contains(
            "drawing frame 1 of the walk-left state, saved as .pw-animation/walk-left-1.png"
        ),
        "{prompt}"
    );
    assert!(prompt.contains("attach the key pose alone"), "{prompt}");
    // Live run 8's idle frames faced the viewer beside a side-view key
    // pose: the key pose names its view and facing, the plan passes them
    // to each state's worker, and each frame's brief keeps them.
    let plan = stage(&graph, "plan")["system_prompt"].as_str().unwrap();
    assert!(
        plan.contains("facing one way, both named in words (a side view, facing right)"),
        "{plan}"
    );
    assert!(
        plan.contains("each from that same view and facing"),
        "{plan}"
    );
    let states = stage(&graph, "states");
    let split = states["mode"]["fan_out"]["split_prompt"].as_str().unwrap();
    assert!(
        split.contains("the key pose's view, facing, colors and background color, from brief"),
        "{split}"
    );
    assert!(!states["hide"].as_array().unwrap().contains(&json!("brief")));
    assert!(
        prompt.contains("seen from the key pose's view and facing its way"),
        "{prompt}"
    );
    let third = stage(&graph, "load_walk_left_3")["system_prompt"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(
        third.contains(
            "Under the key \"previous\", attach the frame before it: the first of \
             .pw-animation/walk-left-2.png, .pw-animation/walk-left-1.png that is in"
        ),
        "{third}"
    );
    assert_eq!(region(&graph, "reference").get("seed"), None);
    let draw = stage(&graph, "draw_walk_left_1");
    assert_eq!(draw["prompt_regions"], json!(["brief"]));
    let hidden = draw["hide"].as_array().unwrap();
    assert!(!hidden.contains(&json!("reference")) && hidden.contains(&json!("frames")));
    // Its picture region starts empty, so what is there after is new.
    assert_eq!(draw["reset"], json!(["conversation", "frames"]));
    let fan = &stage(&graph, "states")["mode"]["fan_out"];
    assert_eq!(fan["workers_available"][0]["stage"], "load_walk_left_1");
    assert_eq!(fan["max_items"], 1);
    let keep = stage(&graph, "keep_walk_left_2");
    assert_eq!(keep["tools"], json!(["context_list", "context_export"]));
    let saves = keep["system_prompt"].as_str().unwrap();
    assert!(
        saves.contains("as .pw-animation/walk-left-2.png, as it is"),
        "{saves}"
    );
    // No step of the frames' loop, nor the key pose's keep, gets the
    // store's tools; the plan, the one open step, does.
    for name in [
        "keep_key",
        "load_walk_left_1",
        "keep_walk_left_3",
        "done_walk_left",
    ] {
        assert_eq!(
            stage(&graph, name)[crate::context_mcp::OWN_TOOLS],
            true,
            "{name}"
        );
    }
    assert!(
        stage(&graph, "plan")
            .get(crate::context_mcp::OWN_TOOLS)
            .is_none()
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
    let loaded = gate("load_walk_left_1", "draw_walk_left_1");
    assert_eq!(
        loaded["require_region_entries"],
        json!({"region": "reference", "at_least": 1})
    );
    // A retry for each frame before the gate gives up.
    assert_eq!(
        gate("draw_walk_left_1", "keep_walk_left_1")["max_attempts"],
        3
    );
    let all = edges(&graph);
    for (from, to) in [
        ("plan", "key_pose"),
        ("draw_walk_left_1", "keep_walk_left_1"),
        ("keep_walk_left_1", "load_walk_left_2"),
        ("keep_walk_left_3", "done_walk_left"),
    ] {
        assert!(
            all.contains(&(from.to_owned(), to.to_owned())),
            "{from} -> {to}"
        );
    }
    // Nothing loops back, so no step needs a revisit.
    let stages = graph["stages"].as_array().unwrap();
    for stage in stages.iter().filter(|stage| stage["name"] != "plan") {
        assert!(stage.get("max_revisits").is_none(), "{}", stage["name"]);
    }
    // Live run 6: the keep step was left to choose between going round
    // again and finishing, and finished with half its frames. Every
    // frame step now has one way on when it ends, which no model picks.
    let normal = |from: &str| -> Vec<Value> {
        let edges = graph["edges"].as_array().unwrap().iter();
        edges
            .filter(|edge| edge["from"] == from && edge.get("when").is_none())
            .cloned()
            .collect()
    };
    for n in 1..=3 {
        for lead in ["load", "draw", "keep"] {
            let from = format!("{lead}_walk_left_{n}");
            let ways = normal(&from);
            assert_eq!(ways.len(), 1, "{from}: {ways:?}");
            assert!(ways[0].get("hint").is_none(), "{from}");
        }
    }
    // A frame not drawn, or a step that fails, moves on to the next frame
    // without saving: never the last picture again as a new frame.
    let when = |from: &str, when: &str| {
        graph["edges"]
            .as_array()
            .unwrap()
            .iter()
            .find(|edge| edge["from"] == from && edge["when"] == when)
            .map(|edge| edge["to"].as_str().unwrap().to_owned())
    };
    assert_eq!(
        when("draw_walk_left_1", "max_iterations").as_deref(),
        Some("load_walk_left_2")
    );
    assert_eq!(
        when("draw_walk_left_3", "max_iterations").as_deref(),
        Some("done_walk_left")
    );
    assert_eq!(
        when("draw_walk_left_2", "error").as_deref(),
        Some("load_walk_left_3")
    );
    assert_eq!(
        when("keep_walk_left_2", "dead_end").as_deref(),
        Some("done_walk_left")
    );
}

#[test]
fn a_state_redrawn_in_part_draws_its_first_frame_from_the_one_before_it() {
    let mut planned = job(KeyPose::Keep);
    planned.states[0].frames = vec![2, 3];
    let graph = graph(&artist_graph(), &planned).unwrap();
    let first = stage(&graph, "load_walk_left_2")["system_prompt"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(
        first.contains("the first of .pw-animation/previous.png that is in"),
        "{first}"
    );
    assert_eq!(
        stage(&graph, "states")["mode"]["fan_out"]["workers_available"][0]["stage"],
        "load_walk_left_2"
    );
}

#[test]
fn a_remake_s_steps_say_how_many_times_the_pictures_polywright_staged_are_enlarged() {
    // The kept key pose and the frame before the state's first.
    let (root, copy) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let knight = knight(root.path());
    let mut ask = walk();
    ask.frame = Some(2);
    let aimed = (&catalog(), Some(&knight.key()), Some(&knight));
    let at = (root.path(), copy.path());
    let seeded = prepare(&animator("hero"), &asking(Some(ask)), aimed, at);
    let seeded = seeded.unwrap().unwrap();
    let all_256 = seeded.enlarged.values().all(|by| *by == 256);
    assert!(
        all_256 && seeded.enlarged.len() == 2,
        "{:?}",
        seeded.enlarged
    );
    for name in ["key.png", "previous.png"] {
        let staged = image::open(copy.path().join(STAGING).join(name)).unwrap();
        assert_eq!((staged.width(), staged.height()), (1024, 1024), "{name}");
    }
    let drawn = graph(&artist_graph(), &seeded).unwrap();
    let load = stage(&drawn, "load_walk_2")["system_prompt"]
        .as_str()
        .unwrap();
    assert!(
        load.contains(
            "Say in the brief that .pw-animation/key.png and .pw-animation/previous.png are \
             the pictures as they are now, enlarged 256 times: each square is one pixel of the \
             real picture, so keep the squares' grid."
        ),
        "{load}"
    );
    // A key pose drawn by the run, and no frame before: nothing to say.
    let mut planned = job(KeyPose::Draw);
    planned
        .enlarged
        .insert(".pw-animation/previous.png".to_owned(), 256);
    let drawn = graph(&artist_graph(), &planned).unwrap();
    let load = stage(&drawn, "load_walk_left_1")["system_prompt"].as_str();
    assert!(!load.unwrap().contains("enlarged"));
}

#[test]
fn a_remake_of_frames_3_and_4_says_previous_is_enlarged_plainly_for_3_alone() {
    let mut planned = job(KeyPose::Draw);
    planned.states[0].frames = vec![3, 4];
    planned.states[0].count = 4;
    let previous = ".pw-animation/previous.png";
    planned.enlarged.insert(previous.to_owned(), 21);
    let drawn = graph(&artist_graph(), &planned).unwrap();
    let prompt = |name: &str| {
        stage(&drawn, name)["system_prompt"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    // Frame 3 attaches the staged frame before it.
    let third = prompt("load_walk_left_3");
    assert!(
        third.contains(
            " Say in the brief that .pw-animation/previous.png is the picture as it is now, \
             enlarged 21 times: each square is one pixel of the real picture, so keep the \
             squares' grid."
        ),
        "{third}"
    );
    // Frame 4 attaches frame 3 as the run drew it; the staged one is only
    // its fallback, said only if that is what it attaches.
    let fourth = prompt("load_walk_left_4");
    assert!(!fourth.contains(" Say in the brief that"), "{fourth}");
    assert!(
        fourth.contains(
            " If the frame before you attach is .pw-animation/previous.png, say in the brief \
             that .pw-animation/previous.png is the picture as it is now, enlarged 21 times"
        ),
        "{fourth}"
    );
}

#[test]
fn a_remake_whose_seed_could_not_be_written_never_says_it_is_enlarged() {
    let (root, copy) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let knight = knight(root.path());
    let mut ask = walk();
    ask.frame = Some(2);
    let aimed = (&catalog(), Some(&knight.key()), Some(&knight));
    // The frame before can't be written: a folder is in its place.
    std::fs::create_dir_all(copy.path().join(STAGING).join(PREVIOUS)).unwrap();
    let at = (root.path(), copy.path());
    let seeded = prepare(&animator("hero"), &asking(Some(ask.clone())), aimed, at);
    let seeded = seeded.unwrap().unwrap();
    assert_eq!(
        seeded.enlarged.keys().collect::<Vec<_>>(),
        [".pw-animation/key.png"]
    );
    let drawn = graph(&artist_graph(), &seeded).unwrap();
    let load = stage(&drawn, "load_walk_2")["system_prompt"]
        .as_str()
        .unwrap();
    assert!(
        load.contains("Say in the brief that .pw-animation/key.png is"),
        "{load}"
    );
    assert!(!load.contains("previous.png is"), "{load}");
    // Nothing can be written: nothing is said to be enlarged anywhere.
    let copy = tempfile::tempdir().unwrap();
    std::fs::write(copy.path().join(STAGING), "in the way").unwrap();
    let at = (root.path(), copy.path());
    let seeded = prepare(&animator("hero"), &asking(Some(ask)), aimed, at);
    let seeded = seeded.unwrap().unwrap();
    assert!(seeded.enlarged.is_empty());
    assert!(!seeded.brief().contains("enlarged"));
    let drawn = graph(&artist_graph(), &seeded).unwrap();
    let load = stage(&drawn, "load_walk_2")["system_prompt"]
        .as_str()
        .unwrap();
    assert!(!load.contains("enlarged"), "{load}");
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
        "load_walk_left_1",
        "keep_walk_left_1",
        "done_walk_left",
        "report",
    ] {
        let model = &stage(&graph, name)["model"];
        assert_eq!(
            model["models"],
            json!(
                polywright_core::capability::roles::table()
                    .entries(polywright_core::capability::roles::Role::Defined)
            ),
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
        "load_walk_left_1",
        "keep_walk_left_1",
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
    assert!(!hides("load_walk_left_1", "task"));
    assert!(hides("keep_walk_left_1", "task") && hides("keep_walk_left_1", "brief"));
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
        "load_walk_left_1",
        "keep_walk_left_1",
        "done_walk_left",
        "keep_key",
        "states",
        "report",
    ] {
        assert_eq!(
            stage(&graph, name)["model"]["models"],
            json!(
                polywright_core::capability::roles::table()
                    .entries(polywright_core::capability::roles::Role::Defined)
            ),
            "{name}"
        );
    }
    assert_eq!(shown(&graph, "load_walk_left_1"), ["task", "conversation"]);
    for name in ["keep_walk_left_1", "done_walk_left", "keep_key"] {
        assert_eq!(shown(&graph, name), ["conversation"], "{name}");
    }
    // The picture stage still sees the brief, the references and its
    // reference frames, and nothing of the task's context.
    let draw = shown(&graph, "draw_walk_left_1");
    assert_eq!(draw, ["artwork", "brief", "reference"]);
}

#[test]
fn a_design_that_declares_no_text_models_plans_on_the_open_role() {
    use polywright_core::capability::roles::{Role, table};
    let open = json!(table().entries(Role::Open));
    let mut design = artist_graph();
    design["stages"][0]["model"] = json!({"effort": "high"});
    let planned = graph(&design, &job(KeyPose::Draw)).unwrap();
    assert_eq!(stage(&planned, "plan")["model"]["models"], open);
    assert_eq!(stage(&planned, "plan")["model"]["effort"], "high");
    design["stages"][0]["model"] = json!({"models": [], "effort": "low"});
    let planned = graph(&design, &job(KeyPose::Draw)).unwrap();
    assert_eq!(stage(&planned, "plan")["model"]["models"], open);
}

#[test]
fn a_remake_s_graph_is_as_it_was_before_changes_were_drawn() {
    // Written from `main` before a change had a graph of its own: a
    // remake's steps, gates and words are the same to the byte.
    let mut partial = job(KeyPose::Keep);
    partial.states[0].frames = vec![2, 3];
    let fixtures = [
        (
            "draw",
            job(KeyPose::Draw),
            include_str!("../tests/fixtures/remake_graphs/draw.json"),
        ),
        (
            "keep",
            job(KeyPose::Keep),
            include_str!("../tests/fixtures/remake_graphs/keep.json"),
        ),
        (
            "partial",
            partial,
            include_str!("../tests/fixtures/remake_graphs/partial.json"),
        ),
    ];
    for (name, job, written) in fixtures {
        let built = graph(&artist_graph(), &job).unwrap();
        let written: Value = serde_json::from_str(written).unwrap();
        assert_eq!(built, written, "{name}");
        assert_eq!(
            serde_json::to_string_pretty(&built).unwrap(),
            serde_json::to_string_pretty(&written).unwrap(),
            "{name}"
        );
    }
}

#[test]
fn the_plan_is_told_the_background_color_polywright_chose() {
    let mut job = job(KeyPose::Draw);
    job.backdrop = "magenta (#FF00FF)".to_owned();
    let graph = graph(&artist_graph(), &job).unwrap();
    let plan = stage(&graph, "plan")["system_prompt"].as_str().unwrap();
    assert!(
        plan.contains(
            "on a plain flat magenta (#FF00FF) background (say that color and its code in the \
             brief: no part of the subject uses it, and nothing is drawn around the subject, no \
             outline, glow, halo or shadow), in the project's style"
        ),
        "{plan}"
    );
}
