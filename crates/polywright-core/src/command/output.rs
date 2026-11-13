//! What a run printed, kept as it arrives and bounded however much it
//! prints ([`RunOutput`]): each stream's bytes decoded as text
//! ([`Decoder`]), its log for the card ([`LogTail`]), the end of each
//! stream as its run item keeps it ([`super::tail`]), and its error lines
//! found line by line ([`ErrorScan`]), the same as [`super::error_lines`]
//! finds in the whole text.

use super::{
    CUT_NOTE, ErrorScan, LogTail, MAX_OUTPUT_BYTES, MAX_SCANNED_BYTES, Stream, end_at_char,
    start_at_char, tail,
};

/// Bytes decoded as text as they arrive, as [`String::from_utf8_lossy`]
/// decodes them whole: a character split between two reads waits for its
/// rest, and bytes that are not text are each marked `�`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Decoder {
    /// The bytes of a character not whole yet: three at most.
    held: Vec<u8>,
}

impl Decoder {
    /// The text `bytes` (after what was held) make, holding back the start
    /// of a character they end inside.
    pub fn decode(&mut self, bytes: &[u8]) -> String {
        let mut input = std::mem::take(&mut self.held);
        input.extend_from_slice(bytes);
        let mut text = String::with_capacity(input.len());
        let mut rest = input.as_slice();
        loop {
            match std::str::from_utf8(rest) {
                Ok(whole) => {
                    text.push_str(whole);
                    break;
                }
                Err(error) => {
                    let (good, after) = rest.split_at(error.valid_up_to());
                    text.push_str(std::str::from_utf8(good).expect("valid up to here"));
                    match error.error_len() {
                        Some(bad) => {
                            text.push('\u{FFFD}');
                            rest = &after[bad..];
                        }
                        None => {
                            self.held = after.to_vec();
                            break;
                        }
                    }
                }
            }
        }
        text
    }

    /// The bytes ended: a character held, never completed, is marked.
    pub fn finish(&mut self) -> &'static str {
        match std::mem::take(&mut self.held).is_empty() {
            true => "",
            false => "\u{FFFD}",
        }
    }
}

/// The end of one stream, as [`tail`] keeps it of the whole.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct StreamTail {
    /// Its end so far: up to twice [`MAX_OUTPUT_BYTES`] before it is cut
    /// back.
    text: String,
    /// Whether its start was cut.
    cut: bool,
}

impl StreamTail {
    /// `text` arrived.
    fn push(&mut self, text: &str) {
        self.text.push_str(text);
        if self.text.len() > 2 * MAX_OUTPUT_BYTES {
            let start = self.text.len() - end_at_char(&self.text, MAX_OUTPUT_BYTES).len();
            self.text.drain(..start);
            self.cut = true;
        }
    }

    /// What [`tail`] gives of the whole stream.
    fn text(&self) -> String {
        match self.cut && self.text.len() <= MAX_OUTPUT_BYTES {
            true => format!("{CUT_NOTE}{}", self.text),
            false => tail(&self.text),
        }
    }
}

/// One stream's lines, as [`str::lines`] gives them, each its first
/// [`MAX_SCANNED_BYTES`] (all an [`ErrorScan`] judges).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Lines {
    /// The line not ended yet, its start.
    line: String,
}

impl Lines {
    /// `text` arrived: each line it ends goes to `each`.
    fn push(&mut self, text: &str, mut each: impl FnMut(&str)) {
        let mut parts = text.split('\n');
        self.add(parts.next().unwrap_or_default());
        for part in parts {
            each(&self.line);
            self.line.clear();
            self.add(part);
        }
    }

    /// Add `part` of the line, as much as fits.
    fn add(&mut self, part: &str) {
        let room = MAX_SCANNED_BYTES - self.line.len();
        self.line.push_str(start_at_char(part, room));
    }

    /// The stream ended: a last line with no newline goes to `each`.
    fn finish(&mut self, each: impl FnOnce(&str)) {
        if !self.line.is_empty() {
            each(&std::mem::take(&mut self.line));
        }
    }
}

/// What a run printed, kept as it arrives: bounded however much it prints.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RunOutput {
    /// Each stream's decoder ([`Stream::at`]).
    decoders: [Decoder; 2],
    /// Both streams' log, for the card.
    log: LogTail,
    /// Each stream's end, for the run item.
    tails: [StreamTail; 2],
    /// Each stream's lines, for its error lines.
    lines: [Lines; 2],
    /// Its error lines.
    scan: ErrorScan,
}

/// What a run printed, once it ended.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Finished {
    /// The end of its output stream ([`tail`]).
    pub stdout: String,
    /// The end of its error stream ([`tail`]).
    pub stderr: String,
    /// Its log ([`LogTail::text`]).
    pub log: String,
    /// Its error lines ([`super::error_lines`]).
    pub errors: Vec<String>,
}

impl RunOutput {
    /// Nothing printed yet by a command that declares `fails_on`
    /// ([`ErrorScan::new`]).
    pub fn new(fails_on: &[String]) -> Self {
        Self {
            scan: ErrorScan::new(fails_on),
            ..Self::default()
        }
    }

    /// `bytes` arrived on `stream`.
    pub fn push(&mut self, stream: Stream, bytes: &[u8]) {
        let text = self.decoders[stream.at()].decode(bytes);
        self.take(stream, &text);
    }

    /// `text`, decoded, arrived on `stream`.
    fn take(&mut self, stream: Stream, text: &str) {
        let at = stream.at();
        self.log.push(stream, text);
        self.tails[at].push(text);
        let scan = &mut self.scan;
        self.lines[at].push(text, |line| scan.line(stream, line));
    }

    /// One of its processes ended: what prints next starts a line of its
    /// own in the log ([`LogTail::ended`]).
    pub fn step_ended(&mut self) {
        self.log.ended();
    }

    /// Its log so far.
    pub fn log(&self) -> &LogTail {
        &self.log
    }

    /// It ended, `failed` or not: what it printed, as its record keeps it.
    /// What was held back (a character, a line with no newline) is taken
    /// in, so its log is then the one its record keeps.
    pub fn finish(&mut self, failed: bool) -> Finished {
        for stream in [Stream::Out, Stream::Err] {
            let rest = self.decoders[stream.at()].finish();
            self.take(stream, rest);
            let scan = &mut self.scan;
            self.lines[stream.at()].finish(|line| scan.line(stream, line));
        }
        self.log.ended();
        Finished {
            stdout: self.tails[0].text(),
            stderr: self.tails[1].text(),
            log: self.log.text(),
            errors: self.scan.errors(failed),
        }
    }
}

#[cfg(test)]
mod tests;
