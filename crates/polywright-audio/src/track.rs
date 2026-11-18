//! Sound files played through an output the binary supplies, one at a
//! time ([`TrackPlayer`]).
//!
//! Playing a file starts a thread that opens it, moves to the time asked,
//! and decodes it a block at a time ([`crate::Decoder`]), keeping at most
//! [`AHEAD`] blocks ahead of what is heard. Once the first block is
//! decoded, the [`TrackStream`] that hands the samples out goes to the
//! [`TrackOutput`]: the binary adds it to the mixer its cues play through;
//! a test pulls the samples itself. Nothing here touches an audio device.
//!
//! ```mermaid
//! flowchart LR
//!   ui[play from a time] --> player[TrackPlayer]
//!   player -->|thread| decoder[Decoder: open, seek, blocks]
//!   decoder -->|first block| stream[TrackStream]
//!   decoder -->|later blocks, bounded| stream
//!   stream --> output[TrackOutput: the mixer]
//!   stream -->|frames handed out| progress[where it is]
//!   progress --> ui
//! ```
//!
//! Where it is counts the frames the stream handed out, block by block at
//! each block's rate ([`crate::Clock`]), from the time it started at; the
//! window reads it with atomics, never holding a lock across a frame. A
//! play from at or past the sound's end is silence that has ended there.

use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, TryRecvError, sync_channel};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::thread::JoinHandle;

use crate::decode::{Block, Clock, Decoder, Seeked};

/// What a play says when there is no output to play through.
pub const NO_OUTPUT: &str = "This computer has no sound output.";

/// How many decoded blocks wait ahead of what is heard.
pub const AHEAD: usize = 8;

/// Where a stream's sound goes: the binary's mixer, or a test.
pub type TrackOutput = Arc<dyn Fn(TrackStream) + Send + Sync>;

/// What the player hears of the track it was last asked to play.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Heard {
    /// Nothing: none was asked for, or it was stopped.
    Quiet,
    /// It plays, this many milliseconds in.
    Playing(u64),
    /// It played to its end, this many milliseconds in.
    Ended(u64),
    /// It couldn't be played, for this reason.
    Failed(String),
}

/// Where a track has got to, shared by the player, its decoding thread
/// and its stream.
#[derive(Debug, Default)]
struct Progress {
    /// Set when it is stopped: the stream ends and the decoding with it.
    stopped: AtomicBool,
    /// How far it has played, in milliseconds.
    ms: AtomicU64,
    /// [`PLAYING`], [`ENDED`] or [`FAILED`].
    state: AtomicU8,
    /// Why it failed, once it has.
    failure: OnceLock<String>,
}

/// It plays (or is about to).
const PLAYING: u8 = 0;
/// It played to its end.
const ENDED: u8 = 1;
/// It failed.
const FAILED: u8 = 2;

impl Progress {
    /// A track starting `from_ms` milliseconds in.
    fn new(from_ms: u64) -> Self {
        Self {
            ms: AtomicU64::new(from_ms),
            ..Self::default()
        }
    }

    /// It played to its end.
    fn end(&self) {
        let _ = self
            .state
            .compare_exchange(PLAYING, ENDED, Ordering::AcqRel, Ordering::Acquire);
    }

    /// It couldn't go on, because of `why`.
    fn fail(&self, why: String) {
        let _ = self
            .failure
            .set(format!("This sound can't be played: {why}."));
        self.state.store(FAILED, Ordering::Release);
    }

    /// Whether it was stopped.
    fn stopped(&self) -> bool {
        self.stopped.load(Ordering::Acquire)
    }

    /// What is heard of it.
    fn heard(&self) -> Heard {
        let ms = self.ms.load(Ordering::Acquire);
        match self.state.load(Ordering::Acquire) {
            PLAYING => Heard::Playing(ms),
            ENDED => Heard::Ended(ms),
            _ => Heard::Failed(self.failure.get().cloned().unwrap_or_default()),
        }
    }
}

