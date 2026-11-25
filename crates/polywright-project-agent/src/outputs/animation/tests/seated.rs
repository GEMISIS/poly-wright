//! A run's frames seated together as they land, and what measuring them
//! finds.

use std::io::Cursor;

use image::{ImageFormat, Rgba, RgbaImage};
use polywright_core::kind::KindDef;

use super::*;
use crate::mend::{Failure, Repair, RepairDiff};

/// A 16 pixel white picture with a red box at each of `boxes` (left, top,
/// width, height), as PNG.
fn picture(boxes: &[(u32, u32, u32, u32)]) -> Vec<u8> {
    let mut pixels = RgbaImage::from_pixel(16, 16, Rgba([255, 255, 255, 255]));
    for &(left, top, width, height) in boxes {
        for (x, y) in (top..top + height).flat_map(|y| (left..left + width).map(move |x| (x, y))) {
            pixels.put_pixel(x, y, Rgba([200, 30, 30, 255]));
        }
    }
    // Each picture a model draws is its own pose: a dark mark two pixels
    // across stands in another place on the subject each time a test
    // draws one, so no two it draws one after the other are the same
    // picture, or the same file.
    thread_local! {
        static POSE: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    }
    let pose = POSE.replace(POSE.get() + 1);
    let (left, top) = (4 + (pose % 4) * 2, 4 + (pose / 4 % 4) * 2);
    for (x, y) in (0..2).flat_map(|y| (0..2).map(move |x| (left + x, top + y))) {
        pixels.put_pixel(x, y, Rgba([40, 20, 20, 255]));
    }
    pixels.put_pixel(15, 15, Rgba([255, 255, 255 - (pose / 16 % 8) as u8, 255]));
    let mut out = Cursor::new(Vec::new());
    pixels.write_to(&mut out, ImageFormat::Png).unwrap();
    out.into_inner()
}

/// The subject as the key pose has it: 8 by 8 in the picture's middle.
fn standing() -> Vec<u8> {
    picture(&[(4, 4, 8, 8)])
}

fn landed(unit: &Unit, record: &TaskRecord) -> (crate::outputs::Kept, TaskResult) {
    let mut result = TaskResult::default();
    let kept = unit
        .service
        .keep_outputs(record, &TaskStatus::Succeeded, &mut result);
    (kept, result)
}

fn knight_frames(dir: &Path) -> Animation {
    let knight = made(dir).load_item(&key("hero/knight")).unwrap().unwrap();
    files::read(dir, &knight, "sprite", &spec("hero"))
}

/// How many pixels of `frame` are drawn.
fn drawn_in(frame: &RgbaImage) -> usize {
    frame.pixels().filter(|pixel| pixel[3] > 0).count()
}

#[test]
fn a_frame_drawn_too_large_is_a_finding_and_a_part_standing_apart_is_removed() {
    let (unit, dir) = rig();
    stage(
        &dir,
        &[
            ("key.png", standing()),
            ("idle-1.png", standing()),
            // The subject nearly fills its picture: far larger than the
            // key pose's.
            ("idle-2.png", picture(&[(1, 1, 14, 14)])),
            ("walk-1.png", standing()),
            // A second blob beside the subject.
            ("walk-2.png", picture(&[(4, 4, 8, 8), (14, 1, 2, 2)])),
            ("walk-3.png", standing()),
        ],
    );
    let (kept, result) = landed(&unit, &record(job("hero", &whole()), Some("hero/knight")));
    // The frame is kept, fitted on its own, and found: its repair draws
    // it again, alone.
    let found: Vec<&str> = kept.checked.findings[0]
        .errors
        .iter()
        .map(|error| error.pointer.as_str())
        .collect();
    assert_eq!(found, ["/drawn/frames/idle/2"]);
    assert!(kept.checked.sound.is_empty());
    assert!(
        says(
            &result.notes,
            "idle frame 2 is 1.8 times too large for its cell"
        ),
        "{:?}",
        result.notes
    );
    assert!(
        kept.lines[0].ends_with("so its agent is repairing it."),
        "{:?}",
        kept.lines
    );
    assert!(says(
        &result.notes,
        ".pw-animation/walk-2.png had a part standing apart from its subject, which was removed."
    ));
    // Every frame of the key pose's size fills its cell as the key pose
    // does, the one with the blob too.
    let read = knight_frames(&dir);
    let filled: Vec<usize> = read.states[1].frames.iter().map(drawn_in).collect();
    assert_eq!(filled, [16, 16, 16]);
    assert_eq!(drawn_in(read.key.as_ref().unwrap()), 16);
}

