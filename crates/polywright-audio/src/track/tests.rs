//! Tracks played through a fake output: what was asked to play and from
//! where, one at a time, where it is as its samples are taken, and how it
//! ends. Nothing here opens a device: each stream comes back to the test,
//! which takes its samples itself.

use std::sync::mpsc::{self, Receiver};

use super::*;
use crate::fixtures::{file, fixture, frame_of, wav};

/// A player whose output hands each stream back to the test.
fn player() -> (TrackPlayer, Receiver<TrackStream>) {
    let (sent, streams) = mpsc::channel();
    let sent = Mutex::new(sent);
    let output: TrackOutput = Arc::new(move |stream| {
        let _ = sent.lock().unwrap().send(stream);
    });
    (TrackPlayer::new(output), streams)
}

/// The next sound sample of `stream`, waiting out the silence while a
/// block is decoded; `None` at its end.
fn sample(stream: &mut TrackStream) -> Option<f32> {
    if !stream.ready() {
        return stream.next_sample();
    }
    stream.next_sample()
}

/// Take `frames` frames of sound from `stream`.
fn take(stream: &mut TrackStream, frames: usize) -> Vec<f32> {
    let wanted = frames * usize::from(stream.channels());
    (0..wanted).map_while(|_| sample(stream)).collect()
}

#[test]
fn a_play_starts_where_it_was_asked() {
    let folder = tempfile::tempdir().unwrap();
    let path = file(&folder, "a.wav", &wav(16_000, 2, 8_000));
    let (player, streams) = player();
    assert_eq!(player.heard(), Heard::Quiet);
    player.play(&path, 1_000).unwrap();
    let mut stream = streams.recv().unwrap();
    assert_eq!((stream.channels(), stream.rate()), (2, 8_000));
    assert_eq!(player.heard(), Heard::Playing(1_000));
    let first = take(&mut stream, 1);
    assert_eq!(frame_of(first[0]), 8_000);
    assert_eq!(frame_of(first[1]), 8_000);
}

#[test]
fn where_it_is_moves_only_as_samples_are_taken() {
    let folder = tempfile::tempdir().unwrap();
    let path = file(&folder, "a.wav", &wav(16_000, 1, 8_000));
    let (player, streams) = player();
    player.play(&path, 0).unwrap();
    let mut stream = streams.recv().unwrap();
    assert_eq!(player.heard(), Heard::Playing(0));
    take(&mut stream, 4_000);
    assert_eq!(player.heard(), Heard::Playing(500));
    take(&mut stream, 4_000);
    assert_eq!(player.heard(), Heard::Playing(1_000));
}

#[test]
fn the_end_is_heard_where_it_ended() {
    let folder = tempfile::tempdir().unwrap();
    let path = file(&folder, "a.wav", &wav(16_000, 1, 8_000));
    let (player, streams) = player();
    player.play(&path, 1_500).unwrap();
    let mut stream = streams.recv().unwrap();
    let rest = take(&mut stream, 100_000);
    assert_eq!(rest.len(), 4_000);
    assert_eq!(stream.next_sample(), None);
    assert_eq!(player.heard(), Heard::Ended(2_000));
    assert!(!stream.ready());
}

#[test]
fn a_second_play_stops_the_first() {
    let folder = tempfile::tempdir().unwrap();
    let one = file(&folder, "one.wav", &wav(16_000, 1, 8_000));
    let two = file(&folder, "two.wav", &wav(8_000, 1, 8_000));
    let (player, streams) = player();
    player.play(&one, 0).unwrap();
    let mut first = streams.recv().unwrap();
    take(&mut first, 10);
    player.play(&two, 250).unwrap();
    assert_eq!(first.next_sample(), None, "the first stops");
    let mut second = streams.recv().unwrap();
    assert_eq!(frame_of(take(&mut second, 1)[0]), 2_000);
    assert_eq!(player.heard(), Heard::Playing(250));
}