/// One track's samples, handed out as the output takes them.
///
/// It hands out one span at a time: a decoded block, at that block's own
/// rate and channels, or, while the next block is still being decoded, a
/// frame of silence at the last one's (which doesn't count towards where
/// it is). [`TrackStream::span_left`] says how long the current span
/// holds, so an output knows when the rate or the channels may change.
/// It ends at the track's end, at a failure, or when it is stopped.
pub struct TrackStream {
    /// The span being handed out: a block, or a frame of silence.
    span: Block,
    /// Whether the span is silence.
    silent: bool,
    /// The next sample of it.
    at: usize,
    /// Whether it ended (at the track's end, or a failure).
    ended: bool,
    /// The blocks decoded after it, or why decoding failed.
    blocks: Receiver<Result<Block, String>>,
    /// Where the track has got to.
    progress: Arc<Progress>,
    /// Where it started, in milliseconds.
    from_ms: u64,
    /// How long the blocks handed out play, each at its own rate.
    clock: Clock,
}

impl TrackStream {
    /// A stream that starts `from_ms` in with `first`, then hands out
    /// `blocks`, keeping `progress`.
    fn new(
        first: Block,
        blocks: Receiver<Result<Block, String>>,
        progress: Arc<Progress>,
        from_ms: u64,
    ) -> Self {
        Self {
            span: first,
            silent: false,
            at: 0,
            ended: false,
            blocks,
            progress,
            from_ms,
            clock: Clock::default(),
        }
    }

    /// How many channels the current span plays in.
    pub fn channels(&self) -> u16 {
        self.span.channels
    }

    /// The current span's rate, in frames a second.
    pub fn rate(&self) -> u32 {
        self.span.rate
    }

    /// How many samples are left of the current span: the rate and the
    /// channels hold until they are handed out. 0 once it has ended.
    pub fn span_left(&self) -> usize {
        match self.ended || self.progress.stopped() {
            true => 0,
            false => self.span.samples.len() - self.at,
        }
    }

    /// The next sample to play, silence while the next block is decoded;
    /// `None` once it ended, failed or was stopped.
    pub fn next_sample(&mut self) -> Option<f32> {
        if self.ended || self.progress.stopped() {
            return None;
        }
        let sample = self.span.samples[self.at];
        self.at += 1;
        let channels = usize::from(self.span.channels);
        if !self.silent && self.at.is_multiple_of(channels) {
            self.clock.add(1, self.span.rate);
            let ms = self.from_ms + self.clock.ms();
            self.progress.ms.store(ms, Ordering::Release);
        }
        if self.at == self.span.samples.len() {
            self.advance();
        }
        Some(sample)
    }

    /// The current span is all handed out: the next block if it is
    /// decoded, a frame of silence while it isn't, or the end.
    fn advance(&mut self) {
        match self.blocks.try_recv() {
            Ok(next) => self.take(next),
            Err(TryRecvError::Empty) => {
                let channels = usize::from(self.span.channels);
                self.span.samples = vec![0.0; channels];
                self.silent = true;
                self.at = 0;
            }
            Err(TryRecvError::Disconnected) => {
                self.progress.end();
                self.ended = true;
            }
        }
    }

    /// Take `next`, the next block or why decoding failed.
    fn take(&mut self, next: Result<Block, String>) {
        match next {
            Ok(block) => {
                self.span = block;
                self.silent = false;
                self.at = 0;
            }
            Err(why) => {
                self.progress.fail(why);
                self.ended = true;
            }
        }
    }

    /// Wait until there is sound to hand out, not silence: `false` when it
    /// has none left. For a reader that may wait, never an audio
    /// callback.
    pub fn ready(&mut self) -> bool {
        if self.silent && !self.ended {
            match self.blocks.recv() {
                Ok(next) => self.take(next),
                Err(_) => {
                    self.progress.end();
                    self.ended = true;
                }
            }
        }
        !self.ended
    }
}

/// Plays sound files, one at a time, through an output the binary
/// supplies.
pub struct TrackPlayer {
    /// Where streams go; `None` when there is no sound output.
    output: Option<TrackOutput>,
    /// The track last asked for.
    now: Mutex<Option<Arc<Progress>>>,
    /// The thread decoding the track last asked for.
    decoding: Mutex<Option<JoinHandle<()>>>,
}

