//! Which lines a run said are errors, found as its lines arrive
//! ([`ErrorScan`]) or from its whole text ([`error_lines`]): one rule, so a
//! run that printed for hours finds the same lines as one read whole.

use super::{
    EXIT_NOTICE_HAS, EXIT_NOTICE_STARTS, MAX_ERROR_CHARS, MAX_ERROR_LINES, Stream, start_at_char,
};

/// How much of one line is judged, in bytes: its start, cut at a
/// character. A line longer than this (one that never ends, a minified
/// file printed whole) is judged on its first this-many bytes.
pub const MAX_SCANNED_BYTES: usize = 4 * 1024;

/// Whether `lower`, a line in lower case, says it is an error.
fn says_error(lower: &str) -> bool {
    ["error", "fatal", "panic", "traceback"]
        .iter()
        .any(|word| lower.starts_with(word))
        || [" error:", " error[", "panicked at"]
            .iter()
            .any(|said| lower.contains(said))
        || EXIT_NOTICE_STARTS
            .iter()
            .any(|said| lower.starts_with(said))
        || EXIT_NOTICE_HAS.iter().any(|said| lower.contains(said))
}

/// `line` as an error line keeps it: its first [`MAX_ERROR_CHARS`]
/// characters.
fn kept(line: &str) -> String {
    line.chars().take(MAX_ERROR_CHARS).collect()
}

/// The error lines of a run, found one line at a time, each stream's in
/// its own order; what it keeps is bounded however much the run says.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ErrorScan {
    /// What the command declares means it failed.
    fails_on: Vec<String>,
    /// The output stream's error lines, the first [`MAX_ERROR_LINES`].
    out: Vec<String>,
    /// The error stream's, the first [`MAX_ERROR_LINES`].
    err: Vec<String>,
    /// The error stream's last line that is not blank.
    last: Option<String>,
}

impl ErrorScan {
    /// A scan of a command that declares `fails_on` (none: the usual
    /// words, [`error_lines`]).
    pub fn new(fails_on: &[String]) -> Self {
        Self {
            fails_on: fails_on.to_vec(),
            ..Self::default()
        }
    }

    /// The next line of `stream` (without its newline): judged on its
    /// first [`MAX_SCANNED_BYTES`], trimmed.
    pub fn line(&mut self, stream: Stream, line: &str) {
        let line = start_at_char(line, MAX_SCANNED_BYTES).trim();
        let declared = |line: &str| {
            self.fails_on
                .iter()
                .any(|said| line.contains(said.as_str()))
        };
        match stream {
            Stream::Out => {
                if self.out.len() < MAX_ERROR_LINES && !self.fails_on.is_empty() && declared(line) {
                    self.out.push(kept(line));
                }
            }
            Stream::Err if line.is_empty() => {}
            Stream::Err => {
                let error = match self.fails_on.is_empty() {
                    true => says_error(&line.to_lowercase()),
                    false => declared(line),
                };
                if error && self.err.len() < MAX_ERROR_LINES {
                    self.err.push(kept(line));
                }
                self.last = Some(line.to_owned());
            }
        }
    }

    /// The error lines, in order (the output stream's first), at most
    /// [`MAX_ERROR_LINES`]; for a run that `failed` saying none, its error
    /// stream's last line that is not blank.
    pub fn errors(&self, failed: bool) -> Vec<String> {
        let mut errors: Vec<String> = self
            .out
            .iter()
            .chain(&self.err)
            .take(MAX_ERROR_LINES)
            .cloned()
            .collect();
        if errors.is_empty() && failed {
            errors.extend(self.last.as_deref().map(kept));
        }
        errors
    }
}

/// The error lines of a run that said `stdout` and `stderr`, in order. A
/// command that declares what means it failed (`fails_on`) has each line
/// of either stream holding one of those, and only those (the output
/// stream's first). One that declares none has the lines its error stream
/// says are errors: starting with `error`, `fatal`, `panic` or `traceback`
/// in any case (`ERROR: ...`, `error[E0425]: ...`, a Python traceback), or
/// saying ` error:`, ` error[` (`SCRIPT ERROR: ...`) or `panicked at`, or
/// being what an engine reports as it exits with something left behind
/// ([`EXIT_NOTICE_STARTS`], [`EXIT_NOTICE_HAS`]); never the trace lines
/// under them, and never its output stream, where a tool may print the
/// word in passing (a test named for it). A run that `failed` saying none
/// of those gives its error stream's last line, which is where a failure
/// says why. At most [`MAX_ERROR_LINES`], each cut to [`MAX_ERROR_CHARS`]
/// characters; each line judged on its first [`MAX_SCANNED_BYTES`]
/// ([`ErrorScan`], which finds the same lines as they arrive).
pub fn error_lines(stdout: &str, stderr: &str, fails_on: &[String], failed: bool) -> Vec<String> {
    let mut scan = ErrorScan::new(fails_on);
    for (stream, text) in [(Stream::Out, stdout), (Stream::Err, stderr)] {
        for line in text.lines() {
            scan.line(stream, line);
        }
    }
    scan.errors(failed)
}