#[test]
fn a_frame_too_large_in_a_state_that_plays_once_is_only_said() {
    let (unit, dir) = rig();
    let burst: KindDef = toml::from_str(
        r#"
id = "bomb"
name = "Bomb"
[[parts]]
name = "sprite"
accepts = ["image/*"]
contract = "sprite_animation@1"
[parts.spec]
frame_size = "4x4"
states = [{ name = "burst", frames = 2, loop = false }]
"#,
    )
    .unwrap();
    unit.rig.store.inner.save_kind(&burst).unwrap();
    let spec = burst.parts[0].animation().unwrap();
    let job = AnimationJob::plan((&kind("bomb"), "sprite"), &spec, &whole(), None).unwrap();
    stage(
        &dir,
        &[
            ("key.png", standing()),
            ("burst-1.png", standing()),
            ("burst-2.png", picture(&[(1, 1, 14, 14)])),
        ],
    );
    let (kept, result) = landed(&unit, &record(job, Some("bomb/big")));
    assert_eq!(kept.checked.findings, []);
    assert_eq!(kept.checked.sound, [(key("bomb/big"), "sprite".to_owned())]);
    assert!(
        says(
            &result.notes,
            ".pw-animation/burst-2.png was drawn 1.8 times too large for its cell at the size \
             the others keep, so it was scaled down on its own."
        ),
        "{:?}",
        result.notes
    );
}

/// The knight's sprite on the repairs ledger, its last attempt found
/// lacking at `checks`.
fn on_ledger(unit: &Unit, checks: &[&str]) {
    let diffs = checks
        .iter()
        .map(|check| RepairDiff {
            check: (*check).to_owned(),
            expected: "one size".to_owned(),
            found: "idle frame 2 was too large".to_owned(),
            repair_hint: "draw idle frame 2 again".to_owned(),
            file: None,
            params: Vec::new(),
            off: None,
        })
        .collect();
    unit.service.repairs().put(Repair {
        item: key("hero/knight"),
        slot: "sprite".to_owned(),
        agent: "animator".to_owned(),
        asked: "Animate a knight".to_owned(),
        failures: vec![Failure {
            task: TaskId("task_0".to_owned()),
            diffs,
            late: false,
        }],
        repairs: Vec::new(),
        running: false,
        sha256: None,
        exhausted: false,
        conversation: None,
    });
}

/// The repair of the knight's `redo` frames, planned from its index in
/// the copy at `dir`.
fn repair_of(dir: &Path, redo: &[(&str, u32)]) -> TaskRecord {
    let knight = made(dir).load_item(&key("hero/knight")).unwrap().unwrap();
    let (_, index) = files::load_index(dir, &knight, "sprite").unwrap();
    let ask = AnimationAsk {
        redo: redo
            .iter()
            .map(|(state, n)| ((*state).to_owned(), *n))
            .collect(),
        ..whole()
    };
    let job = AnimationJob::plan((&kind("hero"), "sprite"), &spec("hero"), &ask, Some(&index));
    let mut record = record(job.unwrap(), Some("hero/knight"));
    let plan = record
        .landing
        .as_mut()
        .and_then(|landing| landing.items.as_mut());
    plan.unwrap().repairing = Some("Animate a knight".to_owned());
    record
}

