//! Animated parts end to end: fixtures for a hero with an animated sprite
//! and the agent that draws it, and a dispatch running on the frames'
//! graph built from that agent's design.

use polywright_context::testing::Seed;
use std::io::Cursor;

use image::{ImageFormat, Rgba, RgbaImage};
use polywright_backend::tools::DISPATCH_SPECIALIST;
use polywright_core::item::ItemRecord;
use polywright_core::kind::{KindDef, KindRef};
use polywright_core::specialist::ProjectSpecialist;
use polywright_core::store::StateStore;
use serde_json::{Value, json};

use super::kinds::*;
use super::support::*;

/// A hero with an animated sprite (pixel art, kept in `art/heroes`), and a
/// slime whose body wiggles (no picture rules, no layout, a frame folder).
pub(crate) fn animated_kinds() -> Vec<KindDef> {
    [
        r#"
id = "hero"
name = "Hero"
[[parts]]
name = "sprite"
accepts = ["image/*"]
contract = "sprite_animation@1"
[parts.spec]
pixel_art = true
alpha = true
frame_size = "4x4"
states = [{ name = "idle", frames = 2 }, { name = "walk", frames = 3 }]
[layout]
folder = "art/heroes"
file = "{id}/{slot}.{ext}"
"#,
        r#"
id = "slime"
name = "Slime"
fields = { type = "object", properties = { hp = { type = "integer" } }, required = ["hp"] }
[[parts]]
name = "body"
accepts = ["image/*"]
contract = "sprite_animation@1"
[parts.spec]
frame_size = "4x4"
storage = "frames"
states = [{ name = "wiggle", frames = 2 }]
"#,
    ]
    .iter()
    .map(|text| toml::from_str(text).unwrap())
    .collect()
}

/// The knight, a hero, written in the project at `root` with its sprite
/// kept as one sheet beside its index: a key pose, an idle of two frames
/// and a walk of three, every frame `color`. The knight, and its sheet's
/// path.
pub(crate) fn knight_sheet(root: &std::path::Path, color: [u8; 4]) -> (ItemRecord, String) {
    use polywright_core::kind::animation::files::{self, Animation, Strip};
    let catalog = polywright_core::kind::KindCatalog::with_project(animated_kinds()).0;
    let spec = catalog.slot("hero", "sprite").unwrap().animation().unwrap();
    let frame = || RgbaImage::from_pixel(4, 4, Rgba(color));
    let strip = |name: &str, count: usize| Strip {
        name: name.to_owned(),
        fps: None,
        looping: true,
        frames: (0..count).map(|_| frame()).collect(),
    };
    let animation = Animation {
        key: Some(frame()),
        states: vec![strip("idle", 2), strip("walk", 3)],
    };
    let mut knight = item("hero/knight");
    let layout = polywright_core::kind::Layout::new("art/heroes", "{id}/{slot}.{ext}");
    let registry = leviath_core::mime::MimeRegistry::builtin();
    let sprite = ("sprite", &spec);
    files::write(root, &mut knight, sprite, &layout, &animation, &registry).unwrap();
    let sheet = files::picture_part(Some(root), &knight, "sprite", "image/").unwrap();
    let sheet = knight.parts[sheet].path.as_str().to_owned();
    (knight, sheet)
}

/// An agent that draws `kind`'s pictures, designed as the storyboard
/// artist is: a plan, then a picture.
pub(crate) fn animator(kind_id: &str) -> ProjectSpecialist {
    ProjectSpecialist {
        id: format!("{kind_id}-animator"),
        produces: vec![KindRef {
            kind: kind(kind_id),
            slot: None,
        }],
        consumes: Vec::new(),
        ..artist()
    }
}

/// A picture on a white background with a red square in its middle, as an
/// image model draws one, `side` pixels a side, as PNG.
pub(crate) fn drawn(side: u32) -> Vec<u8> {
    // Each picture a model draws is its own: one pixel says which, so no
    // two are the same file, as no two frames drawn are.
    static DRAWN: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
    let which = DRAWN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let mut picture = RgbaImage::from_pixel(side, side, Rgba([255, 255, 255, 255]));
    for x in side / 4..side * 3 / 4 {
        for y in side / 4..side * 3 / 4 {
            picture.put_pixel(x, y, Rgba([200, 30, 30, 255]));
        }
    }
    // And its own pose: a dark mark on the square, an eighth of the
    // picture across, stands in another of the sixteen places it has
    // there each time a test draws one, so no two a test draws one after
    // the other are the same picture once they are kept.
    thread_local! {
        static POSE: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    }
    let pose = POSE.replace(POSE.get() + 1);
    let mark = (side / 8).max(1);
    let places = (side / 2 / mark).max(1);
    let (across, down) = (pose % places, pose / places % places);
    let (left, top) = (side / 4 + across * mark, side / 4 + down * mark);
    for (x, y) in (0..mark).flat_map(|y| (0..mark).map(move |x| (left + x, top + y))) {
        picture.put_pixel(x, y, Rgba([40, 20, 20, 255]));
    }
    picture.put_pixel(side / 2, side / 2, Rgba([200, 30, which, 255]));
    let mut out = Cursor::new(Vec::new());
    picture.write_to(&mut out, ImageFormat::Png).unwrap();
    out.into_inner()
}

