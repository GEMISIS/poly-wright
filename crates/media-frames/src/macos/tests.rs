#![forbid(unsafe_code)]

use std::path::Path;
use std::sync::mpsc;
use std::time::Duration;

use super::*;
use crate::tests::fixture;
use crate::{frame_at, join, page_at, page_count, probe};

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

#[test]
fn clips_join_cut_to_cut_into_one_file() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("joined.mp4");
    let clip = fixture("red-blue.mp4");
    let joined = join(&[clip.clone(), clip.clone()], &out, None).unwrap();
    assert_eq!(
        joined.info,
        VideoInfo {
            duration_ms: 4_000,
            width: 64,
            height: 48
        }
    );
    // Each segment's length, read once as it was joined.
    assert_eq!(joined.segments_ms, vec![2_000, 2_000]);
    // Each segment's solid frames, in order, at its own time.
    assert!(mostly(at(&frame_at(&out, 200, None).unwrap(), 32, 4), 0));
    assert!(mostly(at(&frame_at(&out, 1_500, None).unwrap(), 32, 24), 2));
    assert!(mostly(at(&frame_at(&out, 2_200, None).unwrap(), 32, 4), 0));
    assert!(mostly(at(&frame_at(&out, 3_500, None).unwrap(), 32, 24), 2));
    // A file there already is replaced.
    let again = join(&[clip], &out, None).unwrap();
    assert_eq!(again.info.duration_ms, 2_000);
}

#[test]
fn a_join_stops_where_it_was_asked_to() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("joined.mov");
    let clip = fixture("red-blue.mp4");
    let joined = join(&[clip.clone(), clip.clone(), clip], &out, Some(3_000)).unwrap();
    assert_eq!(joined.info.duration_ms, 3_000);
    assert_eq!(joined.segments_ms, vec![2_000, 2_000, 2_000]);
    assert!(mostly(at(&frame_at(&out, 2_200, None).unwrap(), 32, 4), 0));
}

#[test]
fn a_segment_turned_otherwise_than_the_first_is_refused_named() {
    let dir = tempfile::tempdir().unwrap();
    let joined = join(
        &[fixture("red-blue.mp4"), fixture("rotated.mp4")],
        &dir.path().join("joined.mp4"),
        None,
    );
    let Err(FrameError::Decode(why)) = joined else {
        panic!("{joined:?}");
    };
    assert!(why.starts_with("segment 2 is turned differently"), "{why}");
    assert!(!dir.path().join("joined.mp4").exists());
    // Two turned alike join.
    let rotated = fixture("rotated.mp4");
    let alike = join(&[rotated.clone(), rotated], &dir.path().join("r.mp4"), None).unwrap();
    assert_eq!((alike.info.width, alike.info.height), (48, 64));
}

#[test]
fn a_sound_is_no_video_to_join() {
    let dir = tempfile::tempdir().unwrap();
    let sound = fixture("silence.m4a");
    let joined = join(
        &[fixture("red-blue.mp4"), sound.clone()],
        &dir.path().join("joined.mp4"),
        None,
    );
    assert_eq!(joined, Err(FrameError::NoVideo(sound)));
}

#[test]
fn a_join_written_nowhere_fails_with_the_systems_reason() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("no-such-folder").join("joined.mp4");
    let joined = join(&[fixture("red-blue.mp4")], &out, None);
    assert!(matches!(joined, Err(FrameError::Decode(_))), "{joined:?}");
    let unnamed = join(&[fixture("red-blue.mp4")], Path::new(""), None);
    assert_eq!(
        unnamed,
        Err(FrameError::Decode(" can't be named as a file".to_owned()))
    );
}

#[test]
fn a_joined_file_is_quicktime_for_a_mov_and_mpeg4_otherwise() {
    let mov = container(Path::new("a.MOV")).unwrap();
    let mp4 = container(Path::new("a.mp4")).unwrap();
    assert_ne!(mov, mp4);
    assert_eq!(container(Path::new("plain")), Some(mp4));
}