#[test]
fn a_repair_that_leaves_a_frame_found_wrong_undrawn_finds_it_again_and_one_that_draws_it_holds() {
    let (unit, dir) = rig();
    let all = [
        "key.png",
        "idle-1.png",
        "idle-2.png",
        "walk-1.png",
        "walk-2.png",
        "walk-3.png",
    ];
    let files: Vec<(&str, Vec<u8>)> = all.iter().map(|name| (*name, standing())).collect();
    stage(&dir, &files);
    let (kept, _) = landed(&unit, &record(job("hero", &whole()), Some("hero/knight")));
    assert_eq!(kept.checked.findings, []);
    // A repair of nothing on the ledger carries nothing.
    stage(&dir, &[("walk-1.png", standing())]);
    let (kept, _) = landed(&unit, &repair_of(&dir, &[("walk", 1)]));
    assert_eq!(kept.checked.findings, []);
    // The ledger says idle frame 2 was too large. Its repair plans it and
    // a walk frame, and hands back the walk frame alone: the idle frame is
    // as it was, and found again as it was said.
    on_ledger(
        &unit,
        &[
            "sprite_animation@1 /drawn/frames/idle/2",
            "sprite_animation@1 /states",
        ],
    );
    stage(&dir, &[("walk-1.png", standing())]);
    let (kept, result) = landed(&unit, &repair_of(&dir, &[("idle", 2), ("walk", 1)]));
    let errors = &kept.checked.findings[0].errors;
    assert_eq!(
        errors.as_slice(),
        [ContractError::new(
            "/drawn/frames/idle/2",
            "one size",
            "idle frame 2 was too large"
        )
        .fix("draw idle frame 2 again")]
    );
    assert!(says(&result.notes, "No idle frame was drawn"));
    // Drawn again as the key pose is, it holds, at the size of the frame
    // it replaces, whatever room the model left about it.
    stage(&dir, &[("idle-2.png", standing())]);
    let (kept, _) = landed(&unit, &repair_of(&dir, &[("idle", 2)]));
    assert_eq!(kept.checked.findings, []);
    assert_eq!(
        kept.checked.sound,
        [(key("hero/knight"), "sprite".to_owned())]
    );
    let read = knight_frames(&dir);
    assert_eq!(drawn_in(&read.states[0].frames[1]), 16);
}

#[test]
fn frames_kept_on_their_background_are_each_scaled_whole() {
    let (unit, dir) = rig();
    let flag: KindDef = toml::from_str(
        r#"
id = "flag"
name = "Flag"
[[parts]]
name = "sprite"
accepts = ["image/*"]
contract = "sprite_animation@1"
[parts.spec]
alpha = false
frame_size = "4x4"
states = [{ name = "wave", frames = 2 }]
"#,
    )
    .unwrap();
    unit.rig.store.inner.save_kind(&flag).unwrap();
    let spec = flag.parts[0].animation().unwrap();
    let job = AnimationJob::plan((&kind("flag"), "sprite"), &spec, &whole(), None).unwrap();
    stage(
        &dir,
        &[
            ("key.png", standing()),
            ("wave-1.png", standing()),
            ("wave-2.png", picture(&[(1, 1, 14, 14)])),
        ],
    );
    let (kept, _) = landed(&unit, &record(job, Some("flag/red")));
    assert_eq!(kept.checked.findings, []);
    // Nothing is cut out of a background, so nothing is measured: every
    // pixel of every frame is drawn.
    let flag = made(&dir).load_item(&key("flag/red")).unwrap().unwrap();
    let read = files::read(&dir, &flag, "sprite", &spec);
    let filled: Vec<usize> = read.states[0].frames.iter().map(drawn_in).collect();
    assert_eq!(filled, [16, 16]);
}

