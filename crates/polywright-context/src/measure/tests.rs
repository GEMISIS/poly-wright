//! Pictures, sounds, clips and JSON measured as what they are, each from
//! bytes made in the test (no fixture of its own): a PNG with and without
//! an alpha channel, a WAV of a known length, and what each failure says.

use std::io::{Cursor, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::json;
use symphonia::core::io::MediaSource;

use super::sound::{Clock, LIMITS, Limits};
use super::*;

/// A `width` by `height` PNG, with an alpha channel when `alpha`.
fn png(width: u32, height: u32, alpha: bool) -> Vec<u8> {
    let mut out = Cursor::new(Vec::new());
    match alpha {
        true => image::RgbaImage::from_pixel(width, height, image::Rgba([1, 2, 3, 4]))
            .write_to(&mut out, image::ImageFormat::Png)
            .unwrap(),
        false => image::RgbImage::from_pixel(width, height, image::Rgb([1, 2, 3]))
            .write_to(&mut out, image::ImageFormat::Png)
            .unwrap(),
    }
    out.into_inner()
}

/// A mono 16-bit WAV of `seconds` at `rate`, silent.
fn wav(seconds: u32, rate: u32) -> Vec<u8> {
    let data = vec![0_u8; (rate * seconds * 2) as usize];
    let mut out = b"RIFF".to_vec();
    out.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16_u32.to_le_bytes());
    out.extend_from_slice(&1_u16.to_le_bytes());
    out.extend_from_slice(&1_u16.to_le_bytes());
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&(rate * 2).to_le_bytes());
    out.extend_from_slice(&2_u16.to_le_bytes());
    out.extend_from_slice(&16_u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend(data);
    out
}

/// `bytes` read as a sound of `mime` within `limits`, the samples dropped.
fn sound_within(bytes: &[u8], mime: &str, limits: Limits) -> Result<sound::Sound, String> {
    let mut hint = Hint::new();
    hint.mime_type(mime);
    let source = Box::new(Cursor::new(bytes.to_vec()));
    sound::read(source, &hint, limits, &mut |_, _| {})
}

#[test]
fn a_picture_is_its_size_and_whether_it_has_an_alpha_channel() {
    assert_eq!(
        facts(&png(3, 2, true), "image/png").unwrap(),
        FileFacts::Image {
            width: 3,
            height: 2,
            alpha: true
        }
    );
    assert_eq!(
        facts(&png(4, 4, false), "image/png").unwrap(),
        FileFacts::Image {
            width: 4,
            height: 4,
            alpha: false
        }
    );
    // What its name says it is doesn't matter: the bytes do.
    assert!(facts(&png(1, 1, true), "image/jpeg").is_ok());
    let error = facts(b"not a picture", "image/png").unwrap_err();
    assert!(error.contains("isn't a picture"), "{error}");
    let mut cut = png(8, 8, true);
    cut.truncate(20);
    assert!(facts(&cut, "image/png").is_err());
}

#[test]
fn a_sound_is_its_length_channels_and_rate() {
    let found = facts(&wav(3, 8_000), "audio/wav").unwrap();
    assert_eq!(
        found,
        FileFacts::Audio {
            seconds: 3.0,
            channels: 1,
            sample_rate: 8_000
        }
    );
    let error = facts(b"RIFX....WAVE", "audio/wav").unwrap_err();
    assert!(
        error.starts_with("it isn't a sound PolyWright reads"),
        "{error}"
    );
    assert_eq!(
        facts(&wav(0, 8_000), "audio/wav").unwrap_err(),
        "it has no sound"
    );
    // A WAV whose header says no rate (its rate and byte rate zeroed)
    // decodes a buffer at none.
    let mut hint = Hint::new();
    hint.with_extension("wav");
    let mut no_rate = wav(1, 8_000);
    no_rate[24..32].fill(0);
    let source = Box::new(Cursor::new(no_rate));
    assert_eq!(
        sound::read(source, &hint, LIMITS, &mut |_, _| {}).unwrap_err(),
        "it doesn't say how fast it plays"
    );
}

