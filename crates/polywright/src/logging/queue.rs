//! The non-blocking writer behind the log subscriber.
//!
//! A line is formatted on whichever thread logs, the UI thread included (its
//! slow-frame warning, and the wgpu and winit records bridged from the `log`
//! crate). It is not written there: [`LogQueue`] hands each formatted line to
//! a bounded queue with `try_send`, and the [`LOG_THREAD`] writes the queue
//! out. A paused terminal (Ctrl-S) or a parent that never reads a piped stderr
//! stalls only that thread, never the window.
//!
//! When the queue is full the line is dropped and counted, and the next line
//! that fits is preceded by an "N log lines dropped" notice.
//! [`LogQueue::wait_until_written`] waits, up to a time limit, for the thread
//! to write what is queued, so a normal exit loses nothing.

use std::io::{self, Write};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::Duration;

use tracing_subscriber::fmt::MakeWriter;

/// How many formatted lines may wait for the [`LOG_THREAD`] before new lines
/// are dropped.
pub const QUEUE_LINES: usize = 1024;

/// The name of the thread that writes queued lines.
pub const LOG_THREAD: &str = "polywright-log";

/// Starts a job on a new thread and returns without waiting for it:
/// [`spawn_log_thread`] in the binary, a fake in tests.
pub type Spawn = dyn Fn(Box<dyn FnOnce() + Send>) -> io::Result<()>;

/// A [`MakeWriter`] whose writers queue each line for the [`LOG_THREAD`]
/// instead of writing it, so logging never blocks the thread that logs.
///
/// Clones share one queue. The thread runs until every clone is dropped.
#[derive(Clone)]
pub struct LogQueue {
    /// Where formatted lines go.
    lines: SyncSender<Vec<u8>>,
    /// The counts the writers and the thread share.
    progress: Arc<Progress>,
}

/// What the writers and the [`LOG_THREAD`] share.
#[derive(Default)]
struct Progress {
    /// Lines the queue has accepted, notices included.
    queued: AtomicU64,
    /// Lines the thread has finished writing.
    written: AtomicU64,
    /// Lines refused since the last "dropped" notice was queued.
    dropped: AtomicUsize,
    /// Taken by the thread before it signals [`Self::wrote`], so a waiter
    /// that has just checked [`Self::written`] cannot miss the signal.
    lock: Mutex<()>,
    /// Signalled each time the thread finishes a line.
    wrote: Condvar,
}

impl LogQueue {
    /// A queue of `capacity` lines, written to `sink` in order by a thread
    /// that `spawn` starts. Fails, starting nothing, if `spawn` does.
    pub fn start(sink: Box<dyn Write + Send>, capacity: usize, spawn: &Spawn) -> io::Result<Self> {
        let (lines, queued) = mpsc::sync_channel(capacity);
        let queue = Self {
            lines,
            progress: Arc::default(),
        };
        let progress = Arc::clone(&queue.progress);
        spawn(Box::new(move || write_out(queued, sink, &progress)))?;
        Ok(queue)
    }

    /// Wait up to `timeout` for the thread to write every line queued so far.
    ///
    /// Returns as soon as it has, at once if nothing is queued, and after
    /// `timeout` if the output is stuck. Lines that other threads queue while
    /// it waits are not waited for.
    pub fn wait_until_written(&self, timeout: Duration) {
        let target = self.progress.queued.load(Ordering::SeqCst);
        let lock = self
            .progress
            .lock
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let behind = |_: &mut ()| self.progress.written.load(Ordering::SeqCst) < target;
        drop(
            self.progress
                .wrote
                .wait_timeout_while(lock, timeout, behind),
        );
    }

    /// Queue `line`, after a notice of any lines dropped before it. Never
    /// waits: if the queue is full, the line is dropped and counted instead.
    fn send(&self, line: Vec<u8>) {
        let dropped = self.progress.dropped.swap(0, Ordering::Relaxed);
        if dropped > 0 && !self.enqueue(dropped_notice(dropped)) {
            // Still full: this line goes too, and the notice waits for the
            // next line that fits.
            self.progress
                .dropped
                .fetch_add(dropped + 1, Ordering::Relaxed);
        } else if !self.enqueue(line) {
            self.progress.dropped.fetch_add(1, Ordering::Relaxed);
        }
    }

