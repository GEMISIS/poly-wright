//! The panel builder's verdict on its own panels, and what PolyWright tells
//! its check stage.
//!
//! PolyWright checks each builder's panel as it comes in ([`crate::pipeline`]),
//! and the builder's `check` stage routes what it refused: it records each
//! panel it gives up on in its `failed` region, and each it sends back to be built
//! again in `repairs`, for the run's repair round. When the run ends,
//! PolyWright reads both: a panel either names, and that no later builder
//! built again, does not land. A replacement for an existing panel never
//! landed yet (it waits for the verdict); a new panel that popped in while
//! its siblings were built is taken out again, through the lander, so the
//! undo history stays true. When `failed` cannot be read, the summary's own
//! `failed` list stands in for it.
//!
//! PolyWright's own refusals reach the check stage through the task's
//! workspace, since a run's inputs are set when it starts:
//! [`CHECK_DIR`]`/`[`REFUSED_FILE`] lists each refused panel and why, and
//! `<id>.json` beside it holds what its builder submitted, for the repair
//! round to start from. It lists too each planned panel no builder
//! finished ([`crate::recover`]), with what the check last said of the file
//! its builder left, for the repair round to finish. Landing never copies
//! `.polywright/local/` (but its panels), so none of it reaches the
//! project.

use std::collections::BTreeSet;
use std::io;
use std::path::Path;

use polywright_backend::tools::PanelsDesigned;
use polywright_core::landing::FileChange;
use polywright_core::panel::{PanelStorage, valid_panel_id};
use polywright_core::task::{TaskRecord, TaskResult};

use crate::panels::Gathered;
use crate::pipeline::{Building, panel_file, panel_folders};
use crate::service::Service;

/// The verifier's region of the panels it gave up on.
pub(crate) const FAILED_REGION: &str = "failed";

/// The verifier's region of the panels it sent back to be built again.
pub(crate) const REPAIRS_REGION: &str = "repairs";

/// Where, in the task's workspace, PolyWright tells the check stage what it
/// refused.
pub(crate) const CHECK_DIR: &str = ".polywright/local/panel-check";

/// The file in [`CHECK_DIR`] that lists the refused panels.
pub(crate) const REFUSED_FILE: &str = "refused.md";

/// Why a panel was rejected when the verifier's line says no more.
pub(crate) const NO_REASON: &str = "the builder's check found it wrong";

/// What [`REFUSED_FILE`] starts with.
const REFUSED_HEAD: &str = "# Panels PolyWright refused\n\nEach was submitted, but doesn't check, \
    so it was not added. What its builder submitted is in `<id>.json` beside this file.\n";

/// What [`REFUSED_FILE`] says when PolyWright refused no panel and no
/// builder ended unfinished.
pub(crate) const NONE_REFUSED: &str = "# Panels PolyWright refused\n\nNone: PolyWright refused no \
    panel, and no builder ended before its panel checked clean.\n";

/// What [`REFUSED_FILE`] says before the panels no builder finished.
pub(crate) const UNFINISHED_HEAD: &str = "# Panels not finished\n\nNo submission of these was \
    accepted. Each says first what its builder did: submitted so many times, all refused, with \
    the last refusal (whole in refusals/<id>.md beside this file), or ran out of replies before \
    submitting. That is what happened, whatever a failure in `panel_reports` says (\"never called \
    submit_output\", \"finished without the final output\"). Its panel file is in the workspace as \
    its builder left it, and below is what the check last said of it (also in last/<id>.md beside \
    this file). Send each to `repairs`, as \"unfinished:\" and its first error, to be finished \
    from its file, never started over.\n";

/// The panels among `built` (id and title) that the verifier's `failed`
/// region names, or its `repairs` region names and no later builder
/// `repaired`, each with why, in the order named.
pub(crate) fn rejections(
    built: &[(String, String)],
    failed: Option<&str>,
    repairs: Option<&str>,
    repaired: &BTreeSet<String>,
) -> Vec<(String, String)> {
    let ids: Vec<&str> = built.iter().map(|(id, _)| id.as_str()).collect();
    let named = |text: Option<&str>| {
        let lines = text.into_iter().flat_map(str::lines);
        lines
            .filter_map(|line| named_in(line, &ids))
            .collect::<Vec<_>>()
    };
    let unrepaired = named(repairs)
        .into_iter()
        .filter(|(id, _)| !repaired.contains(id));
    let mut rejected: Vec<(String, String)> = Vec::new();
    for (id, why) in named(failed).into_iter().chain(unrepaired) {
        if !rejected.iter().any(|(known, _)| *known == id) {
            rejected.push((id, why));
        }
    }
    rejected
}

