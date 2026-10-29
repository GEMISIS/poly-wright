use image::{Rgba, RgbaImage};

use super::*;
use crate::kind::animation::files::{Frame, IndexState, Strip};
use crate::kind::{AnimationState, AnimationStorage};

fn state(name: &str, frames: u32) -> AnimationState {
    AnimationState {
        name: name.to_owned(),
        frames,
        looping: true,
        fps: None,
    }
}

fn spec() -> AnimationSpec {
    AnimationSpec {
        frame_size: "32x32".to_owned(),
        fps: 8,
        storage: AnimationStorage::Sheet,
        states: vec![state("idle", 6), state("walk", 3), state("wave", 1)],
    }
}

fn kind() -> KindId {
    KindId::new("hero").unwrap()
}

fn plan(ask: &AnimationAsk, existing: Option<&Index>) -> Result<AnimationJob, String> {
    AnimationJob::plan((&kind(), "sprite"), &spec(), ask, existing)
}

/// An index whose `walk` has `frames` frames, with a key pose or not.
fn index(frames: usize, key: bool) -> Index {
    Index {
        frame_size: "32x32".to_owned(),
        fps: 8,
        storage: AnimationStorage::Sheet,
        sheet: Some("s.png".to_owned()),
        key: key.then(|| "k.png".to_owned()),
        states: vec![IndexState {
            name: "walk".to_owned(),
            fps: None,
            looping: true,
            frames: vec![Frame::Cell { x: 0, y: 0 }; frames],
        }],
    }
}

#[test]
fn a_budget_says_how_many_frames_a_state_gets() {
    assert_eq!(Budget::Full.frames(6), 6);
    assert_eq!(Budget::Cheap.frames(6), 4);
    assert_eq!(Budget::Cheap.frames(3), 3);
    assert_eq!(Budget::Cheap.frames(1), 1);
    assert_eq!(Budget::default(), Budget::Full);
}

#[test]
fn common_states_have_their_poses() {
    let walk = |n, count| pose("walk", n, count).unwrap();
    assert!(walk(1, 2).starts_with("contact"));
    assert!(walk(2, 2).starts_with("passing"));
    // More frames than poses: the motion again.
    assert!(walk(5, 6).starts_with("contact"));
    assert_eq!(pose("wave", 1, 1), None);
}

#[test]
fn a_whole_animation_draws_every_state_from_a_new_key_pose() {
    let ask = AnimationAsk {
        budget: Budget::Cheap,
        ..AnimationAsk::default()
    };
    let job = plan(&ask, None).unwrap();
    assert_eq!(job.key, KeyPose::Draw);
    let counts: Vec<(u32, usize)> = job
        .states
        .iter()
        .map(|s| (s.count, s.frames.len()))
        .collect();
    assert_eq!(counts, [(4, 4), (3, 3), (1, 1)]);
    assert!(job.states.iter().all(StatePlan::whole));
    // wave is no common motion: its poses are the plan's.
    assert!(job.states[2].poses.is_empty());
    assert!(job.ambiguous);
    assert_eq!(job.pictures(), 9);
    let brief = job.brief();
    assert!(brief.contains("every frame is 32x32 pixels.\n"));
    assert!(brief.contains("Key pose: draw it first"));
    assert!(brief.contains("State idle: frames 1-4 of 4."));
    assert!(brief.contains(
        "- frame 1: your pose for this point of the motion; save it as .pw-animation/wave-1.png"
    ));
    assert!(!brief.contains("Redraw it alone"));
}

