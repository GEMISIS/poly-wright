//! What PolyWright tells the panel builder's check stage, and the panels
//! that may not land after all.
//!
//! PolyWright checks each builder's panel as it comes in ([`crate::pipeline`]),
//! and the builder's `check` stage routes what it refused: it records each
//! panel it gives up on in its `failed` region, and each it sends back to be built
//! again in `repairs`, for the run's repair round. Those regions only route:
//! every panel PolyWright accepted lands, whatever they say of it, since
//! they are copied from what PolyWright refused before it was accepted
//! ([`crate::panels`]). Only a rebuild of a panel that changed in the
//! project meanwhile does not land ([`Service::moved_on`]). A replacement
//! for an existing panel never landed yet (it lands with the task); a new
//! panel that popped in while its siblings were built and may not land is
//! taken out again, through the lander, so the undo history stays true.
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

use std::io;
use std::path::Path;

use polywright_core::landing::FileChange;
use polywright_core::panel::{PanelStorage, valid_panel_id};
use polywright_core::task::TaskRecord;

use crate::panels::Gathered;
use crate::pipeline::{Building, panel_file, panel_folders};
use crate::service::Service;

/// Where, in the task's workspace, PolyWright tells the check stage what it
/// refused.
pub(crate) const CHECK_DIR: &str = ".polywright/local/panel-check";

/// The file in [`CHECK_DIR`] that lists the refused panels.
pub(crate) const REFUSED_FILE: &str = "refused.md";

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

    /// The panels `gathered` rebuilt that changed in the project while they
    /// were rebuilt, each with why: a rebuild lands only on the version its
    /// builder built on.
    pub(crate) fn moved_on(&self, gathered: &Gathered) -> Vec<(String, String)> {
        gathered
            .added
            .iter()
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
    /// `record` landed them while its siblings were built, and they may not
    /// land after all. What it added for them is removed through the lander,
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