    /// Offer `entry` to the queue without waiting; whether it was taken.
    fn enqueue(&self, entry: Vec<u8>) -> bool {
        let accepted = self.lines.try_send(entry).is_ok();
        self.progress
            .queued
            .fetch_add(u64::from(accepted), Ordering::SeqCst);
        accepted
    }
}

impl<'a> MakeWriter<'a> for LogQueue {
    type Writer = &'a LogQueue;

    fn make_writer(&'a self) -> Self::Writer {
        self
    }
}

impl Write for &LogQueue {
    /// Queue `line` without waiting, dropping it if the queue is full.
    /// Always reports the whole line written.
    fn write(&mut self, line: &[u8]) -> io::Result<usize> {
        self.send(line.to_vec());
        Ok(line.len())
    }

    /// Nothing to do: lines are queued as they are written.
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Start `job` on a new thread named [`LOG_THREAD`], detached.
pub fn spawn_log_thread(job: Box<dyn FnOnce() + Send>) -> io::Result<()> {
    std::thread::Builder::new()
        .name(LOG_THREAD.to_string())
        .spawn(job)
        .map(drop)
}

/// The [`LOG_THREAD`]'s loop: write each queued line to `sink` until every
/// writer is gone.
fn write_out(lines: Receiver<Vec<u8>>, mut sink: Box<dyn Write + Send>, progress: &Progress) {
    for line in lines {
        // A failed write (a closed stderr) loses the line: there is nowhere
        // left to report it.
        let _ = sink.write_all(&line);
        let _ = sink.flush();
        progress.written.fetch_add(1, Ordering::SeqCst);
        drop(progress.lock.lock());
        progress.wrote.notify_all();
    }
}

/// The line reporting `count` dropped lines.
fn dropped_notice(count: usize) -> Vec<u8> {
    let noun = if count == 1 { "line" } else { "lines" };
    format!("{count} log {noun} dropped: stderr was not keeping up\n").into_bytes()
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::{Sender, TryRecvError};
    use std::time::Instant;

    use polywright_testkit::Recorder;

    use super::*;

    /// A queue over a bare channel, with no thread: the test reads it.
    fn bare(capacity: usize) -> (LogQueue, Receiver<Vec<u8>>) {
        let (lines, queued) = mpsc::sync_channel(capacity);
        let queue = LogQueue {
            lines,
            progress: Arc::default(),
        };
        (queue, queued)
    }

    /// The next `count` queued entries, as text.
    fn take(queued: &Receiver<Vec<u8>>, count: usize) -> Vec<String> {
        (0..count)
            .map(|_| String::from_utf8(queued.try_recv().unwrap()).unwrap())
            .collect()
    }

    /// Write `line` the way the subscriber does: one `write_all` through a
    /// fresh writer.
    fn log(queue: &LogQueue, line: &str) {
        queue.make_writer().write_all(line.as_bytes()).unwrap();
    }

    fn notice(count: usize) -> String {
        String::from_utf8(dropped_notice(count)).unwrap()
    }

    #[test]
    fn a_full_queue_drops_lines_and_reports_them_once_there_is_room() {
        let (queue, queued) = bare(2);
        for line in ["a\n", "b\n", "c\n", "d\n"] {
            log(&queue, line);
        }
        assert_eq!(take(&queued, 1), ["a\n"], "c and d were dropped");

        // One slot: the notice fits, the line does not.
        log(&queue, "e\n");
        assert_eq!(take(&queued, 2), ["b\n".to_string(), notice(2)]);

        log(&queue, "f\n");
        assert_eq!(take(&queued, 2), [notice(1), "f\n".to_string()]);
        assert_eq!(queued.try_recv(), Err(TryRecvError::Empty));
        assert_eq!(queue.progress.queued.load(Ordering::SeqCst), 5);
        assert_eq!(queue.progress.dropped.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn the_notice_names_the_count() {
        assert_eq!(notice(1), "1 log line dropped: stderr was not keeping up\n");
        assert_eq!(
            notice(1024),
            "1024 log lines dropped: stderr was not keeping up\n"
        );
    }

    #[test]
    fn writing_reports_the_whole_line_and_flushing_does_nothing() {
        let (queue, queued) = bare(1);
        let mut writer = queue.make_writer();
        assert_eq!(writer.write(b"full\n").unwrap(), 5);
        assert_eq!(writer.write(b"dropped\n").unwrap(), 8);
        writer.flush().unwrap();
        assert_eq!(take(&queued, 1), ["full\n"]);
    }

    /// A sink that records each line and the thread that wrote it.
    struct Captured(Recorder<(Option<String>, String)>);

    impl Write for Captured {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            let thread = std::thread::current().name().map(str::to_string);
            self.0
                .push((thread, String::from_utf8_lossy(buf).into_owned()));
            Ok(buf.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn the_log_thread_writes_every_line_in_order() {
        let written = Recorder::new();
        let sink = Box::new(Captured(written.clone()));
        let queue = LogQueue::start(sink, QUEUE_LINES, &spawn_log_thread).unwrap();
        let lines: Vec<String> = (0..100).map(|i| format!("line {i}\n")).collect();
        for line in &lines {
            log(&queue, line);
        }
        queue.wait_until_written(Duration::from_secs(30));

        let expected: Vec<(Option<String>, String)> = lines
            .into_iter()
            .map(|line| (Some(LOG_THREAD.to_string()), line))
            .collect();
        assert_eq!(written.take(), expected);
    }

    #[test]
    fn waiting_with_nothing_queued_returns_at_once() {
        let queue = LogQueue::start(Box::new(io::sink()), 1, &spawn_log_thread).unwrap();
        let started = Instant::now();
        queue.wait_until_written(Duration::from_secs(30));
        assert!(started.elapsed() < Duration::from_secs(5), "did not wait");
    }

    /// A sink that, on each write, reports that it started, then blocks
    /// until `gate`'s sender is dropped: a paused terminal.
    struct Stuck {
        started: Sender<()>,
        gate: Receiver<()>,
        lines: Recorder<String>,
    }

    impl Write for Stuck {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            let _ = self.started.send(());
            let _ = self.gate.recv();
            self.lines.push(String::from_utf8_lossy(buf).into_owned());
            Ok(buf.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn stuck_output_never_blocks_a_writer_and_loses_only_the_overflow() {
        let (started, writing) = mpsc::channel();
        let (release, gate) = mpsc::channel();
        let lines = Recorder::new();
        let sink = Box::new(Stuck {
            started,
            gate,
            lines: lines.clone(),
        });
        let queue = LogQueue::start(sink, 4, &spawn_log_thread).unwrap();

        log(&queue, "first\n");
        writing.recv().unwrap(); // The thread holds "first", the queue is empty.
        let burst: Vec<String> = (0..10).map(|i| format!("burst {i}\n")).collect();
        for line in &burst {
            log(&queue, line);
        }
        assert_eq!(queue.progress.dropped.load(Ordering::SeqCst), 6);

        let waited = Instant::now();
        queue.wait_until_written(Duration::from_millis(20));
        assert!(waited.elapsed() >= Duration::from_millis(20), "gave up");
        assert_eq!(queue.progress.written.load(Ordering::SeqCst), 0);

        drop(release);
        queue.wait_until_written(Duration::from_secs(30));
        log(&queue, "after\n");
        queue.wait_until_written(Duration::from_secs(30));

        let mut expected = vec!["first\n".to_string()];
        expected.extend_from_slice(&burst[..4]);
        expected.extend([notice(6), "after\n".to_string()]);
        assert_eq!(lines.take(), expected);
    }
}