#[test]
fn a_remake_redraws_the_states_the_part_has_unless_others_are_named() {
    // Live run 7: a frog of idle and hop, remade from its panel with no
    // states named, gained the walk and hit its kind declares for beetles.
    let mut had = index(2, true);
    had.states.insert(
        0,
        IndexState {
            name: "wave".to_owned(),
            ..had.states[0].clone()
        },
    );
    let names = |job: &AnimationJob| -> Vec<String> {
        job.states.iter().map(|state| state.name.clone()).collect()
    };
    let job = plan(&AnimationAsk::default(), Some(&had)).unwrap();
    assert_eq!(names(&job), ["wave", "walk"]);
    // Each at the frames it declares, from a new key pose: a whole remake.
    assert_eq!(job.states[1].frames, [1, 2, 3]);
    assert_eq!(job.key, KeyPose::Draw);
    // States named are drawn instead, whatever the part has.
    let named = AnimationAsk {
        states: vec!["idle".to_owned()],
        ..AnimationAsk::default()
    };
    assert_eq!(names(&plan(&named, Some(&had)).unwrap()), ["idle"]);
    // Completing the part fills in every state declared.
    let missing = AnimationAsk {
        missing: true,
        ..AnimationAsk::default()
    };
    assert_eq!(
        names(&plan(&missing, Some(&had)).unwrap()),
        ["idle", "walk"]
    );
    // An index of no states remakes every state declared.
    had.states.clear();
    assert_eq!(
        names(&plan(&AnimationAsk::default(), Some(&had)).unwrap()),
        ["idle", "walk", "wave"]
    );
}

