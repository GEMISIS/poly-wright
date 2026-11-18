//! Sound files decoded block by block: every format's length and rate,
//! seeking, damaged files, and bounded blocks.

use std::io::{self, Cursor, Read, Seek, SeekFrom};

use super::*;
use crate::fixtures::{file, fixture, frame_of, wav};

/// Every block of `decoder`, to the end.
fn blocks(decoder: &mut Decoder) -> Vec<Block> {
    let mut out = Vec::new();
    while let Some(block) = decoder.next_block().unwrap() {
        out.push(block);
    }
    out
}

/// How long `blocks` run, in milliseconds, at their rate.
fn ms(blocks: &[Block]) -> u64 {
    blocks
        .iter()
        .map(|block| block.frames() as u64 * 1_000 / u64::from(block.rate))
        .sum()
}

/// The file `name` holding `bytes`, opened.
fn opened(name: &str, bytes: &[u8]) -> Result<Decoder, String> {
    let folder = tempfile::tempdir().unwrap();
    Decoder::open(&file(&folder, name, bytes))
}

#[test]
fn a_wav_decodes_to_its_length_rate_and_channels() {
    let mut decoder = opened("a.wav", &wav(8_000, 2, 8_000)).unwrap();
    let blocks = blocks(&mut decoder);
    assert!(blocks.iter().all(|block| block.rate == 8_000));
    assert!(blocks.iter().all(|block| block.channels == 2));
    let frames: usize = blocks.iter().map(Block::frames).sum();
    assert_eq!(frames, 8_000);
    assert_eq!(frame_of(blocks[0].samples[0]), 0);
    assert_eq!(frame_of(blocks[0].samples[2]), 1);
}

#[test]
fn compressed_sounds_and_a_soundtrack_decode_to_about_their_length() {
    for name in ["tone.mp3", "tone.flac", "tone.ogg", "tone.m4a", "clip.mp4"] {
        let mut decoder = opened(name, &fixture(name)).unwrap();
        let blocks = blocks(&mut decoder);
        let length = ms(&blocks);
        assert!((900..=1_250).contains(&length), "{name}: {length} ms");
        let rate = blocks[0].rate;
        assert!((1_000..=48_000).contains(&rate), "{name}: {rate}");
        assert!(blocks.iter().all(|block| block.rate == rate), "{name}");
        let loudest = blocks
            .iter()
            .flat_map(|block| block.samples.iter())
            .fold(0.0_f32, |most, sample| most.max(sample.abs()));
        assert!(loudest > 0.05, "{name}: {loudest}");
    }
}

#[test]
fn a_seek_lands_where_it_was_asked() {
    let mut decoder = opened("a.wav", &wav(16_000, 1, 8_000)).unwrap();
    assert_eq!(decoder.seek(1_500).unwrap(), Seeked::There);
    let blocks = blocks(&mut decoder);
    assert_eq!(frame_of(blocks[0].samples[0]), 12_000);
    let frames: usize = blocks.iter().map(Block::frames).sum();
    assert_eq!(frames, 4_000);
}

#[test]
fn a_seek_in_a_compressed_sound_lands_within_a_block() {
    for name in ["tone.mp3", "tone.flac", "tone.ogg", "tone.m4a"] {
        let whole = ms(&blocks(&mut opened(name, &fixture(name)).unwrap()));
        let mut decoder = opened(name, &fixture(name)).unwrap();
        assert_eq!(decoder.seek(500).unwrap(), Seeked::There);
        let blocks = blocks(&mut decoder);
        let most = blocks
            .iter()
            .map(|block| block.frames() as u64 * 1_000 / u64::from(block.rate))
            .max()
            .unwrap();
        let left = ms(&blocks);
        let expected = whole - 500;
        assert!(
            left.abs_diff(expected) <= most + 1,
            "{name}: {left} ms left of {whole}, a block is {most}"
        );
    }
}

#[test]
fn a_long_sound_is_read_a_bounded_block_at_a_time() {
    // A minute at 8 kHz: nearly a megabyte, never decoded at once.
    let mut decoder = opened("long.wav", &wav(480_000, 1, 8_000)).unwrap();
    let mut frames = 0;
    let mut count = 0;
    while let Some(block) = decoder.next_block().unwrap() {
        assert!(block.frames() <= 8_192, "{}", block.frames());
        frames += block.frames();
        count += 1;
    }
    assert_eq!(frames, 480_000);
    assert!(count > 50, "{count} blocks");
}

#[test]
fn damaged_files_are_errors_in_words() {
    let not_sound = opened("noise.wav", b"this is not a sound").err().unwrap();
    assert!(
        not_sound.starts_with("it isn't a sound PolyWright reads"),
        "{not_sound}"
    );
    let silent = opened("mute.mp4", &fixture("silent.mp4")).err().unwrap();
    assert_eq!(silent, "it has no sound");
    let alac = opened("alac.m4a", &fixture("alac.m4a")).err().unwrap();
    assert!(
        alac.starts_with("it isn't a sound PolyWright reads"),
        "{alac}"
    );
    let folder = tempfile::tempdir().unwrap();
    let missing = Decoder::open(&folder.path().join("gone.wav"))
        .err()
        .unwrap();
    assert!(missing.starts_with("it couldn't be opened"), "{missing}");
    let flac = fixture("tone.flac");
    assert!(opened("head.flac", &flac[..20]).is_err());
}

