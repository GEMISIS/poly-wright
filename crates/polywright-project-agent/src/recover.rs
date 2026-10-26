//! Panels whose builder ended without an accepted submission.
//!
//! A builder has so many turns. One that runs out while its panel still has
//! errors leaves its panel's file in the workspace, and the check's last
//! word on it ([`crate::panel_check::LAST_DIR`]), but no answer: Leviath
//! records none, so PolyWright never hears of the panel. Nothing it did is
//! lost, though:
//!
//! - while the builder runs, the check stage is told which planned panels
//!   no builder finished, with what the check last said of each
//!   ([`crate::verdict::write_refusals`]), and sends them to the repair
//!   round, whose builders finish them from their files;
//! - when the run ends, each planned panel still unfinished whose file is
//!   there is checked as a submission is ([`Service::recover`]): one that
//!   checks clean (its builder fixed its last errors, but had no turn left
//!   to submit) is brought in, recovered; the summary names the rest, with
//!   why.

use std::collections::BTreeSet;
use std::path::Path;

use polywright_backend::WorkerOutput;
use polywright_backend::tools::PANEL_BUILDER_STAGE;
use polywright_core::TaskId;
use serde_json::{Value, json};

use crate::panel_check::last_check;
use crate::panels::PanelAt;
use crate::pipeline::{Answer, Building, News};
use crate::service::Service;

/// The run a recovered panel's answer is told by, before its id.
pub(crate) const RECOVERED_RUN: &str = "recovered:";

/// Why a planned panel whose builder left no panel file was not added.
pub(crate) const NO_FILE: &str = "its builder ended without writing its panel file";

/// What the check stage is told of a panel whose builder left no file.
pub(crate) const NO_FILE_SAID: &str = "Its builder left no panel file: build it from its brief.";

/// What the check stage is told of a panel its builder never checked.
pub(crate) const NEVER_CHECKED: &str = "Its builder never checked it.";

/// Why a panel whose builder ended before it checked clean was not added,
/// before what is still wrong.
pub(crate) const STILL_WRONG: &str =
    "its builder ended before its panel checked clean, and it still doesn't: ";

impl Building {
    /// The planned panels no builder had accepted, and of which PolyWright
    /// refused no submission (those it checks again as their files change),
    /// as their id and title.
    pub(crate) fn unaccepted(&self) -> Vec<(String, String)> {
        let refused: BTreeSet<&str> = self
            .workers
            .values()
            .filter_map(|answer| match answer {
                Answer::Refused { id, .. } => Some(id.as_str()),
                Answer::Built => None,
            })
            .collect();
        self.briefs
            .iter()
            .filter(|(id, _)| {
                let built = self.built.iter().any(|(built, _)| built == id);
                !built && !refused.contains(id.as_str())
            })
            .cloned()
            .collect()
    }

    /// What the check stage is told of each [`Building::unaccepted`] panel,
    /// in the workspace at `work`: what its builder did (how often its
    /// submissions were refused, or that it never submitted:
    /// [`crate::refusals::explain`]), then what the check last said of its
    /// file, or that there is none.
    pub(crate) fn unfinished_in(&self, work: &Path) -> Vec<(String, String)> {
        let at = PanelAt::own(work, self.storage);
        self.unaccepted()
            .into_iter()
            .map(|(id, _)| {
                let said = match (at.text(&id), last_check(work, &id)) {
                    (None, _) => NO_FILE_SAID.to_string(),
                    (Some(_), Some(last)) => last,
                    (Some(_), None) => NEVER_CHECKED.to_string(),
                };
                let did = crate::refusals::explain(work, &id);
                (id, format!("Its builder {did}.\n\n{}", said.trim()))
            })
            .collect()
    }
}

impl Service {
    /// The run of panel designer task `task`'s builder ended: bring in each
    /// planned panel no builder finished whose file is in the workspace,
    /// checked as a submission is. Each that checks clean is recovered; the
    /// rest are kept unfinished, with why, for the summary.
    pub(crate) fn recover(&self, task: &TaskId) {
        let Some((_, record, builder, mut building)) = self.builder_of(task) else {
            return;
        };
        let workspace = self.landing_workspace(&record);
        let at = PanelAt::own(&record.workdir, building.storage);
        let mut news = News::default();
        for (id, title) in building.unaccepted() {
            if at.text(&id).is_none() {
                building.unfinished.push((id, NO_FILE.to_string()));
                continue;
            }
            let document = at.document(&id).unwrap_or_default();
            let description = document.get("description").and_then(Value::as_str);
            let run = format!("{RECOVERED_RUN}{id}");
            let output = WorkerOutput {
                run_id: run.clone(),
                stage: PANEL_BUILDER_STAGE.to_string(),
                content: json!({"id": id, "title": title, "description": description.unwrap_or_default()})
                    .to_string(),
                running: false,
            };
            news.join(self.bring_in(&mut building, &record, workspace.as_ref(), &output));
            match building.workers.get(&run) {
                Some(Answer::Refused { why, .. }) => {
                    let why = format!("{STILL_WRONG}{why}");
                    building.workers.remove(&run);
                    building.unfinished.push((id, why));
                }
                _ => {
                    tracing::info!(task = %task.0, panel = %id, "a panel its builder left unfinished was recovered");
                    building.recovered.insert(id);
                }
            }
        }
        self.keep_building(&builder, &building, news);
    }
}

#[cfg(test)]
mod tests;
