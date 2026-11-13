//! A run's log as its card shows it, while it runs and once it ended: the
//! last [`MAX_LOG_LINES`] lines it printed, its output and error streams
//! together in the order their lines arrived, kept to [`MAX_LOG_BYTES`]
//! (and a newline between lines) however long a line runs.
//!
//! Each stream's line is a line once its newline arrives; until then it is
//! that stream's open line, shown after the whole ones and completed when
//! the rest of it comes. A carriage return not followed by a newline
//! starts the line again, as a terminal shows it: a progress line a tool
//! redraws shows its newest drawing. The log takes text: the bytes a run
//! prints are decoded before it ([`super::Decoder`]).

use std::collections::VecDeque;

use super::end_at_char;

/// The most lines of a run's log a command keeps for its card.
pub const MAX_LOG_LINES: usize = 200;

/// The most bytes of a run's log a command keeps for its card, besides the
/// newlines between its lines: one line that never ends keeps its last
/// bytes.
pub const MAX_LOG_BYTES: usize = 64 * 1024;

/// The most bytes of one line, or of one stream's open line, the log
/// keeps: its last ones, from a character. Half of [`MAX_LOG_BYTES`], so
/// both streams' open lines together stay within it.
pub const MAX_LINE_BYTES: usize = MAX_LOG_BYTES / 2;

/// Which of a run's streams text came on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stream {
    /// Its standard output.
    Out,
    /// Its standard error.
    Err,
}

impl Stream {
    /// Its place among a run's two streams.
    pub fn at(self) -> usize {
        match self {
            Self::Out => 0,
            Self::Err => 1,
        }
    }
}

/// A stream's line not ended yet.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Open {
    /// What it says since its start, or its last carriage return; may run
    /// to twice [`MAX_LINE_BYTES`] before it is cut back.
    text: String,
    /// Whether its last character was a carriage return: the next says
    /// whether it ended the line (a newline) or starts it again.
    cr: bool,
}

impl Open {
    /// What it shows: its last [`MAX_LINE_BYTES`], from a character.
    fn shown(&self) -> &str {
        end_at_char(&self.text, MAX_LINE_BYTES)
    }
}

/// The end of what a run printed, in the order it arrived.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LogTail {
    /// The whole lines kept, oldest first, each without its newline.
    lines: VecDeque<String>,
    /// The bytes of `lines`.
    bytes: usize,
    /// Each stream's open line ([`Stream::at`]).
    open: [Open; 2],
    /// How many times it changed: a new value means new text.
    changes: u64,
}

impl LogTail {
    /// An empty log.
    pub fn new() -> Self {
        Self::default()
    }

    /// Add `text` that arrived on `stream`: each line it ends joins the
    /// log, the rest stays the stream's open line.
    pub fn push(&mut self, stream: Stream, text: &str) {
        if text.is_empty() {
            return;
        }
        self.changes += 1;
        let at = stream.at();
        for ch in text.chars() {
            let open = &mut self.open[at];
            // A second carriage return keeps the first waiting.
            if open.cr && ch != '\r' {
                open.cr = false;
                if ch == '\n' {
                    self.close(at);
                    continue;
                }
                open.text.clear();
            }
            match ch {
                '\r' => open.cr = true,
                '\n' => self.close(at),
                _ => {
                    open.text.push(ch);
                    if open.text.len() > 2 * MAX_LINE_BYTES {
                        let start = open.text.len() - open.shown().len();
                        open.text.drain(..start);
                    }
                }
            }
        }
        self.trim();
    }

    /// The process that printed it ended: each stream's open line is a
    /// line now (the output stream's first), so what prints next starts
    /// on a line of its own.
    pub fn ended(&mut self) {
        for at in 0..2 {
            self.open[at].cr = false;
            if !self.open[at].text.is_empty() {
                self.changes += 1;
                self.close(at);
            }
        }
        self.trim();
    }

    /// Stream `at`'s open line ends: keep it, its last [`MAX_LINE_BYTES`].
    fn close(&mut self, at: usize) {
        let open = std::mem::take(&mut self.open[at]);
        let line = open.shown().to_owned();
        self.bytes += line.len();
        self.lines.push_back(line);
    }

    /// Drop the oldest lines past [`MAX_LOG_LINES`] (an open line counts
    /// as one) or [`MAX_LOG_BYTES`].
    fn trim(&mut self) {
        let open = self.open.iter().filter(|open| !open.text.is_empty());
        let (count, pending) = open.fold((0, 0), |(count, bytes), open| {
            (count + 1, bytes + open.shown().len())
        });
        // Open lines are two at most, of `MAX_LINE_BYTES` each: past
        // either bound, a whole line is there to drop.
        while self.lines.len() + count > MAX_LOG_LINES || self.bytes + pending > MAX_LOG_BYTES {
            let dropped = self
                .lines
                .pop_front()
                .expect("past a bound, a line is kept");
            self.bytes -= dropped.len();
        }
    }

    /// How many times it changed since it was made: the same number, the
    /// same text.
    pub fn changes(&self) -> u64 {
        self.changes
    }

    /// The log as text: its lines, then each stream's open line (the
    /// output stream's first), one per line, with no newline at the end.
    pub fn text(&self) -> String {
        let open = self
            .open
            .iter()
            .filter(|open| !open.text.is_empty())
            .map(Open::shown);
        let lines: Vec<&str> = self.lines.iter().map(String::as_str).chain(open).collect();
        lines.join("\n")
    }
}

#[cfg(test)]
mod tests;