#[test]
fn a_stop_ends_the_stream_and_is_quiet() {
    let folder = tempfile::tempdir().unwrap();
    let path = file(&folder, "a.wav", &wav(80_000, 1, 8_000));
    let (player, streams) = player();
    player.play(&path, 0).unwrap();
    let mut stream = streams.recv().unwrap();
    take(&mut stream, 800);
    player.stop();
    assert_eq!(stream.next_sample(), None);
    assert_eq!(player.heard(), Heard::Quiet);
    // Stopping again, or with nothing playing, does nothing.
    player.stop();
    drop(stream);
}

#[test]
fn a_file_that_cant_be_read_is_heard_as_failed() {
    let folder = tempfile::tempdir().unwrap();
    let path = file(&folder, "noise.wav", b"not a sound at all");
    let (player, streams) = player();
    player.play(&path, 0).unwrap();
    player.wait();
    assert!(streams.try_recv().is_err(), "it never reaches the output");
    let Heard::Failed(why) = player.heard() else {
        panic!("{:?}", player.heard());
    };
    assert!(
        why.starts_with("This sound can't be played: it isn't a sound"),
        "{why}"
    );
    assert!(why.ends_with('.'), "{why}");
}

#[test]
fn an_empty_sound_ends_at_once() {
    let folder = tempfile::tempdir().unwrap();
    let path = file(&folder, "empty.wav", &wav(0, 1, 8_000));
    let (player, _streams) = player();
    player.play(&path, 0).unwrap();
    player.wait();
    let heard = player.heard();
    assert!(
        matches!(heard, Heard::Ended(0) | Heard::Failed(_)),
        "{heard:?}"
    );
    // Waiting with nothing being decoded returns at once.
    player.wait();
}

#[test]
fn with_no_output_a_play_says_so_and_plays_nothing() {
    let folder = tempfile::tempdir().unwrap();
    let path = file(&folder, "a.wav", &wav(800, 1, 8_000));
    let player = TrackPlayer::silent();
    assert_eq!(player.play(&path, 0), Err(NO_OUTPUT.to_owned()));
    assert_eq!(player.heard(), Heard::Quiet);
}

#[test]
fn a_compressed_sound_plays_to_its_end() {
    let folder = tempfile::tempdir().unwrap();
    let path = file(&folder, "tone.mp3", &fixture("tone.mp3"));
    let (player, streams) = player();
    player.play(&path, 0).unwrap();
    let mut stream = streams.recv().unwrap();
    let frames = take(&mut stream, 1_000_000).len() / usize::from(stream.channels());
    let Heard::Ended(ms) = player.heard() else {
        panic!("{:?}", player.heard());
    };
    assert_eq!(ms, frames as u64 * 1_000 / u64::from(stream.rate()));
    assert!((900..=1_250).contains(&ms), "{ms}");
}

#[test]
fn a_play_from_at_or_past_the_end_is_silence_ended_there() {
    let folder = tempfile::tempdir().unwrap();
    let path = file(&folder, "a.wav", &wav(800, 1, 8_000));
    let (player, streams) = player();
    player.play(&path, 600_000).unwrap();
    player.wait();
    assert_eq!(player.heard(), Heard::Ended(600_000));
    assert!(streams.try_recv().is_err(), "nothing reaches the output");
}

/// `samples` of one channel at `rate`.
fn mono(samples: Vec<f32>, rate: u32) -> Block {
    Block {
        samples,
        rate,
        channels: 1,
    }
}

/// A stream fed by hand, starting with `first`.
fn by_hand(
    first: Block,
) -> (
    TrackStream,
    SyncSender<Result<Block, String>>,
    Arc<Progress>,
) {
    let (blocks, received) = sync_channel(AHEAD);
    let progress = Arc::new(Progress::new(0));
    let stream = TrackStream::new(first, received, Arc::clone(&progress), 0);
    (stream, blocks, progress)
}