/// The panel among `ids` that `line` names first, as a whole word, with
/// the rest of the line as why.
fn named_in(line: &str, ids: &[&str]) -> Option<(String, String)> {
    let (at, id) = ids
        .iter()
        .filter_map(|id| word_at(line, id).map(|at| (at, *id)))
        .min_by_key(|(at, _)| *at)?;
    let rest = line.get(at + id.len()..).unwrap_or_default();
    let why = rest
        .trim_start_matches(|c: char| c.is_whitespace() || ":-—–,.)`\"'*".contains(c))
        .trim();
    let why = match why.is_empty() {
        true => NO_REASON,
        false => why,
    };
    Some((id.to_string(), why.to_string()))
}

/// Where `line` has `id` as a whole word, if it does.
fn word_at(line: &str, id: &str) -> Option<usize> {
    let part = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
    line.match_indices(id).map(|(at, _)| at).find(|&at| {
        let before = line.get(..at).and_then(|text| text.chars().next_back());
        let after = line
            .get(at + id.len()..)
            .and_then(|text| text.chars().next());
        !before.is_some_and(part) && !after.is_some_and(part)
    })
}

/// The summary's own `failed` list as the verifier's lines, for when its
/// region cannot be read.
pub(crate) fn designed_failed(result: Option<&TaskResult>) -> String {
    let designed = result
        .and_then(|result| serde_json::from_str::<PanelsDesigned>(result.summary.trim()).ok())
        .unwrap_or_default();
    let lines: Vec<String> = designed
        .failed
        .iter()
        .map(|failed| format!("{}: {}", failed.id, failed.why))
        .collect();
    lines.join("\n")
}

/// Tell the check stage, in the workspace at `workdir`, what PolyWright
/// refused: `refused`, each panel's id, why and what its builder submitted;
/// and the panels no builder finished, `unfinished`, each one's id and what
/// the check last said of it. With neither, the list says so ([`NONE_REFUSED`]):
/// it is always there, so the check stage's read of it never fails. A list
/// as it was is left alone.
pub(crate) fn write_refusals(
    workdir: &Path,
    refused: &[(String, String, String)],
    unfinished: &[(String, String)],
) -> io::Result<()> {
    let dir = workdir.join(CHECK_DIR);
    let list = dir.join(REFUSED_FILE);
    std::fs::create_dir_all(&dir)?;
    let mut text = String::new();
    if refused.is_empty() && unfinished.is_empty() {
        text.push_str(NONE_REFUSED);
    }
    if !refused.is_empty() {
        text.push_str(REFUSED_HEAD);
    }
    for (id, why, content) in refused {
        text.push_str(&format!("\n## {id}\n\n{why}\n"));
        if valid_panel_id(id) {
            std::fs::write(dir.join(format!("{id}.json")), content)?;
        }
    }
    if !unfinished.is_empty() {
        text.push_str(&format!("\n{UNFINISHED_HEAD}"));
    }
    for (id, said) in unfinished {
        text.push_str(&format!("\n## {id} (unfinished)\n\n{}\n", said.trim()));
    }
    text.push_str(&repair_lines(refused, unfinished));
    let text = text.trim_start().to_string();
    if std::fs::read_to_string(&list).is_ok_and(|was| was == text) {
        return Ok(());
    }
    std::fs::write(list, text)
}

/// What [`REFUSED_FILE`] says before the lines for `repairs`.
pub(crate) const REPAIRS_HEAD: &str = "# Lines for `repairs`\n\nOne per panel above, and only \
    those: every other planned panel was added. Append each to `repairs` as it is, to be finished \
    from the files its builder left (or to `failed` only when building it again can't fix it).\n";