#[test]
fn a_redraw_is_planned_by_polywright_alone_and_kept_on_its_job() {
    // A dispatch can't say it is a redraw: the field never reads from JSON.
    let said: AnimationAsk =
        serde_json::from_str(r#"{"state": "walk", "redraw": {"of": "task_1"}}"#).unwrap();
    assert_eq!(said.redraw, None);
    let redraw = Redraw {
        of: crate::ids::TaskId("task_1".to_owned()),
        then: vec!["wave".to_owned()],
    };
    let ask = AnimationAsk {
        redraw: Some(redraw.clone()),
        ..said
    };
    let job = plan(&ask, Some(&index(2, true))).unwrap();
    assert_eq!(job.redraw.as_ref(), Some(&redraw));
    // The job keeps it across a restart; one that isn't a redraw says none.
    let json = serde_json::to_string(&job).unwrap();
    assert_eq!(serde_json::from_str::<AnimationJob>(&json).unwrap(), job);
    let plain = plan(&AnimationAsk::default(), None).unwrap();
    assert!(!serde_json::to_string(&plain).unwrap().contains("redraw"));
}

#[test]
fn one_state_keeps_the_key_pose_it_has() {
    let ask = AnimationAsk {
        state: Some("walk".to_owned()),
        ..AnimationAsk::default()
    };
    let mut job = plan(&ask, Some(&index(2, true))).unwrap();
    assert_eq!(job.key, KeyPose::Keep);
    assert_eq!(job.states.len(), 1);
    assert_eq!(job.states[0].frames, [1, 2, 3]);
    assert!(!job.ambiguous);
    job.rules = "pixel art".to_owned();
    let brief = job.brief();
    assert!(brief.contains("32x32 pixels, kept as pixel art."));
    assert!(brief.contains("Key pose: keep the one at .pw-animation/key.png"));
    // With no key pose yet, it is drawn.
    assert_eq!(
        plan(&ask, Some(&index(2, false))).unwrap().key,
        KeyPose::Draw
    );
    assert_eq!(plan(&ask, None).unwrap().key, KeyPose::Draw);
    // A state only the index has keeps its own count.
    let old = AnimationAsk {
        state: Some("walk".to_owned()),
        ..AnimationAsk::default()
    };
    let mut odd = index(2, true);
    odd.states[0].name = "limp".to_owned();
    let limp = AnimationAsk {
        state: Some("limp".to_owned()),
        ..old
    };
    assert_eq!(plan(&limp, Some(&odd)).unwrap().states[0].frames, [1, 2]);
    odd.states[0].frames.clear();
    assert_eq!(plan(&limp, Some(&odd)).unwrap().states[0].frames, [1]);
}

#[test]
fn one_frame_is_redrawn_between_its_neighbours() {
    let ask = AnimationAsk {
        state: Some("walk".to_owned()),
        frame: Some(2),
        budget: Budget::Cheap,
        redraw: None,
        ..AnimationAsk::default()
    };
    // The state has 5 frames now, more than it declares.
    let job = plan(&ask, Some(&index(5, true))).unwrap();
    assert_eq!(job.states[0].frames, [2]);
    assert_eq!(job.states[0].count, 5);
    assert!(!job.states[0].whole());
    assert_eq!(job.pictures(), 1);
    let brief = job.brief();
    assert!(brief.contains("State walk: frames 2 of 5."));
    assert!(brief.contains("Redraw it alone"));
    // Before the state has frames, its declared ones count.
    assert_eq!(plan(&ask, None).unwrap().states[0].count, 3);
}

#[test]
fn an_ask_that_names_nothing_there_is_refused() {
    let named = |state: &str, frame| AnimationAsk {
        state: Some(state.to_owned()),
        frame,
        budget: Budget::Full,
        redraw: None,
        ..AnimationAsk::default()
    };
    assert_eq!(
        plan(&named("fly", None), None).unwrap_err(),
        "the animation has no state \"fly\": its states are idle, walk, wave"
    );
    assert_eq!(
        plan(&named("walk", Some(9)), None).unwrap_err(),
        "walk has frames 1 to 3, so it has no frame 9"
    );
    let frame_alone = AnimationAsk {
        frame: Some(1),
        ..AnimationAsk::default()
    };
    assert!(
        plan(&frame_alone, None)
            .unwrap_err()
            .starts_with("say which state")
    );
}

#[test]
fn staging_files_are_named_and_read_back() {
    assert_eq!(
        AnimationJob::staged("walk-left", 2),
        ".pw-animation/walk-left-2.png"
    );
    assert_eq!(AnimationJob::unstage(".pw-animation/key.png"), Some(None));
    assert_eq!(
        AnimationJob::unstage(".pw-animation/walk-left-2.png"),
        Some(Some(("walk-left".to_owned(), 2)))
    );
    for other in [
        "art/key.png",
        ".pw-animationx/key.png",
        ".pw-animation/walk-0.png",
        ".pw-animation/walk-x.png",
        ".pw-animation/walk.png",
        ".pw-animation/walk-1.gif",
    ] {
        assert_eq!(AnimationJob::unstage(other), None, "{other}");
    }
}

fn frame(value: u8) -> RgbaImage {
    RgbaImage::from_pixel(1, 1, Rgba([value, 0, 0, 255]))
}

#[test]
fn seeds_are_the_kept_key_pose_and_the_frame_before() {
    let animation = Animation {
        key: Some(frame(9)),
        states: vec![Strip {
            name: "walk".to_owned(),
            fps: None,
            looping: true,
            frames: vec![frame(1), frame(2), frame(3)],
        }],
    };
    let ask = |frame| AnimationAsk {
        state: Some("walk".to_owned()),
        frame,
        budget: Budget::Full,
        redraw: None,
        ..AnimationAsk::default()
    };
    let seeded = |frame| {
        let job = plan(&ask(frame), Some(&index(3, true))).unwrap();
        job.seeds(&animation)
    };
    let names = |seeds: Vec<(String, Vec<u8>)>| -> Vec<String> {
        seeds.into_iter().map(|(name, _)| name).collect()
    };
    assert_eq!(names(seeded(None)), [".pw-animation/key.png"]);
    let second = seeded(Some(2));
    assert_eq!(second[1].0, ".pw-animation/previous.png");
    assert_eq!(second[1].1, super::super::files::encode(&frame(1)));
    // Before the first frame, the state's last.
    assert_eq!(seeded(Some(1))[1].1, super::super::files::encode(&frame(3)));
    // A new key pose, and a state of one frame, seed nothing.
    let whole = plan(&AnimationAsk::default(), None).unwrap();
    assert!(whole.seeds(&animation).is_empty());
    let mut lone = animation.clone();
    lone.states[0].frames.truncate(1);
    let job = plan(&ask(Some(1)), Some(&index(1, true))).unwrap();
    assert_eq!(names(job.seeds(&lone)), [".pw-animation/key.png"]);
    let job = plan(&ask(Some(1)), Some(&index(3, false))).unwrap();
    assert!(job.seeds(&Animation::default()).is_empty());
    // The frames a state of one frame lacks are drawn from that one.
    let rest = AnimationAsk {
        state: Some("walk".to_owned()),
        missing: true,
        ..AnimationAsk::default()
    };
    let job = plan(&rest, Some(&index(1, true))).unwrap();
    let seeds = job.seeds(&lone);
    assert_eq!(seeds[1].0, ".pw-animation/previous.png");
    assert_eq!(seeds[1].1, super::super::files::encode(&frame(1)));
    // A state the part has no frame of is no frame to draw from.
    let mut bare = lone.clone();
    bare.states[0].frames.clear();
    assert_eq!(names(job.seeds(&bare)), [".pw-animation/key.png"]);
}

#[test]
fn a_redraw_without_a_key_pose_draws_one_and_says_so() {
    let ask = AnimationAsk {
        state: Some("walk".to_owned()),
        ..AnimationAsk::default()
    };
    let job = plan(&ask, Some(&index(2, false))).unwrap();
    assert_eq!((job.key, job.key_missing), (KeyPose::Draw, true));
    assert!(
        job.brief()
            .contains("Key pose: the part has none, so draw it first")
    );
    let mut kept = plan(&ask, Some(&index(2, true))).unwrap();
    assert!(!kept.key_missing);
    kept.lost_key();
    assert_eq!((kept.key, kept.key_missing), (KeyPose::Draw, true));
    assert!(!plan(&AnimationAsk::default(), None).unwrap().key_missing);
}

#[test]
fn an_item_s_own_states_are_planned_and_the_kind_s_others_are_not() {
    // Live run 6: the frog asked for idle and hop and got a walk too, as
    // the kind declares one list of states for every character.
    let ask = AnimationAsk {
        states: vec!["walk".to_owned(), "idle".to_owned()],
        ..AnimationAsk::default()
    };
    let job = plan(&ask, None).unwrap();
    let names: Vec<&str> = job.states.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["walk", "idle"]);
    assert_eq!((job.key, job.key_missing), (KeyPose::Draw, true));
    // On a part that has a key pose, the other states' frames keep to it.
    assert_eq!(
        plan(&ask, Some(&index(2, true))).unwrap().key,
        KeyPose::Keep
    );
    // A state named alone wins over the list.
    let one = AnimationAsk {
        state: Some("wave".to_owned()),
        ..ask.clone()
    };
    assert_eq!(plan(&one, None).unwrap().states[0].name, "wave");
    let unknown = AnimationAsk {
        states: vec!["idle".to_owned(), "fly".to_owned()],
        ..AnimationAsk::default()
    };
    assert!(
        plan(&unknown, None)
            .unwrap_err()
            .contains("no state \"fly\"")
    );
}

