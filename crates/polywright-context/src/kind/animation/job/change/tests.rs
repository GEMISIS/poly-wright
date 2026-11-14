use image::{Rgba, RgbaImage};

use super::*;
use crate::kind::animation::files::{Frame, IndexState, Strip, encode};
use crate::kind::animation::job::Seed;
use crate::kind::{AnimationState, AnimationStorage};

fn spec() -> AnimationSpec {
    let state = |name: &str, frames| AnimationState {
        name: name.to_owned(),
        frames,
        looping: true,
        fps: None,
    };
    AnimationSpec {
        frame_size: "32x32".to_owned(),
        fps: 8,
        storage: AnimationStorage::Sheet,
        // The kind declares six idle frames and a wave the part never had.
        states: vec![state("idle", 6), state("walk", 3), state("wave", 1)],
    }
}

/// A state of the index with `frames` frames.
fn had(name: &str, frames: usize) -> IndexState {
    IndexState {
        name: name.to_owned(),
        fps: None,
        looping: true,
        frames: vec![Frame::Cell { x: 0, y: 0 }; frames],
    }
}

/// An index of an idle of four frames (fewer than declared) and a walk
/// of three, with a key pose or not.
fn index(key: bool) -> Index {
    Index {
        frame_size: "32x32".to_owned(),
        fps: 8,
        storage: AnimationStorage::Sheet,
        sheet: Some("s.png".to_owned()),
        key: key.then(|| "k.png".to_owned()),
        states: vec![had("idle", 4), had("walk", 3)],
    }
}

fn change(state: Option<&str>, frame: Option<u32>) -> AnimationAsk {
    AnimationAsk {
        state: state.map(str::to_owned),
        frame,
        change: true,
        ..AnimationAsk::default()
    }
}

fn plan(ask: &AnimationAsk, existing: Option<&Index>) -> Result<AnimationJob, String> {
    let kind = KindId::new("hero").unwrap();
    AnimationJob::plan((&kind, "sprite"), &spec(), ask, existing)
}

/// The states a job draws, each with its frames.
fn drawn(job: &AnimationJob) -> Vec<(String, Vec<u32>, u32)> {
    let states = job.states.iter();
    states
        .map(|state| (state.name.clone(), state.frames.clone(), state.count))
        .collect()
}

