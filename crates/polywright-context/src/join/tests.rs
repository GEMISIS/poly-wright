use std::f32::consts::TAU;
use std::path::{Path, PathBuf};

use super::*;
use crate::measure;

/// A tone of `hz` for `seconds` at `rate`, `channels` channels, at
/// `level`, written as a WAV in `dir` named `name`.
fn tone(
    dir: &Path,
    name: &str,
    (hz, level): (f32, f32),
    seconds: f32,
    (rate, channels): (u32, usize),
) -> PathBuf {
    let frames = (seconds * rate as f32) as usize;
    let samples: Vec<f32> = (0..frames)
        .flat_map(|at| {
            let value = level * (TAU * hz * at as f32 / rate as f32).sin();
            std::iter::repeat_n(value, channels)
        })
        .collect();
    let path = dir.join(name);
    std::fs::write(&path, wav(&samples, channels, rate)).unwrap();
    path
}

/// The samples of the WAV at `path`, decoded.
fn samples(path: &Path) -> Vec<f32> {
    decode(1, path).unwrap().samples
}

#[test]
fn sounds_join_with_a_crossfade_at_each_seam() {
    let dir = tempfile::tempdir().unwrap();
    let parts: Vec<PathBuf> = (0..3)
        .map(|n| {
            tone(
                dir.path(),
                &format!("{n}.wav"),
                (220.0, 0.5),
                1.0,
                (8_000, 2),
            )
        })
        .collect();
    let out = dir.path().join("joined.wav");
    let report = join(Media::Audio, &parts, &out, None).unwrap();
    // Two seams for three segments, each faded over the most a seam takes.
    assert_eq!(report.seams.len(), 2);
    assert!(
        report
            .seams
            .iter()
            .all(|seam| seam.crossfade_ms == CROSSFADE_MS)
    );
    assert_eq!(report.seams[0].after, 1);
    assert_eq!(report.seams[0].at, 0.95);
    assert_eq!(report.seams[1].at, 1.9);
    // Three seconds less the two overlaps.
    assert_eq!(report.seconds, 2.9);
    assert_eq!(report.segments, vec![1.0, 1.0, 1.0]);
    assert_eq!(
        (report.trimmed, report.short, report.target),
        (0.0, 0.0, None)
    );
    assert_eq!(report.mime, "audio/wav");
    let facts = measure::facts_of(&out, "audio/wav").unwrap();
    assert_eq!(facts.seconds(), Some(2.9));
}

#[test]
fn a_crossfade_never_rises_above_the_louder_sound() {
    let dir = tempfile::tempdir().unwrap();
    let quiet = tone(dir.path(), "quiet.wav", (300.0, 0.2), 0.5, (8_000, 1));
    let loud = tone(dir.path(), "loud.wav", (500.0, 0.6), 0.5, (8_000, 1));
    let out = dir.path().join("joined.wav");
    let report = join(Media::Audio, &[quiet, loud], &out, None).unwrap();
    let seam = &report.seams[0];
    let joined = samples(&out);
    let start = (seam.at * 8_000.0) as usize;
    let fade = (seam.crossfade_ms * 8) as usize;
    let peak = joined[start..start + fade]
        .iter()
        .fold(0.0_f32, |most, sample| most.max(sample.abs()));
    assert!(peak <= 0.6 + 1e-3, "{peak}");
}

#[test]
fn a_short_segment_is_never_faded_away() {
    let dir = tempfile::tempdir().unwrap();
    let long = tone(dir.path(), "long.wav", (220.0, 0.5), 1.0, (8_000, 1));
    let blip = tone(dir.path(), "blip.wav", (220.0, 0.5), 0.1, (8_000, 1));
    let out = dir.path().join("joined.wav");
    let report = join(Media::Audio, &[long, blip], &out, None).unwrap();
    // A quarter of the 100 ms segment.
    assert_eq!(report.seams[0].crossfade_ms, 25);
    assert_eq!(report.seconds, 1.075);
}

#[test]
fn a_join_stops_at_its_target_or_says_how_short_it_is() {
    let dir = tempfile::tempdir().unwrap();
    let parts: Vec<PathBuf> = (0..2)
        .map(|n| {
            tone(
                dir.path(),
                &format!("{n}.wav"),
                (220.0, 0.5),
                1.0,
                (8_000, 1),
            )
        })
        .collect();
    let out = dir.path().join("joined.wav");
    let cut = join(Media::Audio, &parts, &out, Some(1.5)).unwrap();
    assert_eq!((cut.seconds, cut.trimmed, cut.short), (1.5, 0.45, 0.0));
    // The cut fades out: its last sample is silent.
    let joined = samples(&out);
    assert_eq!(joined.len(), 12_000);
    assert!(joined.last().unwrap().abs() < 0.01);
    let long = join(Media::Audio, &parts, &out, Some(3.0)).unwrap();
    assert_eq!((long.seconds, long.trimmed, long.short), (1.95, 0.0, 1.05));
    assert_eq!(long.target, Some(3.0));
}