/// A rig whose Project Agent dispatches `agent` with `extra` arguments.
fn dispatching(agent: ProjectSpecialist, extra: Value) -> Rig {
    let mut args = json!({
        "specialist": agent.id,
        "title": "Animate the knight",
        "task": "Animate the knight",
        "target": "hero/knight"
    });
    args.as_object_mut()
        .unwrap()
        .extend(extra.as_object().cloned().unwrap());
    let rig = Rig::new(vec![
        calls(vec![call("d", DISPATCH_SPECIALIST, args)]),
        reply("Started."),
    ])
    .settings(polywright_core::settings::UserSettings {
        autonomy: polywright_core::decision::AutonomyLevel::Autonomous,
        ..polywright_core::settings::UserSettings::default()
    });
    for kind in animated_kinds() {
        rig.store.inner.save_kind(&kind).unwrap();
    }
    rig.store.inner.save_specialist(&agent).unwrap();
    rig.backend.inner.on_models(Ok(vec![muse(), brush()]));
    rig
}

fn names(graph: &Value) -> Vec<String> {
    graph["stages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|stage| stage["name"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn an_animated_part_s_agent_runs_on_the_frames_graph() {
    let rig = dispatching(animator("hero"), json!({"animation": {"budget": "cheap"}}));
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Animate the knight");
    h.task_started();
    let request = h.rig.backend.wait_started(1)[0].clone();
    let mut expected: Vec<String> = ["plan", "key_pose", "keep_key", "states"]
        .map(str::to_owned)
        .to_vec();
    for (state, frames) in [("idle", 2), ("walk", 3)] {
        for n in 1..=frames {
            for lead in ["load", "draw", "keep"] {
                expected.push(format!("{lead}_{state}_{n}"));
            }
        }
        expected.push(format!("done_{state}"));
    }
    expected.push("report".to_owned());
    assert_eq!(names(&request.graph), expected);
    // Live run 6: the store's tools in the frame steps were where the keep
    // step wandered off to. Only the plan, the one open step, has them;
    // and Leviath is sent no mark of PolyWright's own.
    let stages = request.graph["stages"].as_array().unwrap();
    for stage in stages {
        let tools = stage["tools"].as_array().cloned().unwrap_or_default();
        let store = tools
            .iter()
            .any(|tool| tool.as_str().unwrap().starts_with("items__"));
        assert_eq!(store, stage["name"] == "plan", "{}", stage["name"]);
        assert!(
            stage.get(crate::context_mcp::OWN_TOOLS).is_none(),
            "{}",
            stage["name"]
        );
    }
    // And Leviath takes the graph as it is sent.
    let mut sent = request.graph.clone();
    sent["layout"]["total_budget_tokens"] = json!(100_000);
    // The fixture's design leaves its regions' budgets out.
    for region in sent["layout"]["regions"].as_array_mut().unwrap() {
        if region.get("budget").is_none() {
            region["budget"] = json!("2%");
        }
    }
    let parsed: leviath_runtime::spec::graph::RunGraph =
        serde_json::from_value(sent).expect("Leviath reads the graph");
    let root = leviath_runtime::spec::issues::SpecPath::root();
    let checked = parsed.validate(&root.field("graph"));
    assert!(checked.is_ok(), "{checked:?}");
    let brief = request
        .context
        .iter()
        .find(|(name, _)| name == "animation")
        .map(|(_, text)| text.clone())
        .unwrap();
    assert!(brief.contains("State walk: frames 1-3 of 3."), "{brief}");
    let declared = request.graph["inputs"]
        .as_array()
        .unwrap()
        .iter()
        .any(|input| input["name"] == "animation");
    assert!(declared);
    h.stop();
}

#[test]
fn a_part_asked_to_be_made_again_is_made_by_its_maker_not_the_editor() {
    // The knight's sprite is there already; asked to make it again, the
    // Project Agent dispatches the animator with target and slot, and the
    // animator runs its whole job, never the media editor.
    let rig = dispatching(animator("hero"), json!({"slot": "sprite"}));
    let (knight, _) = knight_sheet(&rig.project.root, [0, 0, 255, 255]);
    rig.store.inner.save_item(&knight).unwrap();
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Make the knight again from scratch");
    h.task_started();
    let request = h.rig.backend.wait_started(1)[0].clone();
    assert_eq!(request.specialist, "hero-animator");
    let stages = names(&request.graph);
    assert!(stages.iter().any(|stage| stage == "key_pose"), "{stages:?}");
    h.stop();
}

#[test]
fn a_dispatch_hands_the_job_and_leaves_the_animation_s_own_files_out() {
    use polywright_core::kind::animation::job::AnimationAsk;
    let rig = Rig::new(Vec::new());
    with_story(&rig);
    for kind in animated_kinds() {
        rig.store.inner.save_kind(&kind).unwrap();
    }
    rig.store.inner.save_specialist(&animator("hero")).unwrap();
    let root = rig.project.root.clone();
    // The knight has a key pose and a walk already.
    let mut knight = item("hero/knight");
    let mut sheet = Vec::new();
    for (path, bytes) in [
        (
            "art/heroes/knight/sprite.json",
            json!({"frame_size": "4x4", "fps": 8,
            "key": "key.png", "states": [{"name": "walk",
            "frames": [{"file": "w1.png"}, {"file": "w2.png"}]}]})
            .to_string()
            .into_bytes(),
        ),
        ("art/heroes/knight/key.png", drawn(4)),
        ("art/heroes/knight/w1.png", drawn(4)),
        ("art/heroes/knight/w2.png", drawn(4)),
    ] {
        std::fs::create_dir_all(root.join("art/heroes/knight")).unwrap();
        std::fs::write(root.join(path), &bytes).unwrap();
        // The index is JSON, the rest pictures: only a JSON the slice can
        // carry is an index.
        let mime = match path.ends_with(".json") {
            true => "application/json",
            false => "image/png",
        };
        sheet.push(part("sprite", path, mime, &bytes));
    }
    knight.parts = sheet;
    rig.store.inner.save_item(&knight).unwrap();
    let unit = rig.unit();
    let copy = tempfile::tempdir().unwrap();
    let mut args = handing(
        "hero-animator",
        &["hero/knight", "character/mira"],
        Some("hero/knight"),
    );
    args.animation = Some(AnimationAsk {
        state: Some("walk".to_owned()),
        frame: Some(1),
        redraw: None,
        ..AnimationAsk::default()
    });
    let handed = unit
        .service
        .hand_items(&args, &artist_graph(), copy.path())
        .unwrap();
    let attached: Vec<&str> = handed.attachments.iter().map(|a| a.name.as_str()).collect();
    assert_eq!(attached, ["mira.png"]);
    let (name, brief) = handed.animation.clone().unwrap();
    assert_eq!(name, "animation");
    assert!(brief.contains("State walk: frames 1 of 2."), "{brief}");
    assert!(copy.path().join(".pw-animation/previous.png").exists());
    // With no items, the job still goes.
    args.items.clear();
    let bare = unit
        .service
        .hand_items(&args, &artist_graph(), copy.path())
        .unwrap();
    assert!(bare.animation.is_some());
    // An ask for what the animation hasn't stops it.
    let mut wrong = args.clone();
    wrong.animation = Some(AnimationAsk {
        state: Some("fly".to_owned()),
        frame: None,
        redraw: None,
        ..AnimationAsk::default()
    });
    assert!(
        unit.service
            .hand_items(&wrong, &artist_graph(), copy.path())
            .is_err()
    );
    // What can't be read stops the dispatch.
    unit.rig.store.fail.set("load_item");
    assert!(
        unit.service
            .hand_items(&args, &artist_graph(), copy.path())
            .is_err()
    );
    unit.rig.store.fail.set("load_kinds");
    assert!(
        unit.service
            .hand_items(&args, &artist_graph(), copy.path())
            .is_err()
    );
}

#[test]
fn a_design_that_draws_nothing_runs_as_it_is() {
    let mut agent = animator("slime");
    agent.graph["stages"][1]
        .as_object_mut()
        .unwrap()
        .remove("output_routing");
    // Its last stage writes, on a model that makes no pictures.
    agent.graph["stages"][1]["model"] = json!({"models": [{"model": "muse-spark-1.3"}]});
    agent.graph["stages"][1]["output"] = json!({"format": "markdown"});
    let rig = dispatching(agent, json!({"target": "slime/blob"}));
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Animate the knight");
    h.task_started();
    let request = h.rig.backend.wait_started(1)[0].clone();
    assert_eq!(names(&request.graph), ["plan", "draw"]);
    h.stop();
}

/// The Sprite Artist of a real setup drew on its image model in a stage
/// that routed nothing and declared nothing, so no frames graph was built
/// and its pictures never landed: the stage its model draws in is the
/// picture stage all the same.
#[test]
fn a_drawing_stage_that_routes_nothing_still_draws_the_frames() {
    let mut agent = animator("hero");
    let draw = agent.graph["stages"][1].as_object_mut().unwrap();
    draw.remove("output_routing");
    draw.remove("output");
    let rig = dispatching(agent, json!({"animation": {"budget": "cheap"}}));
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Animate the knight");
    h.task_started();
    let request = h.rig.backend.wait_started(1)[0].clone();
    assert_eq!(names(&request.graph)[..3], ["plan", "key_pose", "keep_key"]);
    h.stop();
}