/// The lines the check stage copies into `repairs`, one per panel
/// PolyWright refused or no builder finished: its id, then "refused:" or
/// "unfinished:" and the first line of why. Nothing when there are none.
fn repair_lines(refused: &[(String, String, String)], unfinished: &[(String, String)]) -> String {
    let first = |text: &str| text.trim().lines().next().unwrap_or_default().to_string();
    let refused = refused
        .iter()
        .map(|(id, why, _)| format!("- {id}: refused: {}", first(why)));
    let unfinished = unfinished
        .iter()
        .map(|(id, said)| format!("- {id}: unfinished: {}", first(said)));
    let lines: Vec<String> = refused.chain(unfinished).collect();
    match lines.is_empty() {
        true => String::new(),
        false => format!("\n{REPAIRS_HEAD}\n{}\n", lines.join("\n")),
    }
}

impl Service {
    /// Tell `record`'s check stage what `building` refused so far.
    pub(crate) fn tell_check(&self, record: &TaskRecord, building: &Building) {
        let refused = building.refusals();
        let unfinished = building.unfinished_in(&record.workdir);
        if let Err(error) = write_refusals(&record.workdir, &refused, &unfinished) {
            tracing::warn!(%error, "the panel builder's check could not be told what was refused");
        }
    }

    /// The panels among `built` that `record`'s builder rejected, each with
    /// why, read from its regions ([`rejections`]); `repaired` holds those
    /// a later builder built again.
    pub(crate) fn verdict(
        &self,
        record: &TaskRecord,
        built: &[(String, String)],
        repaired: &BTreeSet<String>,
        result: Option<&TaskResult>,
    ) -> Vec<(String, String)> {
        if built.is_empty() {
            return Vec::new();
        }
        let read = |region: &str| {
            let run = record.run_id.clone()?;
            let reading = self.backend.run_region(run, region.to_string());
            Some(self.runtime.block_on(reading))
        };
        let failed = match read(FAILED_REGION) {
            Some(Ok(text)) => text.unwrap_or_default(),
            Some(Err(error)) => {
                tracing::debug!(%error, "the panel builder's verdict could not be read");
                designed_failed(result)
            }
            None => designed_failed(result),
        };
        let repairs = read(REPAIRS_REGION).and_then(Result::ok).flatten();
        rejections(built, Some(&failed), repairs.as_deref(), repaired)
    }

    /// The panels `gathered` rebuilt, beside those already `rejected`, that
    /// changed in the project while they were rebuilt, each with why: a
    /// rebuild lands only on the version its builder built on.
    pub(crate) fn moved_on(
        &self,
        gathered: &Gathered,
        rejected: &[(String, String)],
    ) -> Vec<(String, String)> {
        gathered
            .added
            .iter()
            .filter(|(id, _)| !rejected.iter().any(|(out, _)| out == id))
            .filter_map(|(id, _)| {
                let base = gathered.bases.get(id)?;
                let now = self.panel_hash(id).unwrap_or_default();
                let why = format!(
                    "it changed while it was being rebuilt (from version {base} to {now}): ask \
                     the panel designer again, so it builds on the panel as it is now"
                );
                (now != *base).then_some((id.clone(), why))
            })
            .collect()
    }

    /// Take the panels `ids`, kept in `storage`, back out of the project:
    /// `record` landed them while its siblings were built, and its check
    /// rejected them. What it added for them is removed through the lander,
    /// recorded with its landing. Answers the panels taken out.
    pub(crate) fn take_out(
        &self,
        record: &TaskRecord,
        storage: PanelStorage,
        ids: &[String],
    ) -> Vec<String> {
        let Some(workspace) = self.lander.find(&record.id).filter(|_| !ids.is_empty()) else {
            return Vec::new();
        };
        let added: Vec<String> = self
            .lander
            .history()
            .unwrap_or_default()
            .into_iter()
            .filter(|landed| landed.task == record.id)
            .flat_map(|landed| landed.files)
            .filter_map(|change| match change {
                FileChange::Added(path) => Some(path),
                _ => None,
            })
            .collect();
        ids.iter()
            .filter(|id| {
                let file = panel_file(storage, id);
                let folders = panel_folders(id);
                let paths = added.iter().filter(|path| {
                    **path == file || folders.iter().any(|folder| path.starts_with(folder))
                });
                let mut out = true;
                for path in paths {
                    if let Err(error) = self.lander.resolve(&workspace, path, None) {
                        tracing::warn!(%error, %path, "a rejected panel's file could not be taken out");
                        out = false;
                    }
                }
                out
            })
            .cloned()
            .collect()
    }
}

#[cfg(test)]
mod tests;