impl TrackPlayer {
    /// A player that sends each track to `output`.
    pub fn new(output: TrackOutput) -> Self {
        Self {
            output: Some(output),
            now: Mutex::new(None),
            decoding: Mutex::new(None),
        }
    }

    /// A player for a computer with no sound output: every play says so.
    pub fn silent() -> Self {
        Self {
            output: None,
            now: Mutex::new(None),
            decoding: Mutex::new(None),
        }
    }

    /// Play the file at `path` from `from_ms` milliseconds in, stopping
    /// the track playing. Err ([`NO_OUTPUT`]) when there is no output.
    /// The file is opened and read on a thread of its own; a file that
    /// can't be read is heard as [`Heard::Failed`].
    pub fn play(&self, path: &Path, from_ms: u64) -> Result<(), String> {
        self.stop();
        let output = self.output.clone().ok_or(NO_OUTPUT)?;
        let progress = Arc::new(Progress::new(from_ms));
        *self.lock() = Some(Arc::clone(&progress));
        let path = path.to_path_buf();
        let thread = std::thread::spawn(move || feed(&path, from_ms, &progress, &output));
        *self.decoding.lock().unwrap_or_else(PoisonError::into_inner) = Some(thread);
        Ok(())
    }

    /// Wait until the track last asked for is no longer being decoded:
    /// it was read to its end, failed, or its stream was let go. For a
    /// caller that may wait, never the window.
    pub fn wait(&self) {
        let thread = self
            .decoding
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(thread) = thread {
            let _ = thread.join();
        }
    }

    /// Stop the track playing, if one is.
    pub fn stop(&self) {
        if let Some(progress) = self.lock().take() {
            progress.stopped.store(true, Ordering::Release);
        }
    }

    /// What is heard of the track last asked for.
    pub fn heard(&self) -> Heard {
        self.lock()
            .as_ref()
            .map_or(Heard::Quiet, |progress| progress.heard())
    }

    /// The track last asked for. A poisoned lock still holds it.
    fn lock(&self) -> std::sync::MutexGuard<'_, Option<Arc<Progress>>> {
        self.now.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Open the file at `path`, move to `from_ms`, hand its stream to
/// `output` once the first block is decoded, then decode the rest into it
/// until it ends, fails, or the stream is let go.
fn feed(path: &Path, from_ms: u64, progress: &Arc<Progress>, output: &TrackOutput) {
    let (mut decoder, first) = match open(path, from_ms) {
        Ok((decoder, Some(first))) => (decoder, first),
        Ok((_, None)) => return progress.end(),
        Err(why) => return progress.fail(why),
    };
    let (blocks, received) = sync_channel(AHEAD);
    output(TrackStream::new(
        first,
        received,
        Arc::clone(progress),
        from_ms,
    ));
    rest(&mut decoder, &blocks);
}

/// The file at `path`, moved to `from_ms`, with its first block there:
/// `None` when it has none from there (a play from at or past its end is
/// silence that has ended there).
fn open(path: &Path, from_ms: u64) -> Result<(Decoder, Option<Block>), String> {
    let mut decoder = Decoder::open(path)?;
    let seeked = match from_ms {
        0 => Ok(Seeked::There),
        from => decoder.seek(from),
    };
    // A seek or a first read that fails says why as the others do.
    let first = seeked.and_then(|seeked| match seeked {
        Seeked::There => decoder.next_block(),
        Seeked::PastTheEnd => Ok(None),
    });
    first.map(|first| (decoder, first))
}

/// Decode the rest of the track into `blocks`, until it ends, fails, or
/// the stream is let go (and with it, the receiving end).
fn rest(decoder: &mut Decoder, blocks: &SyncSender<Result<Block, String>>) {
    loop {
        let next = decoder.next_block().transpose();
        let Some(next) = next else { return };
        let failed = next.is_err();
        if blocks.send(next).is_err() || failed {
            return;
        }
    }
}

#[cfg(test)]
mod tests;