#[test]
fn a_sound_past_its_limits_is_refused_not_read_for_ever() {
    let long = wav(4, 8_000);
    let few = Limits {
        packets: 1,
        ..LIMITS
    };
    assert_eq!(
        sound_within(&long, "audio/wav", few).unwrap_err(),
        "it is too long to read"
    );
    let none = Limits {
        budget: Duration::ZERO,
        ..LIMITS
    };
    assert_eq!(
        sound_within(&long, "audio/wav", none).unwrap_err(),
        "it is too long to read"
    );
    assert_eq!(sound_within(&long, "audio/wav", LIMITS).unwrap().ms, 4_000);
}

/// A sound whose reads fail once `left` bytes have been read.
struct Breaking {
    file: Cursor<Vec<u8>>,
    left: usize,
}

impl Read for Breaking {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        if self.left == 0 {
            return Err(std::io::Error::other("the disk went away"));
        }
        let room = out.len().min(self.left);
        let read = self.file.read(&mut out[..room])?;
        self.left -= read;
        Ok(read)
    }
}

impl Seek for Breaking {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        self.file.seek(to)
    }
}

impl MediaSource for Breaking {
    fn is_seekable(&self) -> bool {
        true
    }

    fn byte_len(&self) -> Option<u64> {
        Some(self.file.get_ref().len() as u64)
    }
}

#[test]
fn a_read_that_fails_partway_is_an_error_not_a_short_sound() {
    // Far longer than the stream reads ahead, so the break comes mid-sound.
    let wav = wav(60, 8_000);
    let left = wav.len() / 2;
    let breaking = Breaking {
        file: Cursor::new(wav),
        left,
    };
    let mut hint = Hint::new();
    hint.with_extension("wav");
    let error = sound::read(Box::new(breaking), &hint, LIMITS, &mut |_, _| {}).unwrap_err();
    assert!(error.contains("couldn't be read to the end"), "{error}");
}

#[test]
fn a_sounds_samples_go_to_the_sink_and_its_clock_counts_each_rate() {
    let mut frames = 0;
    let mut hint = Hint::new();
    hint.mime_type("audio/wav");
    let source = Box::new(Cursor::new(wav(1, 1_000)));
    let read = sound::read(source, &hint, LIMITS, &mut |samples, channels| {
        assert_eq!(channels, 1);
        frames += samples.len();
    })
    .unwrap();
    assert_eq!(frames, 1_000);
    assert_eq!(read.rate, 1_000);
    // A second at 1 kHz, a second at 48 kHz, then half a second at 1 kHz:
    // one rate for all of it would make this 49.5 s.
    let mut clock = Clock::default();
    clock.add(1_000, 1_000);
    clock.add(48_000, 48_000);
    clock.add(500, 1_000);
    assert_eq!(clock.ms(), 2_500);
    assert_eq!(Clock::default().ms(), 0);
}

/// A committed fixture of the timeline reader's tests: a second of a
/// tone, a few KB, or a short movie.
fn track_fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../polywright-project-agent/src/panel_host/track/fixtures")
        .join(name)
}

#[test]
fn a_sound_in_a_codec_nobody_decodes_is_refused() {
    // Apple Lossless in an M4A: the container reads, the codec doesn't.
    let error = facts_of(&track_fixture("alac.m4a"), "audio/mp4").unwrap_err();
    assert!(
        error.starts_with("it isn't a sound PolyWright reads"),
        "{error}"
    );
}

#[test]
fn a_movie_s_soundtrack_is_read_past_its_video_and_one_without_is_no_sound() {
    // The clip's video packets are skipped for its soundtrack.
    let sound = facts_of(&track_fixture("clip.mp4"), "audio/mp4").unwrap();
    assert!(
        matches!(sound, FileFacts::Audio { seconds, .. } if seconds > 0.5),
        "{sound:?}"
    );
    assert_eq!(
        facts_of(&track_fixture("silent.mp4"), "audio/mp4").unwrap_err(),
        "it has no sound"
    );
}

