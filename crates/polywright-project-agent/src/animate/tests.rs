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
        (&catalog(), Some(&knight)),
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
        (&catalog(), Some(&other)),
        at,
    )
    .unwrap()
    .unwrap();
    assert_eq!((whole.key, whole.budget), (KeyPose::Draw, Budget::Full));
    // A kind with no picture rules says none.
    let slime = prepare(&animator("slime"), &asking(None), (&catalog(), None), at)
        .unwrap()
        .unwrap();
    assert_eq!(slime.rules, "");
    // An agent that makes nothing animated has no job, and a wrong ask is
    // refused.
    assert_eq!(
        prepare(&artist(), &asking(None), (&catalog(), None), at),
        Ok(None)
    );
    let mut wrong = walk();
    wrong.state = Some("fly".to_owned());
    assert!(
        prepare(
            &animator("hero"),
            &asking(Some(wrong)),
            (&catalog(), None),
            at
        )
        .is_err()
    );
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
            "draw_walk_left",
            "keep_walk_left",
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
    assert_eq!(stage(&graph, "plan")["clarity"], "by_task");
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
    let worker = stage(&graph, "draw_walk_left");
    assert_eq!(worker["allow_as_worker"], true);
    assert!(
        !worker["hide"]
            .as_array()
            .unwrap()
            .contains(&json!("reference"))
    );
    let fan = &stage(&graph, "states")["mode"]["fan_out"];
    assert_eq!(fan["workers_available"][0]["stage"], "draw_walk_left");
    assert_eq!(fan["max_items"], 1);
    assert!(
        stage(&graph, "keep_walk_left")["system_prompt"]
            .as_str()
            .unwrap()
            .contains(".pw-animation/walk-left-1.png, .pw-animation/walk-left-2.png")
    );
    let gate = &graph["edges"]
        .as_array()
        .unwrap()
        .iter()
        .find(|edge| edge["to"] == "keep_walk_left")
        .unwrap()["gate"];
    assert_eq!(
        gate["require_region_entries"],
        json!({"region": "frames", "at_least": 3})
    );
    assert!(edges(&graph).contains(&("plan".to_owned(), "key_pose".to_owned())));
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
fn a_design_without_a_text_stage_plans_on_muse_and_one_without_pictures_has_no_graph() {
    let mut design = artist_graph();
    design["stages"].as_array_mut().unwrap().remove(0);
    let graph = graph(&design, &job(KeyPose::Draw)).unwrap();
    assert_eq!(
        stage(&graph, "plan")["model"],
        json!({"models": [{"model": MUSE}], "allow_user_default": false})
    );
    design["stages"][0]
        .as_object_mut()
        .unwrap()
        .remove("output_routing");
    assert_eq!(super::graph(&design, &job(KeyPose::Draw)), None);
    assert_eq!(super::graph(&json!({}), &job(KeyPose::Draw)), None);
}