#[test]
fn an_export_or_insert_says_how_it_ended() {
    let error = NSError::new(7, objc2_foundation::ns_string!("joining"));
    assert_eq!(inserted_answer(None), Ok(()));
    assert!(matches!(
        inserted_answer(Some(&error)),
        Err(FrameError::Decode(_))
    ));
    let done = AVAssetExportSessionStatus::Completed;
    assert_eq!(exported(Ok(()), done, None), Ok(()));
    assert_eq!(
        exported(Err(FrameError::TimedOut), done, None),
        Err(FrameError::TimedOut)
    );
    let failed = AVAssetExportSessionStatus::Failed;
    assert!(matches!(
        exported(Ok(()), failed, Some(&error)),
        Err(FrameError::Decode(_))
    ));
}

#[test]
fn a_pdf_says_how_many_pages_it_has() {
    assert_eq!(page_count(&fixture("two-pages.pdf")), Ok(2));
    // From the working directory too.
    assert_eq!(page_count(Path::new("tests/fixtures/two-pages.pdf")), Ok(2));
}

#[test]
fn a_page_is_drawn_upright_on_white_at_the_size_asked() {
    let pdf = fixture("two-pages.pdf");
    // The first page is 200 by 100 points: red on the left, blue on the
    // right, white along its top.
    let page = page_at(&pdf, 0, None).unwrap();
    assert_eq!((page.width, page.height), (200, 100));
    assert!(mostly(at(&page, 20, 60), 0), "{:?}", at(&page, 20, 60));
    assert!(mostly(at(&page, 180, 60), 2), "{:?}", at(&page, 180, 60));
    assert_eq!(at(&page, 100, 5), [255, 255, 255, 255]);
    // Scaled up to the box asked for, and no further than four times.
    let large = page_at(&pdf, 0, Some((400, 0))).unwrap();
    assert_eq!((large.width, large.height), (400, 200));
    assert!(mostly(at(&large, 40, 120), 0) && mostly(at(&large, 360, 120), 2));
    let most = page_at(&pdf, 0, Some((4_000, 4_000))).unwrap();
    assert_eq!((most.width, most.height), (800, 400));
}

#[test]
fn a_page_turned_a_quarter_is_shown_as_it_is_turned() {
    // The second page is 100 by 200 points with a green strip along its
    // bottom, and says it is shown turned a quarter.
    let page = page_at(&fixture("two-pages.pdf"), 1, None).unwrap();
    assert_eq!((page.width, page.height), (200, 100));
    let green = |x: u32, y: u32| mostly(at(&page, x, y), 1);
    // Turned clockwise, its bottom is its left side, from top to bottom.
    assert!(green(20, 10) && green(20, 90));
    assert!(!green(180, 50));
}

#[test]
fn a_page_a_pdf_lacks_and_a_file_that_is_no_pdf_fail_to_decode() {
    let pdf = fixture("two-pages.pdf");
    let missing = page_at(&pdf, 2, None).unwrap_err();
    assert_eq!(
        missing,
        FrameError::Decode(format!("{} has 2 pages; there is no page 3", pdf.display()))
    );
    let clip = fixture("red-blue.mp4");
    let wrong = FrameError::Decode(format!("{} isn't a PDF", clip.display()));
    assert_eq!(page_count(&clip), Err(wrong.clone()));
    assert_eq!(page_at(&clip, 0, None), Err(wrong));
    // A path no URL can name, asked of the backend itself.
    assert_eq!(
        super::page_count(Path::new("")),
        Err(FrameError::Decode(" can't be named as a file".to_owned()))
    );
}

#[test]
fn a_pdf_locked_with_a_password_is_a_decode_failure() {
    let path = Path::new("locked.pdf");
    assert_eq!(unlocked(path, true), Ok(()));
    assert_eq!(
        unlocked(path, false),
        Err(FrameError::Decode(
            "locked.pdf is locked with a password".to_owned()
        ))
    );
}