#[test]
fn silence_fills_a_wait_and_each_block_plays_at_its_own_rate() {
    let (mut stream, blocks, progress) = by_hand(mono(vec![0.5], 4));
    assert_eq!((stream.rate(), stream.span_left()), (4, 1));
    assert_eq!(stream.next_sample(), Some(0.5));
    assert_eq!(progress.heard(), Heard::Playing(250));
    // The next block isn't decoded yet: a frame of silence, which counts
    // for nothing.
    assert_eq!(stream.span_left(), 1);
    assert_eq!(stream.next_sample(), Some(0.0));
    assert_eq!(progress.heard(), Heard::Playing(250));
    // A block at another rate: it plays at its own, and is counted so.
    blocks.send(Ok(mono(vec![0.25, 0.75], 8))).unwrap();
    assert_eq!(stream.next_sample(), Some(0.0), "the silence ends first");
    assert_eq!((stream.rate(), stream.span_left()), (8, 2));
    assert_eq!(stream.next_sample(), Some(0.25));
    assert_eq!(progress.heard(), Heard::Playing(375));
    blocks.send(Err("it broke".to_owned())).unwrap();
    assert_eq!(stream.next_sample(), Some(0.75));
    assert_eq!(
        progress.heard(),
        Heard::Failed("This sound can't be played: it broke.".to_owned())
    );
    assert_eq!(stream.next_sample(), None);
    assert_eq!(stream.span_left(), 0);
    // A failure isn't undone by the end.
    progress.end();
    assert!(matches!(progress.heard(), Heard::Failed(_)));
}

#[test]
fn a_change_of_channels_waits_for_a_whole_frame() {
    let stereo = Block {
        samples: vec![0.5, 0.5],
        rate: 4,
        channels: 2,
    };
    let (mut stream, blocks, progress) = by_hand(stereo);
    assert_eq!(stream.channels(), 2);
    assert_eq!(stream.next_sample(), Some(0.5));
    assert_eq!(progress.heard(), Heard::Playing(0), "half a frame is none");
    assert_eq!(stream.next_sample(), Some(0.5));
    assert_eq!(stream.next_sample(), Some(0.0));
    blocks.send(Ok(mono(vec![0.25], 4))).unwrap();
    // The frame of silence is finished before the mono block starts.
    assert_eq!(stream.next_sample(), Some(0.0));
    assert_eq!(stream.channels(), 1);
    assert_eq!(stream.next_sample(), Some(0.25));
    assert_eq!(progress.heard(), Heard::Playing(500));
}

#[test]
fn ready_waits_out_the_silence_to_what_comes_next() {
    let (mut stream, blocks, progress) = by_hand(mono(vec![0.5], 4));
    assert!(stream.ready(), "a block is there");
    stream.next_sample();
    blocks.send(Err("it broke".to_owned())).unwrap();
    assert!(!stream.ready());
    assert!(matches!(progress.heard(), Heard::Failed(_)));
    let (mut stream, blocks, progress) = by_hand(mono(vec![0.5], 4));
    stream.next_sample();
    drop(blocks);
    assert!(!stream.ready());
    assert_eq!(progress.heard(), Heard::Ended(250));
}

#[test]
fn a_stopped_stream_has_nothing_left() {
    let (mut stream, _blocks, progress) = by_hand(mono(vec![0.5, 0.5], 4));
    progress.stopped.store(true, Ordering::Release);
    assert_eq!(stream.span_left(), 0);
    assert_eq!(stream.next_sample(), None);
}

#[test]
fn a_poisoned_player_still_plays_and_stops() {
    let folder = tempfile::tempdir().unwrap();
    let path = file(&folder, "a.wav", &wav(8_000, 1, 8_000));
    let (player, streams) = player();
    let player = Arc::new(player);
    let poisoner = Arc::clone(&player);
    let _ = std::thread::spawn(move || {
        let _held = poisoner.now.lock().unwrap();
        panic!("poison the lock");
    })
    .join();
    player.play(&path, 0).unwrap();
    let mut stream = streams.recv().unwrap();
    take(&mut stream, 1);
    player.stop();
    assert_eq!(player.heard(), Heard::Quiet);
}