/// The subject standing, in pose `pose` (where its dark mark is), in a
/// file of its own.
fn posed(pose: u32) -> Vec<u8> {
    let mut pixels = RgbaImage::from_pixel(16, 16, Rgba([255, 255, 255, 255]));
    for (x, y) in (4..12).flat_map(|y| (4..12).map(move |x| (x, y))) {
        pixels.put_pixel(x, y, Rgba([200, 30, 30, 255]));
    }
    let (left, top) = (4 + (pose % 4) * 2, 4 + (pose / 4 % 4) * 2);
    for (x, y) in (0..2).flat_map(|y| (0..2).map(move |x| (left + x, top + y))) {
        pixels.put_pixel(x, y, Rgba([40, 20, 20, 255]));
    }
    // One pixel of the background a shade off, so no two files are the
    // same file though their pictures are the same picture.
    static FILE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
    let which = FILE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    pixels.put_pixel(15, 15, Rgba([255, 255, 255 - which % 8, 255]));
    let mut out = Cursor::new(Vec::new());
    pixels.write_to(&mut out, ImageFormat::Png).unwrap();
    out.into_inner()
}

#[test]
fn a_frame_of_a_looping_state_that_is_the_one_before_again_is_found() {
    let (unit, dir) = rig();
    stage(
        &dir,
        &[
            ("key.png", posed(0)),
            ("idle-1.png", posed(1)),
            // The pose before, drawn again in a file of its own.
            ("idle-2.png", posed(1)),
            ("walk-1.png", posed(2)),
            ("walk-2.png", posed(3)),
            ("walk-3.png", posed(3)),
        ],
    );
    let (kept, result) = landed(&unit, &record(job("hero", &whole()), Some("hero/knight")));
    let found: Vec<(&str, &str)> = kept.checked.findings[0]
        .errors
        .iter()
        .map(|error| (error.pointer.as_str(), error.actual.as_str()))
        .collect();
    assert_eq!(
        found,
        [
            (
                "/drawn/frames/idle/2",
                "idle frame 2 is the same picture as frame 1"
            ),
            (
                "/drawn/frames/walk/3",
                "walk frame 3 is the same picture as frame 2"
            ),
        ]
    );
    assert!(
        says(
            &result.notes,
            "a frame that moves on from the one before it"
        ),
        "{:?}",
        result.notes
    );
    // Both frames are kept all the same: the repair builds on them.
    assert_eq!(counts(&knight_frames(&dir)), [("idle", 2), ("walk", 3)]);
    // The repair draws idle frame 2 again and leaves the walk as it is:
    // the idle holds now. Only what a run draws is measured, and with
    // nothing on the repairs ledger here, nothing is carried from before.
    stage(&dir, &[("idle-2.png", posed(5))]);
    let (kept, _) = landed(&unit, &repair_of(&dir, &[("idle", 2)]));
    assert_eq!(kept.checked.findings, []);
}

#[test]
fn a_state_that_plays_once_may_hold_a_pose() {
    let (unit, dir) = rig();
    let fall: KindDef = toml::from_str(
        r#"
id = "rock"
name = "Rock"
[[parts]]
name = "sprite"
accepts = ["image/*"]
contract = "sprite_animation@1"
[parts.spec]
frame_size = "4x4"
states = [{ name = "fall", frames = 2, loop = false }]
"#,
    )
    .unwrap();
    unit.rig.store.inner.save_kind(&fall).unwrap();
    let spec = fall.parts[0].animation().unwrap();
    let job = AnimationJob::plan((&kind("rock"), "sprite"), &spec, &whole(), None).unwrap();
    stage(
        &dir,
        &[
            ("key.png", posed(0)),
            ("fall-1.png", posed(1)),
            ("fall-2.png", posed(1)),
        ],
    );
    let (kept, _) = landed(&unit, &record(job, Some("rock/grey")));
    assert_eq!(kept.checked.findings, []);
    assert_eq!(
        kept.checked.sound,
        [(key("rock/grey"), "sprite".to_owned())]
    );
}

