//! How often PolyWright refused a builder's submissions, and what it said
//! last, so a builder that ends without an accepted one is told plainly.
//!
//! A builder's every submission is judged before Leviath records it: a
//! panel's by `validate_panel` ([`crate::panel_check::validate`]), a
//! section's by `validate_section` ([`crate::panel_tools`]). One refused
//! every time, which then runs out of turns, ends with no recorded output,
//! and Leviath says only that the stage "never called submit_output", or
//! that the worker "finished without the final output its stage requires":
//! it did call it, and was refused. So each refusal is counted here, in the
//! task's workspace, under [`CHECK_DIR`]`/refusals/<panel>[-<section>].md`,
//! with the last refusal whole, and wherever PolyWright shows such an
//! ending it says instead "submitted N times, all refused; last refusal:
//! ..." or, with none counted, that it [`NEVER_SUBMITTED`] ([`explain`],
//! [`reword`]). An accepted submission clears its count: nothing then was
//! all refused.

use std::path::{Path, PathBuf};

use polywright_core::panel::valid_panel_id;
use polywright_core::task::TaskStatus;

use crate::panel_sections;
use crate::verdict::CHECK_DIR;

/// The folder in [`CHECK_DIR`] the counts are kept in.
pub(crate) const REFUSALS_DIR: &str = "refusals";

/// What a builder that never submitted did, in words.
pub(crate) const NEVER_SUBMITTED: &str = "ran out of replies before submitting";

/// Leviath's words for a stage that ended without its output, which is
/// misleading when every submission was refused.
pub(crate) const STAGE_NEVER_SUBMITTED: &str = "the stage that owes one never called submit_output";

/// What Leviath's whole message for a run that ended without its output
/// starts with.
pub(crate) const RUN_WITHOUT_OUTPUT: &str = "the run finished without the final output it requires";

/// Leviath's words for a fan-out worker that ended without its output.
pub(crate) const WORKER_WITHOUT_OUTPUT: &str =
    "worker finished without the final output its stage requires";

/// How much of the last refusal a one-line account keeps, in characters.
const LAST_CHARS: usize = 240;

/// What the count file starts with, before the count.
const HEAD: &str = "# Refused ";

/// How often a builder's submissions were refused, and what was said last.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Refusals {
    /// How many submissions were refused.
    pub(crate) count: u32,
    /// The last refusal, whole.
    pub(crate) last: String,
}

impl Refusals {
    /// In a line: "submitted N times, all refused; last refusal: ...".
    pub(crate) fn said(&self) -> String {
        let times = match self.count {
            1 => "once".to_string(),
            count => format!("{count} times"),
        };
        format!(
            "submitted {times}, all refused; last refusal: {}",
            one_line(&self.last)
        )
    }
}

/// `text` on one line, its whitespace collapsed, cut to [`LAST_CHARS`].
fn one_line(text: &str) -> String {
    let words = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match words.char_indices().nth(LAST_CHARS) {
        Some((at, _)) => format!("{}...", words.get(..at).unwrap_or_default()),
        None => words,
    }
}

/// The count file of the panel `panel`, or of its section `section`, in
/// the workspace at `work`; `None` for an id that can't name a file.
pub(crate) fn file(work: &Path, panel: &str, section: Option<&str>) -> Option<PathBuf> {
    let valid = valid_panel_id(panel) && section.is_none_or(valid_panel_id);
    let name = match section {
        Some(section) => format!("{panel}-{section}.md"),
        None => format!("{panel}.md"),
    };
    valid.then(|| work.join(CHECK_DIR).join(REFUSALS_DIR).join(name))
}

/// The refusals counted for `panel` (or its `section`) in the workspace at
/// `work`, if any.
pub(crate) fn read(work: &Path, panel: &str, section: Option<&str>) -> Option<Refusals> {
    let text = std::fs::read_to_string(file(work, panel, section)?).ok()?;
    let (head, last) = text.split_once('\n').unwrap_or((&text, ""));
    let count = head.strip_prefix(HEAD)?.split_whitespace().next()?;
    Some(Refusals {
        count: count.parse().ok()?,
        last: last.trim().to_string(),
    })
}

/// Count one more refusal of `panel`'s (or its `section`'s) submission in
/// the workspace at `work`, saying `reason`. One that can't be kept is only
/// logged: it only words a later failure.
pub(crate) fn record(work: &Path, panel: &str, section: Option<&str>, reason: &str) {
    let Some(path) = file(work, panel, section) else {
        return;
    };
    let count = read(work, panel, section).map_or(0, |known| known.count) + 1;
    let plural = match count {
        1 => "time",
        _ => "times",
    };
    let text = format!("{HEAD}{count} {plural}\n\n{}\n", reason.trim());
    let written = path
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| std::fs::write(&path, text));
    if let Err(error) = written {
        tracing::warn!(%error, %panel, "a refusal was not counted");
    }
}

/// Forget the refusals of `panel` (or its `section`) in the workspace at
/// `work`: a submission of it was accepted.
pub(crate) fn clear(work: &Path, panel: &str, section: Option<&str>) {
    if let Some(path) = file(work, panel, section) {
        let _ = std::fs::remove_file(path);
    }
}

/// What the builder of `panel` in the workspace at `work` did, for one
/// that ended without an accepted submission, after "its builder": it
/// "submitted N times, all refused; last refusal: ...", or it
/// [`NEVER_SUBMITTED`]; then the same of each of its sections' builders
/// whose submissions were all refused.
pub(crate) fn explain(work: &Path, panel: &str) -> String {
    let mut said = match read(work, panel, None) {
        Some(refusals) => refusals.said(),
        None => NEVER_SUBMITTED.to_string(),
    };
    let plan = panel_sections::load(work, panel).unwrap_or_default();
    for section in plan.sections.iter().filter(|section| !section.done) {
        if let Some(refusals) = read(work, panel, Some(&section.id)) {
            said.push_str(&format!(
                "; the builder of its section {} {}",
                section.id,
                refusals.said()
            ));
        }
    }
    said
}

/// `message` with Leviath's words for a stage or worker that ended without
/// its output replaced by `explained`, what the builder really did
/// ([`explain`]). A message without them is returned as it is.
pub(crate) fn reword(message: &str, explained: &str) -> String {
    let run = format!("{RUN_WITHOUT_OUTPUT}; {STAGE_NEVER_SUBMITTED}");
    for words in [run.as_str(), STAGE_NEVER_SUBMITTED, WORKER_WITHOUT_OUTPUT] {
        if message.contains(words) {
            return message.replace(words, explained);
        }
    }
    message.to_string()
}

/// What a task whose run ended without its final output is told instead of
/// Leviath's words: no stage of its own counts refusals, so it ran out.
pub(crate) const RUN_ENDED: &str =
    "the run ended without its final output: its last stage ran out of replies before submitting";

/// `status`, a finished task's, with Leviath's words for a run that ended
/// without its final output said plainly ([`RUN_ENDED`]).
pub(crate) fn plain(status: TaskStatus) -> TaskStatus {
    match status {
        TaskStatus::Failed { message } => TaskStatus::Failed {
            message: reword(&message, RUN_ENDED),
        },
        other => other,
    }
}

#[cfg(test)]
mod tests;
