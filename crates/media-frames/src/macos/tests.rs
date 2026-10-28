#![forbid(unsafe_code)]

use std::path::Path;
use std::sync::mpsc;
use std::time::Duration;

use super::*;
use crate::tests::fixture;
use crate::{frame_at, probe};

/// The pixel at `(x, y)` of `frame`.
fn at(frame: &Frame, x: u32, y: u32) -> [u8; 4] {
    let start = ((y * frame.width + x) * 4) as usize;
    frame.rgba[start..start + 4].try_into().unwrap()
}

/// Whether `pixel` is mostly `channel` (0 red, 1 green, 2 blue).
fn mostly(pixel: [u8; 4], channel: usize) -> bool {
    pixel[3] == 255
        && pixel[channel] > 180
        && (0..3)
            .filter(|&other| other != channel)
            .all(|other| pixel[other] < 90)
}

#[test]
fn probe_reads_length_and_size() {
    let info = probe(&fixture("red-blue.mp4")).unwrap();
    assert_eq!(
        info,
        VideoInfo {
            duration_ms: 2_000,
            width: 64,
            height: 48
        }
    );
}

#[test]
fn probe_applies_the_track_transform() {
    let info = probe(&fixture("rotated.mp4")).unwrap();
    assert_eq!((info.width, info.height), (48, 64));
}

#[test]
fn frames_are_the_ones_shown_at_the_time_and_upright() {
    let clip = fixture("red-blue.mp4");
    let first = frame_at(&clip, 200, None).unwrap();
    assert_eq!((first.width, first.height), (64, 48));
    assert_eq!(first.rgba.len(), 64 * 48 * 4);
    assert!(mostly(at(&first, 32, 4), 0), "red on top");
    assert!(mostly(at(&first, 32, 44), 1), "green below");
    let later = frame_at(&clip, 1_500, None).unwrap();
    assert!(mostly(at(&later, 32, 24), 2), "blue in the second second");
    let past = frame_at(&clip, 60_000, None).unwrap();
    assert!(mostly(at(&past, 32, 24), 2), "past the end: the last frame");
}

#[test]
fn frames_fit_the_box_asked_for() {
    let clip = fixture("red-blue.mp4");
    let small = frame_at(&clip, 0, Some((32, 32))).unwrap();
    assert_eq!((small.width, small.height), (32, 24));
    let tall = frame_at(&clip, 0, Some((0, 12))).unwrap();
    assert_eq!((tall.width, tall.height), (16, 12), "0 leaves a side free");
}

#[test]
fn a_rotated_video_comes_out_rotated() {
    let frame = frame_at(&fixture("rotated.mp4"), 200, None).unwrap();
    assert_eq!((frame.width, frame.height), (48, 64));
    // Turned a quarter: the red and green halves sit side by side.
    let left = at(&frame, 4, 32);
    let right = at(&frame, 44, 32);
    assert!(
        (mostly(left, 0) && mostly(right, 1)) || (mostly(left, 1) && mostly(right, 0)),
        "{left:?} {right:?}"
    );
}

#[test]
fn sound_without_video_has_no_video() {
    let sound = fixture("silence.m4a");
    assert_eq!(probe(&sound), Err(FrameError::NoVideo(sound.clone())));
    assert_eq!(frame_at(&sound, 0, None), Err(FrameError::NoVideo(sound)));
}

#[test]
fn a_file_that_isnt_media_fails_to_decode() {
    let dir = tempfile::tempdir().unwrap();
    let text = dir.path().join("notes.mp4");
    std::fs::write(&text, "not a video").unwrap();
    assert!(matches!(probe(&text), Err(FrameError::Decode(_))));
}

#[test]
fn failures_say_the_systems_reason_or_that_there_was_none() {
    let none = FrameError::Decode("the system gave no reason".to_owned());
    assert_eq!(failure(None), none);
    assert_eq!(image_answer(None, None), Err(none.clone()));
    assert_eq!(tracks_answer(None, None), Err(none));
}

#[test]
fn no_bitmap_to_draw_into_is_a_decode_failure() {
    assert_eq!(
        finish(None, (2, 3), vec![0; 24]),
        Err(FrameError::Decode("no 2x3 bitmap to draw into".to_owned()))
    );
}

#[test]
fn a_path_no_url_can_name_is_a_decode_failure_not_a_missing_file() {
    let later = Instant::now() + TIMEOUT;
    assert_eq!(
        open(Path::new(""), later).err(),
        Some(FrameError::Decode(" can't be named as a file".to_owned()))
    );
}

#[test]
fn a_relative_path_is_opened_from_the_working_directory() {
    // Tests run in the crate's folder.
    let relative = Path::new("tests/fixtures/red-blue.mp4");
    assert_eq!(probe(relative).unwrap().duration_ms, 2_000);
    assert_eq!(frame_at(relative, 0, None).unwrap().width, 64);
}

#[test]
fn waiting_gives_up_at_the_deadline_every_step_shares() {
    let (send, answer) = mpsc::channel::<u8>();
    let soon = Instant::now() + Duration::from_millis(1);
    assert_eq!(wait(&answer, soon), Err(FrameError::TimedOut));
    // A deadline gone by leaves later steps no time of their own.
    send.send(7).unwrap();
    assert_eq!(wait(&answer, soon), Ok(7));
    assert_eq!(wait(&answer, soon), Err(FrameError::TimedOut));
}

#[test]
fn an_unchanged_file_is_opened_once_by_each_thread() {
    let dir = tempfile::tempdir().unwrap();
    let copies: Vec<_> = (0..=MAX_OPEN)
        .map(|n| {
            let copy = dir.path().join(format!("{n}.mp4"));
            std::fs::copy(fixture("red-blue.mp4"), &copy).unwrap();
            copy
        })
        .collect();
    let later = || Instant::now() + TIMEOUT;
    let first = open(&copies[0], later()).unwrap();
    assert!(Rc::ptr_eq(&first, &open(&copies[0], later()).unwrap()));
    // Changed since: opened afresh.
    let file = std::fs::File::options()
        .write(true)
        .open(&copies[0])
        .unwrap();
    file.set_modified(SystemTime::UNIX_EPOCH).unwrap();
    let changed = open(&copies[0], later()).unwrap();
    assert!(!Rc::ptr_eq(&first, &changed));
    // Only the last few are kept: opening more lets the oldest go.
    for copy in &copies[1..] {
        open(copy, later()).unwrap();
    }
    assert!(!Rc::ptr_eq(&changed, &open(&copies[0], later()).unwrap()));
    // Another thread opens its own.
    let path = copies[MAX_OPEN].clone();
    let elsewhere = std::thread::spawn(move || open(&path, later()).map(|_| ()));
    assert_eq!(elsewhere.join().unwrap(), Ok(()));
}

#[test]
fn an_answer_after_the_wait_gave_up_is_never_drawn() {
    let (send, answer) = mpsc::channel();
    let abandoned = AtomicBool::new(true);
    deliver(&send, &abandoned, None, None);
    assert!(answer.try_recv().is_err(), "nothing sent once abandoned");
    abandoned.store(false, Ordering::Release);
    deliver(&send, &abandoned, None, None);
    assert!(matches!(answer.try_recv(), Ok(Err(FrameError::Decode(_)))));
    // Nobody waiting at all is harmless too.
    drop(answer);
    deliver(&send, &abandoned, None, None);
}

#[test]
fn milliseconds_are_valid_times() {
    let time = millis(1_500);
    assert_eq!((time.value, time.timescale), (1_500, 1_000));
    assert!(time.flags.contains(CMTimeFlags::Valid));
}
