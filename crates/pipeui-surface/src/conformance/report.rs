//! The conformance [`Report`]: each check's [`Outcome`], the first
//! problem, the last frame, and the frame as a PNG.

use std::fmt::Write as _;

use super::Failure;
use crate::frames::Canvas;

/// How a check went.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// It passed.
    Pass,
    /// It failed.
    Fail {
        /// What happened.
        message: String,
        /// How to fix it.
        hint: String,
    },
    /// It didn't run: an earlier check failed, or it wasn't asked for.
    Skipped,
}

/// One check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Check {
    /// Its name, such as `handshake`.
    pub name: &'static str,
    /// How it went.
    pub outcome: Outcome,
}

/// What the harness found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Report {
    /// Every check, in order.
    pub checks: Vec<Check>,
    /// The last frame the host copied, RGBA.
    pub last_frame: Option<Canvas>,
}

impl Report {
    /// Whether every check that ran passed, and at least one ran.
    pub fn passed(&self) -> bool {
        self.first_problem().is_none() && self.checks.iter().any(|c| c.outcome == Outcome::Pass)
    }

    /// The first failed check.
    pub fn first_problem(&self) -> Option<&Check> {
        self.checks
            .iter()
            .find(|check| matches!(check.outcome, Outcome::Fail { .. }))
    }

    /// The report as text: a line per check, then the verdict.
    pub fn text(&self) -> String {
        let mut out = String::new();
        for check in &self.checks {
            let _ = match &check.outcome {
                Outcome::Pass => writeln!(out, "pass  {}", check.name),
                Outcome::Skipped => writeln!(out, "skip  {}", check.name),
                Outcome::Fail { message, hint } => {
                    writeln!(out, "FAIL  {}: {message}\n      fix: {hint}", check.name)
                }
            };
        }
        out.push_str(if self.passed() {
            "all checks passed\n"
        } else {
            "the client does not conform yet\n"
        });
        out
    }

    /// The last frame as a PNG.
    pub fn png(&self) -> Option<Vec<u8>> {
        self.last_frame
            .as_ref()
            .and_then(|canvas| encode_png(canvas).ok())
    }

    /// Record `name` as passed.
    pub(super) fn pass(&mut self, name: &'static str) {
        self.push(name, Outcome::Pass);
    }

    /// Record `name` as skipped.
    pub(super) fn skip(&mut self, name: &'static str) {
        self.push(name, Outcome::Skipped);
    }

    /// Record `name` as failed.
    pub(super) fn fail(&mut self, name: &'static str, failure: Failure) {
        self.push(
            name,
            Outcome::Fail {
                message: failure.message,
                hint: failure.hint,
            },
        );
    }

    /// Record `name`'s result, or skip it after an earlier failure.
    pub(super) fn record(
        &mut self,
        name: &'static str,
        result: &mut dyn FnMut() -> Result<(), Failure>,
    ) {
        if self.first_problem().is_some() {
            return self.skip(name);
        }
        match result() {
            Ok(()) => self.pass(name),
            Err(failure) => self.fail(name, failure),
        }
    }

    /// Add a check.
    fn push(&mut self, name: &'static str, outcome: Outcome) {
        self.checks.push(Check { name, outcome });
    }
}

/// `canvas` as a PNG.
pub fn encode_png(canvas: &Canvas) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, canvas.width, canvas.height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder
        .write_header()
        .and_then(|mut writer| {
            writer
                .write_image_data(&canvas.rgba)
                .and_then(|()| writer.finish())
        })
        .map_err(|error| format!("the frame could not be encoded as PNG: {error}"))?;
    Ok(bytes)
}
