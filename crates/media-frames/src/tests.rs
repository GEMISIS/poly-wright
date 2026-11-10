#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};

use super::*;

/// A fixture under `tests/fixtures`.
pub(crate) fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

#[test]
fn a_missing_file_is_not_found_on_every_platform() {
    let gone = fixture("not-there.mp4");
    assert_eq!(probe(&gone), Err(FrameError::NotFound(gone.clone())));
    assert_eq!(
        frame_at(&gone, 0, None),
        Err(FrameError::NotFound(gone.clone()))
    );
    assert!(
        FrameError::NotFound(gone)
            .to_string()
            .ends_with("not-there.mp4")
    );
}

#[cfg(not(target_os = "macos"))]
#[test]
fn other_platforms_say_unsupported() {
    let clip = fixture("red-blue.mp4");
    assert_eq!(probe(&clip), Err(FrameError::Unsupported));
    assert_eq!(frame_at(&clip, 0, None), Err(FrameError::Unsupported));
    let out = std::env::temp_dir().join("joined.mp4");
    assert_eq!(join(&[clip], &out, None), Err(FrameError::Unsupported));
}

#[test]
fn a_join_needs_videos_and_every_one_there() {
    let out = std::env::temp_dir().join("never-written.mp4");
    assert_eq!(
        join(&[], &out, None),
        Err(FrameError::Decode("there are no videos to join".to_owned()))
    );
    let gone = fixture("not-there.mp4");
    assert_eq!(
        join(&[fixture("red-blue.mp4"), gone.clone()], &out, None),
        Err(FrameError::NotFound(gone))
    );
}

#[test]
fn a_join_takes_each_segment_whole_up_to_where_it_stops() {
    assert_eq!(share(2_000, 0, None), 2_000);
    assert_eq!(share(2_000, 4_000, None), 2_000);
    assert_eq!(share(2_000, 1_000, Some(5_000)), 2_000);
    assert_eq!(share(2_000, 4_000, Some(5_000)), 1_000);
    assert_eq!(share(2_000, 5_000, Some(5_000)), 0);
    assert_eq!(share(2_000, 6_000, Some(5_000)), 0);
}

#[test]
fn errors_say_what_went_wrong() {
    let path = PathBuf::from("a.m4a");
    assert!(FrameError::Unsupported.to_string().contains("supported"));
    assert!(FrameError::NoVideo(path).to_string().contains("a.m4a"));
    assert!(FrameError::Decode("bad".into()).to_string().contains("bad"));
    assert!(FrameError::TimedOut.to_string().contains("too long"));
}

#[test]
fn a_frame_debugs_without_its_pixels() {
    let frame = Frame {
        width: 2,
        height: 1,
        rgba: vec![0; 8],
    };
    assert_eq!(
        format!("{frame:?}"),
        "Frame { width: 2, height: 1, rgba: 8 bytes }"
    );
}

#[test]
fn unpremultiply_divides_by_alpha_and_leaves_opaque_and_clear_pixels() {
    let mut rgba = vec![
        10, 20, 30, 255, // opaque: untouched
        0, 0, 0, 0, // clear: untouched
        64, 32, 128, 128, // half: doubled
        200, 0, 0, 100, // over: clamped
    ];
    unpremultiply(&mut rgba);
    assert_eq!(
        rgba,
        vec![
            10, 20, 30, 255, 0, 0, 0, 0, 128, 64, 255, 128, 255, 0, 0, 100
        ]
    );
}

#[test]
fn times_turn_into_milliseconds() {
    assert_eq!(to_ms(2_000, 1_000, true), 2_000);
    assert_eq!(to_ms(1, 3, true), 333);
    assert_eq!(to_ms(1, 1, false), 0, "not finite");
    assert_eq!(to_ms(1, 0, true), 0, "no timescale");
    assert_eq!(to_ms(-1, 1, true), 0, "before the start");
    assert_eq!(to_ms(i64::MAX, 1, true), u64::MAX, "too long saturates");
}

#[test]
fn a_video_that_doesnt_say_how_long_it_is_is_asked_the_time_itself() {
    assert_eq!(shown_at(1_500, 0), 1_500, "unknown length: no clamp");
    assert_eq!(shown_at(1_500, 2_000), 1_500);
    assert_eq!(shown_at(60_000, 2_000), 1_999, "past the end: the last");
}

#[test]
fn a_box_with_a_free_side_is_bounded_by_the_video_on_that_side() {
    assert_eq!(bound(None, (64, 48)), (0.0, 0.0));
    assert_eq!(bound(Some((0, 0)), (64, 48)), (0.0, 0.0));
    assert_eq!(bound(Some((32, 32)), (64, 48)), (32.0, 32.0));
    assert_eq!(bound(Some((0, 12)), (64, 48)), (64.0, 12.0));
    assert_eq!(bound(Some((20, 0)), (64, 48)), (20.0, 48.0));
    assert_eq!(bound(Some((0, 12)), (0, 0)), (1.0, 12.0), "never 0");
}

#[test]
fn a_frame_too_big_to_hold_is_a_decode_failure_not_an_abort() {
    assert_eq!(rgba_len(64, 48), Ok(64 * 48 * 4));
    assert_eq!(rgba_len(8192, 4320), Ok(MAX_PIXELS * 4));
    for (width, height) in [(16_384, 16_384), (usize::MAX, 2)] {
        let error = rgba_len(width, height).unwrap_err();
        assert!(matches!(error, FrameError::Decode(_)), "{error:?}");
    }
}

#[test]
fn a_rotation_swaps_the_sides_and_a_flip_keeps_them() {
    assert_eq!(transformed(64.0, 48.0, [1.0, 0.0, 0.0, 1.0]), (64, 48));
    assert_eq!(transformed(64.0, 48.0, [0.0, 1.0, -1.0, 0.0]), (48, 64));
    assert_eq!(transformed(64.0, 48.0, [-1.0, 0.0, 0.0, 1.0]), (64, 48));
}