#[test]
fn a_cut_or_worn_sound_plays_what_it_can() {
    let flac = fixture("tone.flac");
    let cut = ms(&blocks(
        &mut opened("cut.flac", &flac[..flac.len() - 100]).unwrap(),
    ));
    assert!(cut < 950, "{cut}");
    let mut worn = flac.clone();
    for byte in &mut worn[flac.len() / 3..flac.len() / 2] {
        *byte = !*byte;
    }
    let left = ms(&blocks(&mut opened("worn.flac", &worn).unwrap()));
    assert!(left > 0, "{left}");
}

/// A file that fails to read past `fail` bytes.
struct Failing {
    /// The bytes.
    file: Cursor<Vec<u8>>,
    /// Where reading fails.
    fail: u64,
}

impl Read for Failing {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.file.position() >= self.fail {
            return Err(io::Error::other("the disk went away"));
        }
        let room = (self.fail - self.file.position()) as usize;
        let len = buf.len().min(room);
        self.file.read(&mut buf[..len])
    }
}

impl Seek for Failing {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.file.seek(to)
    }
}

impl MediaSource for Failing {
    fn is_seekable(&self) -> bool {
        true
    }

    fn byte_len(&self) -> Option<u64> {
        Some(self.file.get_ref().len() as u64)
    }
}

#[test]
fn a_read_that_fails_partway_is_an_error_in_words() {
    let bytes = wav(480_000, 1, 8_000);
    let source = Failing {
        file: Cursor::new(bytes),
        fail: 200_000,
    };
    let mut decoder = Decoder::new(Box::new(source), &hint("wav"), None).unwrap();
    let error = loop {
        match decoder.next_block() {
            Ok(Some(_)) => {}
            Ok(None) => panic!("it read to the end"),
            Err(error) => break error,
        }
    };
    assert!(
        error.starts_with("it couldn't be read to the end"),
        "{error}"
    );
}

/// A hint of the container `extension`.
fn hint(extension: &str) -> Hint {
    let mut hint = Hint::new();
    hint.with_extension(extension);
    hint
}

#[test]
fn a_seek_past_the_end_says_so_and_is_no_failure() {
    let mut decoder = opened("a.wav", &wav(800, 1, 8_000)).unwrap();
    assert_eq!(decoder.seek(60_000).unwrap(), Seeked::PastTheEnd);
}

/// A sound that can't be sought in.
struct Unseekable(Cursor<Vec<u8>>);

impl Read for Unseekable {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.0.read(buf)
    }
}

impl Seek for Unseekable {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.0.seek(to)
    }
}

impl MediaSource for Unseekable {
    fn is_seekable(&self) -> bool {
        false
    }

    fn byte_len(&self) -> Option<u64> {
        None
    }
}

#[test]
fn a_sound_that_cant_be_sought_in_says_so() {
    let source = Unseekable(Cursor::new(wav(8_000, 1, 8_000)));
    let mut decoder = Decoder::new(Box::new(source), &hint("wav"), None).unwrap();
    // Forward it reads on to there; back is out of its reach.
    assert_eq!(decoder.seek(900).unwrap(), Seeked::There);
    let error = decoder.seek(100).unwrap_err();
    assert!(
        error.starts_with("it can't be played from there"),
        "{error}"
    );
}

#[test]
fn a_sound_read_within_limits_stops_past_them() {
    let few = Limits {
        packets: 1,
        budget: Duration::from_secs(60),
    };
    let source = Box::new(Cursor::new(wav(480_000, 1, 8_000)));
    let mut decoder = Decoder::new(source, &hint("wav"), Some(few)).unwrap();
    assert!(decoder.next_block().unwrap().is_some());
    assert_eq!(decoder.next_block().unwrap_err(), "it is too long to read");
    let none = Limits {
        packets: usize::MAX,
        budget: Duration::ZERO,
    };
    let source = Box::new(Cursor::new(wav(800, 1, 8_000)));
    let mut decoder = Decoder::new(source, &hint("wav"), Some(none)).unwrap();
    assert_eq!(decoder.next_block().unwrap_err(), "it is too long to read");
}

#[test]
fn a_sound_that_doesnt_say_how_fast_it_plays_is_refused() {
    // Its rate and byte rate zeroed: it decodes a block at none.
    let mut no_rate = wav(8, 1, 8_000);
    no_rate[24..32].fill(0);
    let source = Box::new(Cursor::new(no_rate));
    let mut decoder = Decoder::new(source, &hint("wav"), None).unwrap();
    assert_eq!(
        decoder.next_block().unwrap_err(),
        "it doesn't say how fast it plays"
    );
}

#[test]
fn the_clock_counts_each_run_at_its_own_rate() {
    // A second at 1 kHz, a second at 48 kHz, then half a second at 1 kHz.
    let mut clock = Clock::default();
    assert_eq!(clock.ms(), 0);
    clock.add(1_000, 1_000);
    clock.add(48_000, 48_000);
    clock.add(500, 1_000);
    assert_eq!(clock.ms(), 2_500);
}
