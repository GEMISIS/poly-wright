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
fn a_rotation_swaps_the_sides_and_a_flip_keeps_them() {
    assert_eq!(transformed(64.0, 48.0, [1.0, 0.0, 0.0, 1.0]), (64, 48));
    assert_eq!(transformed(64.0, 48.0, [0.0, 1.0, -1.0, 0.0]), (48, 64));
    assert_eq!(transformed(64.0, 48.0, [-1.0, 0.0, 0.0, 1.0]), (64, 48));
}