/// The knight's sprite on the repairs ledger, its last attempt found
/// wrong by the review of its pictures, at walk frame 2.
fn reviewed_on_ledger(unit: &Unit) {
    on_ledger(unit, &["sprite_animation@1 /drawn/frames/walk/2"]);
    let mut held = unit
        .service
        .repairs()
        .get(&key("hero/knight"), "sprite")
        .unwrap();
    held.failures[0].diffs[0].expected = crate::sheet_look::REVIEWED.to_owned();
    unit.service.repairs().put(held);
}

fn review(problems: serde_json::Value) -> Step {
    let answer = serde_json::json!({ "problems": problems });
    calls(vec![call(
        "review",
        crate::sheet_look::SUBMIT_REVIEW,
        answer,
    )])
}

#[test]
fn frames_measured_wrong_are_reviewed_by_eye_and_so_is_the_repair_of_what_a_review_found() {
    let (unit, dir) = rig();
    stage(
        &dir,
        &[
            ("key.png", standing()),
            ("idle-1.png", standing()),
            ("idle-2.png", picture(&[(1, 1, 14, 14)])),
            ("walk-1.png", standing()),
            ("walk-2.png", standing()),
            ("walk-3.png", standing()),
        ],
    );
    // Measuring finds idle frame 2 too large, so every frame is shown to
    // a model that reads pictures: it finds walk frame 2 wrong too, the
    // fourth picture of the five.
    unit.rig.reasoner.push(review(serde_json::json!([
        {"picture": 4, "problem": "A second knight stands behind the first; draw one knight."}
    ])));
    let (kept, result) = landed(&unit, &record(job("hero", &whole()), Some("hero/knight")));
    let found: Vec<&str> = kept.checked.findings[0]
        .errors
        .iter()
        .map(|error| error.pointer.as_str())
        .collect();
    assert_eq!(found, ["/drawn/frames/idle/2", "/drawn/frames/walk/2"]);
    assert!(
        !says(&result.notes, "reviewed by eye"),
        "{:?}",
        result.notes
    );
    let asked = unit.rig.reasoner.requests();
    assert_eq!(asked.len(), 1);
    let polywright_backend::TurnItem::User { text, .. } = &asked[0].history[0] else {
        panic!("a user turn");
    };
    assert!(
        text.starts_with("The frames of hero/knight's sprite, an animated sprite"),
        "{text}"
    );
    assert!(text.contains("Animate a knight"), "{text}");
    assert!(text.ends_with("4: walk frame 2\n5: walk frame 3"), "{text}");
    // The repair of what the review found is reviewed again, though
    // measuring finds nothing wrong with it: nothing is, and it holds.
    reviewed_on_ledger(&unit);
    stage(&dir, &[("walk-2.png", standing())]);
    unit.rig.reasoner.push(review(serde_json::json!([])));
    let (kept, _) = landed(&unit, &repair_of(&dir, &[("walk", 2)]));
    assert_eq!(kept.checked.findings, []);
    assert_eq!(
        kept.checked.sound,
        [(key("hero/knight"), "sprite".to_owned())]
    );
    assert_eq!(unit.rig.reasoner.request_count(), 2);
    // A review that can't be had is said, and what was measured stands.
    stage(&dir, &[("walk-2.png", standing())]);
    let (kept, result) = landed(&unit, &repair_of(&dir, &[("walk", 2)]));
    assert_eq!(kept.checked.findings, []);
    assert!(
        says(
            &result.notes,
            "hero/knight's sprite frames weren't reviewed by eye: the model that reads pictures \
             failed:"
        ),
        "{:?}",
        result.notes
    );
    // A sheet nothing was measured wrong in, and no review asked for, is
    // never shown to a model.
    unit.service
        .repairs()
        .release(&key("hero/knight"), "sprite");
    stage(&dir, &[("walk-2.png", standing())]);
    landed(&unit, &repair_of(&dir, &[("walk", 2)]));
    assert_eq!(unit.rig.reasoner.request_count(), 3);
}
