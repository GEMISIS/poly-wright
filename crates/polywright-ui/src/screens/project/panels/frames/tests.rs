use std::sync::Arc;

use super::*;

/// A `width` by 1 frame.
fn shot(width: u32) -> Result<DecodedImage, String> {
    Ok(DecodedImage {
        width,
        height: 1,
        rgba: Arc::from(vec![255; width as usize * 4]),
    })
}

/// The times asked for, in order.
fn asked(frames: &VideoFrames) -> Vec<u64> {
    frames
        .take_wanted()
        .into_iter()
        .map(|command| match command {
            PanelCommand::LoadFrame {
                panel,
                item,
                slot,
                at_ms,
                ..
            } => {
                assert_eq!(
                    (panel.as_str(), item.as_str(), slot.as_str()),
                    ("p", "clip/a", "content")
                );
                at_ms
            }
            other => panic!("not a frame: {other:?}"),
        })
        .collect()
}

const AT: (&str, &str) = ("clip/a", "content");

/// An answer for `AT` asked with no fingerprint.
const NONE: (&str, &str, Option<&str>) = ("clip/a", "content", None);

/// An answer for `AT` asked at fingerprint `1`.
const ONE: (&str, &str, Option<&str>) = ("clip/a", "content", Some("1"));

#[test]
fn a_frame_is_asked_at_its_step_and_shown_once_here() {
    let egui = Context::default();
    let frames = VideoFrames::default();
    let sha = || Some("1".to_owned());
    assert_eq!(frames.frame("p", AT, sha(), (1_234, Pace::Still)), None);
    assert_eq!(
        frames.frame("p", AT, sha(), (1_299, Pace::Still)),
        None,
        "same step"
    );
    assert_eq!(asked(&frames), vec![1_200]);
    frames.arrived(&egui, ONE, 1_200, shot(2));
    let shown = frames
        .frame("p", AT, sha(), (1_250, Pace::Still))
        .expect("here");
    assert!(asked(&frames).is_empty());
    // Elsewhere, the nearest here shows while it is asked for.
    assert_eq!(
        frames.frame("p", AT, sha(), (5_000, Pace::Still)),
        Some(shown)
    );
    assert_eq!(asked(&frames), vec![5_000]);
    // An answer for nothing asked, or asked twice, is let go.
    frames.arrived(&egui, ONE, 1_200, shot(3));
    frames.arrived(&egui, ("clip/other", "content", Some("1")), 0, shot(2));
    assert_eq!(
        frames.frame("p", AT, sha(), (1_200, Pace::Still)),
        Some(shown)
    );
    // Another fingerprint starts over.
    assert_eq!(
        frames.frame("p", AT, Some("2".to_owned()), (1_200, Pace::Still)),
        None
    );
    assert_eq!(asked(&frames), vec![1_200]);
}

#[test]
fn a_scrub_asks_a_few_at_a_time() {
    let egui = Context::default();
    let frames = VideoFrames::default();
    for at in (0..1_000).step_by(100) {
        frames.frame("p", AT, None, (at, Pace::Still));
    }
    assert_eq!(asked(&frames), vec![0, 100]);
    frames.arrived(&egui, NONE, 0, shot(2));
    frames.frame("p", AT, None, (900, Pace::Still));
    assert_eq!(asked(&frames), vec![900]);
}

#[test]
fn a_video_that_fails_is_not_asked_again() {
    let egui = Context::default();
    let frames = VideoFrames::default();
    frames.frame("p", AT, None, (0, Pace::Still));
    frames.frame("p", AT, None, (100, Pace::Still));
    asked(&frames);
    frames.arrived(&egui, NONE, 0, Err("no decoder".to_owned()));
    // A frame whose pixels don't add up fails the same way.
    frames.arrived(&egui, NONE, 100, shot(0));
    assert_eq!(frames.frame("p", AT, None, (200, Pace::Still)), None);
    assert!(asked(&frames).is_empty());
}