#[test]
fn a_change_draws_the_states_and_frames_the_part_has_from_its_own_key_pose() {
    let job = plan(&change(None, None), Some(&index(true))).unwrap();
    // The frames it has, not the six idle frames its kind declares, and
    // no wave it never had.
    assert_eq!(
        drawn(&job),
        [
            ("idle".to_owned(), vec![1, 2, 3, 4], 4),
            ("walk".to_owned(), vec![1, 2, 3], 3)
        ]
    );
    assert!(job.change);
    // The key pose is redrawn first, from the one it has; no pose is
    // planned again, so nothing is open work.
    assert_eq!((job.key, job.key_missing), (KeyPose::Draw, false));
    assert!(job.keyed());
    assert!(job.states.iter().all(|state| state.poses.is_empty()));
    assert!(!job.ambiguous);
    assert_eq!(job.pictures(), 8);
    let brief = job.brief();
    assert!(
        brief.contains(
            "Key pose: redraw the one at .pw-animation/old/key.png first, with the change, then \
             save it as .pw-animation/key.png."
        ),
        "{brief}"
    );
    assert!(
        brief.contains(
            "- frame 2: as it is at .pw-animation/old/walk-2.png, the same pose, size and \
             place, with the change; save it as .pw-animation/walk-2.png"
        ),
        "{brief}"
    );
    assert!(brief.contains("State idle: frames 1-4 of 4."), "{brief}");
    assert!(!brief.contains("previous"), "{brief}");
    // It keeps across a restart; a job that is no change says nothing.
    let json = serde_json::to_string(&job).unwrap();
    assert_eq!(serde_json::from_str::<AnimationJob>(&json).unwrap(), job);
    let remake = plan(&AnimationAsk::default(), Some(&index(true))).unwrap();
    assert!(!serde_json::to_string(&remake).unwrap().contains("change"));
    // And a dispatch asks for it in JSON.
    let said: AnimationAsk = serde_json::from_str(r#"{"change": true}"#).unwrap();
    assert!(said.change);
    assert!(
        !serde_json::to_string(&AnimationAsk::default())
            .unwrap()
            .contains("change")
    );
}

#[test]
fn a_change_narrowed_to_a_state_or_a_frame_keeps_the_rest_and_the_key_pose() {
    let job = plan(&change(Some("walk"), None), Some(&index(true))).unwrap();
    assert_eq!(drawn(&job), [("walk".to_owned(), vec![1, 2, 3], 3)]);
    assert_eq!(job.key, KeyPose::Keep);
    assert_eq!(job.pictures(), 3);
    assert!(
        job.brief()
            .contains("Key pose: keep the one at .pw-animation/key.png as it is")
    );
    let one = plan(&change(Some("idle"), Some(4)), Some(&index(true))).unwrap();
    assert_eq!(drawn(&one), [("idle".to_owned(), vec![4], 4)]);
    assert_eq!(one.pictures(), 1);
    // Several states by name.
    let both = AnimationAsk {
        states: vec!["walk".to_owned(), "idle".to_owned()],
        ..change(None, None)
    };
    assert_eq!(plan(&both, Some(&index(true))).unwrap().states.len(), 2);
}

#[test]
fn a_part_with_no_key_pose_has_its_new_one_drawn_from_its_first_frame() {
    let job = plan(&change(None, None), Some(&index(false))).unwrap();
    assert_eq!((job.key, job.key_missing), (KeyPose::Draw, true));
    assert!(
        job.brief().contains(
            "Key pose: redraw the part's first frame (it has no key pose) at \
             .pw-animation/old/key.png first"
        ),
        "{}",
        job.brief()
    );
    // Narrowed, each frame is drawn from its own alone.
    let job = plan(&change(Some("walk"), None), Some(&index(false))).unwrap();
    assert_eq!((job.key, job.key_missing), (KeyPose::Keep, true));
    assert!(!job.keyed());
    assert!(
        job.brief()
            .contains("each frame is redrawn from its own alone")
    );
    // A key pose named but lost is noted, and never drawn from nothing.
    let mut lost = plan(&change(Some("walk"), None), Some(&index(true))).unwrap();
    lost.lost_key();
    assert_eq!((lost.key, lost.key_missing), (KeyPose::Keep, true));
}

#[test]
fn a_change_of_nothing_the_part_has_is_refused() {
    assert_eq!(
        plan(&change(None, None), None).unwrap_err(),
        "the part has no frames to change yet: make it, without `change`"
    );
    let mut empty = index(true);
    empty.states = vec![had("idle", 0)];
    assert!(plan(&change(None, None), Some(&empty)).is_err());
    assert_eq!(
        plan(&change(Some("wave"), None), Some(&index(true))).unwrap_err(),
        "the part has no frames of \"wave\" to change: its states are idle, walk"
    );
    assert_eq!(
        plan(&change(Some("walk"), Some(4)), Some(&index(true))).unwrap_err(),
        "walk has frames 1 to 3, so it has no frame 4"
    );
    assert!(
        plan(&change(None, Some(1)), Some(&index(true)))
            .unwrap_err()
            .starts_with("say which state")
    );
    let both = AnimationAsk {
        missing: true,
        ..change(None, None)
    };
    assert!(
        plan(&both, Some(&index(true)))
            .unwrap_err()
            .contains("ask for one or the other")
    );
}

fn picture(value: u8) -> RgbaImage {
    RgbaImage::from_pixel(1, 1, Rgba([value, 0, 0, 255]))
}

/// The seed of [`picture`] `value`: the copy a model sees, a one pixel
/// picture enlarged to a model's size.
fn seen(value: u8) -> Vec<u8> {
    let by = crate::kind::enlarge::MODEL_SIZE;
    encode(&crate::kind::enlarge::enlarged(&picture(value), by))
}

fn animation(key: bool) -> Animation {
    let strip = |name: &str, values: &[u8]| Strip {
        name: name.to_owned(),
        fps: None,
        looping: true,
        frames: values.iter().map(|value| picture(*value)).collect(),
    };
    Animation {
        key: key.then(|| picture(9)),
        states: vec![strip("idle", &[1, 2, 3, 4]), strip("walk", &[5, 6, 7])],
    }
}

#[test]
fn a_change_seeds_every_frame_it_redraws_under_a_name_never_read_as_drawn() {
    let job = plan(&change(None, None), Some(&index(true))).unwrap();
    let seeds = job.seeds(&animation(true));
    let names: Vec<&str> = seeds.iter().map(|seed| seed.path.as_str()).collect();
    assert_eq!(
        names,
        [
            ".pw-animation/old/key.png",
            ".pw-animation/old/idle-1.png",
            ".pw-animation/old/idle-2.png",
            ".pw-animation/old/idle-3.png",
            ".pw-animation/old/idle-4.png",
            ".pw-animation/old/walk-1.png",
            ".pw-animation/old/walk-2.png",
            ".pw-animation/old/walk-3.png",
        ]
    );
    // Each is the picture the part has in that place.
    assert_eq!(seeds[0].bytes, seen(9));
    assert_eq!(seeds[6].bytes, seen(6));
    // None is ever read back as a picture the run drew.
    for Seed { path: name, .. } in &seeds {
        assert_eq!(AnimationJob::unstage(name), None, "{name}");
    }
    // With no key pose, the first frame stands in for it.
    let keyless = plan(&change(None, None), Some(&index(false))).unwrap();
    let seeds = keyless.seeds(&animation(false));
    assert_eq!(
        (seeds[0].path.clone(), seeds[0].bytes.clone()),
        (AnimationJob::had_key(), seen(1))
    );
    // Narrowed: the key pose kept where the run reads it, and the frames
    // asked for alone; a frame the part's files lack is no seed.
    let one = plan(&change(Some("walk"), Some(2)), Some(&index(true))).unwrap();
    let names =
        |seeds: Vec<Seed>| -> Vec<String> { seeds.into_iter().map(|seed| seed.path).collect() };
    assert_eq!(
        names(one.seeds(&animation(true))),
        [".pw-animation/key.png", ".pw-animation/old/walk-2.png"]
    );
    assert!(one.seeds(&Animation::default()).is_empty());
}

#[test]
fn the_brief_says_of_the_key_pose_only_what_the_job_has() {
    let ends = |job: &AnimationJob| {
        let brief = job.brief();
        brief.lines().last().unwrap_or_default().to_owned()
    };
    // A key pose this run redraws has the change.
    let redrawn = plan(&change(None, None), Some(&index(true))).unwrap();
    assert_eq!(
        ends(&redrawn),
        "Draw each frame from the frame it has and the new key pose, which has the change, on \
         the same plain background, so the frames still play as they did. Never a sheet or \
         several frames in one picture."
    );
    // A kept one is the part's look as it stands: the task wins.
    let kept = plan(&change(Some("walk"), None), Some(&index(true))).unwrap();
    assert!(
        ends(&kept).starts_with(
            "Draw each frame from the frame it has, in the look of the key pose as the part has \
             it (its subject, colors and style); the change is what `task` says, and where the \
             two differ, `task` wins."
        ),
        "{}",
        ends(&kept)
    );
    assert!(!kept.brief().contains("has the change"));
    // With none, none is named.
    let none = plan(&change(Some("walk"), None), Some(&index(false))).unwrap();
    assert_eq!(
        ends(&none),
        "Draw each frame from the frame it has alone, on the same plain background, so the \
         frames still play as they did. Never a sheet or several frames in one picture."
    );
}

/// A picture of `size` pixels a side whose every pixel is its own colour,
/// told apart by `value`.
fn small(value: u8, size: u32) -> RgbaImage {
    RgbaImage::from_fn(size, size, |x, y| {
        Rgba([value, (x * 5) as u8, (y * 5) as u8, 255])
    })
}

/// A part whose key pose is `key` pixels a side and whose frames are 48,
/// as live run 11's.
fn sized(key: u32) -> Animation {
    let strip = |name: &str, values: &[u8]| Strip {
        name: name.to_owned(),
        fps: None,
        looping: true,
        frames: values.iter().map(|value| small(*value, 48)).collect(),
    };
    Animation {
        key: Some(small(9, key)),
        states: vec![strip("idle", &[1, 2, 3, 4]), strip("walk", &[5, 6, 7])],
    }
}

/// A seed's picture.
fn decoded(seed: &Seed) -> RgbaImage {
    image::load_from_memory(&seed.bytes).unwrap().to_rgba8()
}

#[test]
fn a_32_pixel_key_pose_beside_48_pixel_frames_is_each_enlarged_by_its_own_factor() {
    let animation = sized(32);
    let before = animation.clone();
    let mut job = plan(&change(None, None), Some(&index(true))).unwrap();
    let seeds = job.seeds(&animation);
    // The key pose 1024 / 32 times, each frame 1024 / 48: the same size
    // side by side.
    assert_eq!(seeds[0].enlarged, 32);
    let key = decoded(&seeds[0]);
    assert_eq!(key.dimensions(), (1024, 1024));
    assert!(key == crate::kind::enlarge::enlarged(&small(9, 32), 32));
    for seed in &seeds[1..] {
        assert_eq!(seed.enlarged, 21, "{}", seed.path);
        let frame = decoded(seed);
        assert_eq!(frame.dimensions(), (48 * 21, 48 * 21), "{}", seed.path);
        // Each pixel of the frame the part has is a square of its colour.
        assert_eq!(
            *frame.get_pixel(21 * 7 + 20, 21 * 3),
            Rgba([frame.get_pixel(0, 0)[0], 35, 15, 255])
        );
    }
    // The part's own pictures are untouched.
    assert_eq!(animation, before);
    // Nothing is recorded until a seed is written; then each file with its
    // own factor, and the brief names no one number.
    assert!(job.enlarged.is_empty());
    assert!(!job.brief().contains("enlarged"));
    for seed in &seeds {
        job.staged_seed(seed);
    }
    assert_eq!(job.enlarged[&AnimationJob::had_key()], 32);
    assert_eq!(job.enlarged[&AnimationJob::had("walk", 2)], 21);
    assert!(job.brief().contains(
        "are the part's pictures as they are now, each enlarged to about a model's size: each \
         square is one pixel of the real picture. Keep the squares' grid."
    ));
}

#[test]
fn a_key_pose_at_a_model_s_size_is_staged_as_it_is_and_48_pixel_frames_enlarged_21_times() {
    let mut job = plan(&change(None, None), Some(&index(true))).unwrap();
    let seeds = job.seeds(&sized(600));
    assert_eq!(seeds[0].enlarged, 1);
    assert_eq!(seeds[0].bytes, encode(&small(9, 600)));
    assert_eq!(seeds[1].enlarged, 21);
    assert_eq!(decoded(&seeds[1]).dimensions(), (1008, 1008));
    for seed in &seeds {
        job.staged_seed(seed);
    }
    // The key pose is not recorded; the frames' one factor is named.
    assert!(!job.enlarged.contains_key(&AnimationJob::had_key()));
    assert_eq!(job.enlarged.len(), 7);
    assert!(
        job.brief()
            .contains("are the part's pictures as they are now, enlarged 21 times")
    );
}