#[test]
fn only_the_frames_a_state_lacks_are_drawn_keeping_the_rest() {
    // Live run 6: the frog's idle came back with 2 of its 4 frames.
    let ask = AnimationAsk {
        state: Some("walk".to_owned()),
        missing: true,
        ..AnimationAsk::default()
    };
    let job = plan(&ask, Some(&index(1, true))).unwrap();
    assert_eq!(job.key, KeyPose::Keep);
    assert_eq!(job.states[0].frames, [2, 3]);
    assert_eq!(job.states[0].count, 3);
    assert!(!job.states[0].whole());
    // A state with no frames is drawn whole; one with them all is left.
    assert_eq!(plan(&ask, None).unwrap().states[0].frames, [1, 2, 3]);
    assert_eq!(
        plan(&ask, Some(&index(3, true))).unwrap_err(),
        "every state asked for already has all its frames"
    );
    let every = AnimationAsk {
        missing: true,
        ..AnimationAsk::default()
    };
    let job = plan(&every, Some(&index(3, true))).unwrap();
    let names: Vec<&str> = job.states.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["idle", "wave"]);
    assert_eq!(job.key, KeyPose::Keep);
    // What a dispatch says it wants reads from JSON.
    let said: AnimationAsk =
        serde_json::from_str(r#"{"states": ["idle"], "missing": true}"#).unwrap();
    assert_eq!((said.states, said.missing), (vec!["idle".to_owned()], true));
    let plain = serde_json::to_string(&AnimationAsk::default()).unwrap();
    assert!(!plain.contains("states") && !plain.contains("missing"));
}