#[test]
fn the_frames_farthest_from_the_last_are_let_go() {
    let egui = Context::default();
    let frames = VideoFrames::default();
    for step in 0..=MAX_KEPT as u64 {
        let at = step * STEP_MS;
        frames.frame("p", AT, None, (at, Pace::Still));
        frames.arrived(&egui, NONE, at, shot(1));
    }
    asked(&frames);
    let clips = frames.clips.borrow();
    let clip = &clips[&("clip/a".to_owned(), "content".to_owned())];
    assert_eq!(clip.shots.len(), MAX_KEPT);
    assert!(!clip.shots.contains_key(&0), "the farthest went");
}

#[test]
fn playing_in_a_webview_decodes_nothing_and_playing_here_is_a_slideshow() {
    let egui = Context::default();
    let frames = VideoFrames::default();
    frames.frame("p", AT, None, (0, Pace::Still));
    asked(&frames);
    frames.arrived(&egui, NONE, 0, shot(2));
    // Behind a webview, only what is here shows.
    let poster = frames.frame("p", AT, None, (0, Pace::Still));
    for at in (0..3_000).step_by(40) {
        assert_eq!(frames.frame("p", AT, None, (at, Pace::Hidden)), poster);
    }
    assert!(asked(&frames).is_empty(), "nothing decoded while it plays");
    // Here, one frame per half second, one asked at a time.
    for at in (0..1_000).step_by(40) {
        frames.frame("p", AT, None, (at, Pace::Playing));
    }
    assert_eq!(asked(&frames), vec![PLAYING_STEP_MS]);
    frames.arrived(&egui, NONE, PLAYING_STEP_MS, shot(2));
    frames.frame("p", AT, None, (1_040, Pace::Playing));
    assert_eq!(asked(&frames), vec![2 * PLAYING_STEP_MS]);
    // Paused again, scrubbing asks at the fine step.
    frames.frame("p", AT, None, (1_130, Pace::Still));
    assert_eq!(asked(&frames), vec![1_100]);
}

#[test]
fn a_frame_is_asked_at_its_fingerprint_and_an_older_answer_is_dropped() {
    let egui = Context::default();
    let frames = VideoFrames::default();
    frames.frame("p", AT, Some("1".to_owned()), (0, Pace::Still));
    let sent = frames.take_wanted();
    assert!(
        matches!(&sent[..], [PanelCommand::LoadFrame { sha256: Some(sha), .. }] if sha == "1"),
        "{sent:?}"
    );
    // The video changes before the answer comes: it is asked again at
    // the new fingerprint, and the answer to the old ask is dropped.
    frames.frame("p", AT, Some("2".to_owned()), (0, Pace::Still));
    assert_eq!(asked(&frames), vec![0]);
    frames.arrived(&egui, ONE, 0, shot(2));
    assert_eq!(
        frames.frame("p", AT, Some("2".to_owned()), (0, Pace::Still)),
        None,
        "still waiting on the new one"
    );
    frames.arrived(&egui, ("clip/a", "content", Some("2")), 0, shot(2));
    assert!(
        frames
            .frame("p", AT, Some("2".to_owned()), (0, Pace::Still))
            .is_some()
    );
}

#[test]
fn a_video_whose_frames_failed_is_called_so() {
    let egui = Context::default();
    let frames = VideoFrames::default();
    // Never asked of: not failed.
    assert!(!frames.failed(("a", "b")));
    frames.frame("p", AT, None, (0, Pace::Still));
    assert!(!frames.failed(AT));
    frames.arrived(&egui, NONE, 0, Err("no decoder".to_owned()));
    assert!(frames.failed(AT));
    assert!(!frames.failed(("a", "b")));
}

#[test]
fn a_video_that_showed_a_frame_is_not_failed_by_a_later_one() {
    let egui = Context::default();
    let frames = VideoFrames::default();
    frames.frame("p", AT, None, (0, Pace::Still));
    frames.frame("p", AT, None, (100, Pace::Still));
    frames.arrived(&egui, NONE, 0, shot(2));
    frames.arrived(&egui, NONE, 100, Err("the tail".to_owned()));
    assert!(!frames.failed(AT));
}