#[test]
fn a_sound_cut_short_ends_where_it_got_to() {
    let flac = std::fs::read(track_fixture("tone.flac")).unwrap();
    let cut = facts(&flac[..flac.len() - 100], "audio/flac").unwrap();
    assert!(
        matches!(cut, FileFacts::Audio { seconds, .. } if seconds > 0.0 && seconds < 0.95),
        "{cut:?}"
    );
}

#[test]
fn json_is_parsed_and_anything_else_is_only_its_type() {
    assert_eq!(
        facts(br#"{"a": 1}"#, "application/json").unwrap(),
        FileFacts::Json(json!({"a": 1}))
    );
    let error = facts(b"{", "application/json").unwrap_err();
    assert!(error.starts_with("it isn't JSON"), "{error}");
    assert_eq!(
        facts(b"fn main() {}", "text/x-rust").unwrap(),
        FileFacts::Other {
            mime: "text/x-rust".to_owned()
        }
    );
    assert_eq!(
        facts(b"", "octet").unwrap(),
        FileFacts::Other {
            mime: "octet".to_owned()
        }
    );
}

/// A committed clip of `media-frames`'s own tests: a second of red then
/// blue, 64 by 48.
fn clip_fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../media-frames/tests/fixtures/red-blue.mp4")
}

#[test]
fn a_video_is_its_size_and_length_where_the_system_decodes_it() {
    let bytes = std::fs::read(clip_fixture()).unwrap();
    let from_bytes = facts(&bytes, "video/mp4");
    let from_path = facts_of(&clip_fixture(), "video/mp4");
    assert_eq!(from_bytes, from_path);
    // The spilled file is named for the type, whatever the type is called.
    assert_eq!(facts(&bytes, "video/x-m4v"), from_path);
    assert_eq!(facts(&bytes, "video/quicktime"), from_path);
    assert!(facts(&bytes, "video").is_err());
    match from_path {
        Ok(FileFacts::Video {
            width,
            height,
            seconds,
        }) => {
            assert!(width > 0 && height > 0, "{width}x{height}");
            assert!(seconds > 0.0, "{seconds}");
        }
        Err(error) => assert!(error.contains("supported"), "{error}"),
        other => panic!("{other:?}"),
    }
    let error = facts_of(Path::new("not-there.mp4"), "video/mp4").unwrap_err();
    assert!(error.contains("not-there.mp4"), "{error}");
    // Nowhere to spill the bytes to: said, not panicked. The folder is
    // handed in, not set as TMPDIR: the process's environment is shared
    // with every test running beside this one.
    let error = video(&bytes, "video/mp4", Path::new("/no/such/folder")).unwrap_err();
    assert!(error.starts_with("couldn't keep the video"), "{error}");
}

#[test]
fn a_file_is_measured_from_its_path_as_from_its_bytes() {
    let folder = tempfile::tempdir().unwrap();
    let picture = folder.path().join("p.png");
    std::fs::write(&picture, png(2, 2, true)).unwrap();
    assert_eq!(
        facts_of(&picture, "image/png").unwrap(),
        facts(&png(2, 2, true), "image/png").unwrap()
    );
    let sound = folder.path().join("s.wav");
    std::fs::write(&sound, wav(2, 8_000)).unwrap();
    assert_eq!(
        facts_of(&sound, "audio/wav").unwrap(),
        FileFacts::Audio {
            seconds: 2.0,
            channels: 1,
            sample_rate: 8_000
        }
    );
    let gone = folder.path().join("gone.wav");
    assert!(
        facts_of(&gone, "audio/wav")
            .unwrap_err()
            .contains("gone.wav")
    );
    assert!(
        facts_of(&gone, "image/png")
            .unwrap_err()
            .contains("gone.wav")
    );
}