#[test]
fn a_cut_of_a_few_ms_still_fades_out_over_a_whole_crossfade() {
    let dir = tempfile::tempdir().unwrap();
    let parts: Vec<PathBuf> = (0..2)
        .map(|n| {
            tone(
                dir.path(),
                &format!("{n}.wav"),
                (440.0, 0.5),
                1.0,
                (8_000, 1),
            )
        })
        .collect();
    let out = dir.path().join("joined.wav");
    // 1.95 s joined; asked 1.947 s: 3 ms over.
    let cut = join(Media::Audio, &parts, &out, Some(1.947)).unwrap();
    assert_eq!((cut.seconds, cut.trimmed), (1.947, 0.003));
    let joined = samples(&out);
    let fade = (CROSSFADE_MS * 8) as usize;
    // The last 50 ms ramp down to silence: halfway through, at most half.
    let tail = &joined[joined.len() - fade..];
    let half = tail[fade / 2..]
        .iter()
        .fold(0.0_f32, |most, sample| most.max(sample.abs()));
    assert!(half <= 0.26, "{half}");
    let before = joined[joined.len() - fade - 40..joined.len() - fade]
        .iter()
        .fold(0.0_f32, |most, sample| most.max(sample.abs()));
    assert!(before > 0.4, "untouched before the fade: {before}");
}

#[test]
fn sounds_that_differ_are_not_joined() {
    let dir = tempfile::tempdir().unwrap();
    let mono = tone(dir.path(), "mono.wav", (220.0, 0.5), 0.5, (8_000, 1));
    let stereo = tone(dir.path(), "stereo.wav", (220.0, 0.5), 0.5, (8_000, 2));
    let out = dir.path().join("joined.wav");
    let refused = join(Media::Audio, &[mono, stereo], &out, None).unwrap_err();
    assert!(
        refused.starts_with("segment 2 is 8000 Hz with 2 channels"),
        "{refused}"
    );
}

#[test]
fn a_segment_that_cant_be_read_is_named() {
    let dir = tempfile::tempdir().unwrap();
    let good = tone(dir.path(), "good.wav", (220.0, 0.5), 0.5, (8_000, 1));
    let out = dir.path().join("joined.wav");
    let gone = dir.path().join("gone.wav");
    let missing = join(Media::Audio, &[good.clone(), gone], &out, None).unwrap_err();
    assert!(missing.starts_with("segment 2 ("), "{missing}");
    let text = dir.path().join("notes");
    std::fs::write(&text, "not a sound").unwrap();
    let unreadable = join(Media::Audio, &[text], &out, None).unwrap_err();
    assert!(unreadable.contains("isn't a sound"), "{unreadable}");
    let nowhere = dir.path().join("no-folder").join("joined.wav");
    let unwritten = join(Media::Audio, &[good], &nowhere, None).unwrap_err();
    assert!(
        unwritten.starts_with("the joined sound couldn't be written"),
        "{unwritten}"
    );
    assert_eq!(
        join(Media::Audio, &[], &out, None),
        Err("there are no segments to join".to_owned())
    );
}

#[test]
fn a_wav_holds_its_samples_clamped_to_sixteen_bits() {
    let bytes = wav(&[2.0, -2.0, 0.0], 1, 8_000);
    assert_eq!(&bytes[..4], b"RIFF");
    assert_eq!(bytes.len(), 44 + 6);
    let levels: Vec<i16> = bytes[44..]
        .chunks(2)
        .map(|pair| i16::from_le_bytes([pair[0], pair[1]]))
        .collect();
    assert_eq!(levels, vec![i16::MAX, -i16::MAX, 0]);
}

#[test]
fn a_platform_with_no_video_tools_says_so() {
    assert_eq!(said(FrameError::Unsupported), UNSUPPORTED);
    assert_eq!(said(FrameError::TimedOut), FrameError::TimedOut.to_string());
}

/// The video fixture media-frames keeps: two seconds of solid frames.
fn clip() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../media-frames/tests/fixtures/red-blue.mp4")
}

#[cfg(target_os = "macos")]
#[test]
fn clips_join_cut_to_cut_and_stop_at_their_target() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("joined.mp4");
    let whole = join(Media::Video, &[clip(), clip()], &out, None).unwrap();
    assert_eq!(whole.seconds, 4.0);
    assert_eq!(whole.mime, "video/mp4");
    assert_eq!(
        whole.seams,
        vec![Seam {
            after: 1,
            at: 2.0,
            crossfade_ms: 0
        }]
    );
    let mov = dir.path().join("joined.mov");
    let cut = join(Media::Video, &[clip(), clip(), clip()], &mov, Some(3.0)).unwrap();
    assert_eq!((cut.seconds, cut.trimmed, cut.short), (3.0, 3.0, 0.0));
    assert_eq!(cut.seams.len(), 1, "the seam past the cut is gone");
    assert_eq!(cut.mime, "video/quicktime");
    let short = join(Media::Video, &[clip()], &out, Some(5.0)).unwrap();
    assert_eq!(short.short, 3.0);
}

#[cfg(target_os = "macos")]
#[test]
fn a_clip_join_that_fails_says_why() {
    let dir = tempfile::tempdir().unwrap();
    let gone = dir.path().join("gone.mp4");
    let out = dir.path().join("joined.mp4");
    let missing = join(Media::Video, &[clip(), gone], &out, None).unwrap_err();
    assert!(missing.starts_with("no file at"), "{missing}");
    let rotated = clip().with_file_name("rotated.mp4");
    let turned = join(Media::Video, &[clip(), rotated], &out, None).unwrap_err();
    assert!(
        turned.contains("segment 2 is turned differently"),
        "{turned}"
    );
    let nowhere = dir.path().join("no-folder").join("joined.mp4");
    let unwritten = join(Media::Video, &[clip()], &nowhere, None).unwrap_err();
    assert!(unwritten.starts_with("couldn't decode"), "{unwritten}");
}

#[cfg(not(target_os = "macos"))]
#[test]
fn clips_are_refused_where_there_are_no_video_tools() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("joined.mp4");
    assert_eq!(
        join(Media::Video, &[clip()], &out, None),
        Err(UNSUPPORTED.to_owned())
    );
}
