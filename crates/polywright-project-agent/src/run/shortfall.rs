//! A hooked-up agent's run whose output broke its piece's contract goes on
//! with what was found.
//!
//! The landing check is the authority on what a piece is: its size, its
//! length, its format, measured ([`crate::outputs`]). A block judges what
//! its picture shows and never measures. So a run can end well by its own
//! lights and still hand back a file its piece can't keep. A whole-graph
//! agent is then sent a repair task ([`crate::mend`]). A hooked-up
//! agent's run is continued instead: Leviath takes a finished run up again
//! with a message, with the context it kept, which costs less than a new
//! run and keeps one task and one card for one piece of work.
//!
//! ```mermaid
//! flowchart LR
//!   ended["the run ends"] --> land["its artifacts are landed and checked"]
//!   land -->|every piece holds| done["the task ends: landed"]
//!   land -->|a piece breaks its contract| cap{"continued twice already?"}
//!   cap -->|no| on["the same run is continued, told what was expected and found"]
//!   on --> ended
//!   cap -->|yes| report["the task ends failed, and whoever asked gets the report"]
//! ```
//!
//! What it is told is what a repair is told: each check, what it expected,
//! what it found and how to fix it ([`crate::mend::diffs`]), delivered to
//! the region the blueprint's `note` input binds when it has one, and as
//! a message otherwise. Each attempt is kept on the piece's entry of the
//! repairs ledger, so the report at the cap lists every one
//! ([`crate::mend::report_text`]), and a restart never resets the count,
//! which the task's record keeps
//! ([`polywright_core::hookup::HookedRun::continued`]).
//!
//! A run that ends without landing for any other reason (its artifact is
//! of a type the piece doesn't take, it handed back none, it failed) is
//! not continued: nothing measured says what to change.

use std::collections::BTreeMap;
use std::sync::Arc;

use polywright_backend::BackendError;
use polywright_core::TaskId;
use polywright_core::item::ItemKey;
use polywright_core::task::{TaskRecord, TaskStatus};
use polywright_core::worker::Event;

use crate::mend::{Checked, Failure, Repair, RepairDiff, diffs, ledger_key};
use crate::service::{Service, Target};
use crate::tasks::{Begin, LiveTask};

/// The most times one run is continued with what its landing found.
pub(crate) const MAX_CONTINUES: u32 = 2;

/// What a finished run is continued with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Told {
    /// The run.
    pub(crate) run: String,
    /// What its landing found, and what to do about it.
    pub(crate) text: String,
    /// The context region it is delivered to; `None` sends it as a
    /// message.
    pub(crate) region: Option<String>,
    /// Why it is continued.
    pub(crate) cause: Cause,
}

/// Why a finished run is continued.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Cause {
    /// What it made broke its piece's contract ([`Service::shortfall`]).
    Contract,
    /// PolyWright checked its answer and did not keep it: the agent
    /// maker's hookup ([`crate::agent_design`]).
    Answer,
}

impl Cause {
    /// What the task's activity says while its run goes on.
    pub(crate) fn doing(self) -> &'static str {
        match self {
            Self::Contract => "What it made broke its piece's contract: making it again",
            Self::Answer => "Its answer was checked and not kept: answering again",
        }
    }

    /// What the task's failure says when its run could not be continued.
    pub(crate) fn not_continued(self, error: &BackendError) -> String {
        match self {
            Self::Contract => not_continued(error),
            Self::Answer => format!(
                "Its answer was checked and not kept, and PolyWright couldn't continue its run \
                 to have it answer again: {error}"
            ),
        }
    }
}

/// What a task's failure says when its run could not be continued after
/// what it made broke its piece's contract.
pub(crate) fn not_continued(error: &BackendError) -> String {
    format!(
        "What it made breaks its piece's contract, and PolyWright couldn't continue its run to \
         have it made again: {error}"
    )
}

/// Each of `diffs` as a line: the check, what it expected, what it found
/// and how to fix it.
pub(crate) fn diff_lines(diffs: &[RepairDiff]) -> String {
    let lines: Vec<String> = diffs
        .iter()
        .map(|diff| {
            let file = diff
                .file
                .as_ref()
                .map_or_else(String::new, |file| format!(" ({file})"));
            format!(
                "- {}{file}: expected {}, found {}. {}",
                diff.check, diff.expected, diff.found, diff.repair_hint
            )
        })
        .collect();
    lines.join("\n")
}

/// Whether `repair`'s part was worked on by continuing one run: every
/// repair it lists is the task that first broke the contract.
pub(crate) fn continued(repair: &Repair) -> bool {
    let first = repair.failures.first();
    let sent = &repair.repairs;
    first.is_some_and(|first| !sent.is_empty() && sent.iter().all(|sent| *sent == first.task))
}

/// What was tried, for a run continued `times` times, in a report's first
/// sentence.
pub(crate) fn tried(times: usize) -> String {
    match times {
        1 => "its run was continued once with what was found".to_owned(),
        n => format!("its run was continued {n} times with what was found"),
    }
}

/// What a report says before the shortfall attempt `n` of the run of
/// `task` came back with: its first answer, or the one after its `n`th
/// continuation.
pub(crate) fn attempt(n: usize, task: &TaskId) -> String {
    match n {
        0 => format!("The run ({}) first came back lacking:", task.0),
        n => format!("After continuation {n} it came back lacking:"),
    }
}

/// What a run is told its landing found: each part that broke its
/// contract with every problem, and what to do.
fn told_text(parts: &[(ItemKey, String, Vec<RepairDiff>)]) -> String {
    let mut said = vec![
        "PolyWright checked what this run handed back, and it can't be kept as it is.".to_owned(),
    ];
    for (item, slot, diffs) in parts {
        said.push(format!(
            "{item}'s {slot} came back lacking:\n{}",
            diff_lines(diffs)
        ));
    }
    said.push(
        "Make it again so every line above holds, changing nothing else about it, and hand it \
         back the same way under the same name."
            .to_owned(),
    );
    said.join("\n\n")
}

impl Service {
    /// What `record`'s run is continued with, when it is a hooked-up
    /// agent's whose landing `checked` found a part breaking its contract
    /// and it has not been continued [`MAX_CONTINUES`] times: the attempt
    /// is kept on each such part's entry of the repairs ledger and counted
    /// on the record. `None` for every other task, and once the cap is
    /// reached: the task then ends, and [`crate::mend`] reports.
    ///
    /// A part that also kept a file holding its contract is no shortfall,
    /// as for any agent. A run of a set block that is not continued is
    /// over, and the folder its workers drew from goes
    /// ([`Service::clear_sets`]).
    pub(crate) fn shortfall(&self, record: &mut TaskRecord, checked: &Checked) -> Option<Told> {
        let told = self.continued_with(record, checked);
        if told.is_none() {
            self.clear_sets(record);
        }
        told
    }

    /// [`Service::shortfall`]'s continuation, if there is one.
    fn continued_with(&self, record: &mut TaskRecord, checked: &Checked) -> Option<Told> {
        let landing = record.landing.as_ref()?;
        let hooked = landing.hookup.as_ref()?;
        if hooked.continued >= MAX_CONTINUES {
            return None;
        }
        // Only a run's files are landed, so a finding means it has one.
        let run = record.run_id.clone().unwrap_or_default();
        let (agent, region) = (hooked.agent.clone(), hooked.note_region.clone());
        let asked = landing.items.as_ref().map(|plan| plan.prompt.clone());
        let mut parts: BTreeMap<String, (ItemKey, String, Vec<RepairDiff>)> = BTreeMap::new();
        let held = |item: &ItemKey, slot: &String| {
            let mut sound = checked.sound.iter();
            sound.any(|(kept, part)| kept == item && part == slot)
        };
        let broken = checked.findings.iter();
        for finding in broken.filter(|finding| !held(&finding.item, &finding.slot)) {
            let (contract, spec, index) = self.part_shape(&finding.item, &finding.slot);
            let mut found = diffs(contract, spec.as_ref(), index.as_ref(), &finding.errors);
            for diff in &mut found {
                diff.file.clone_from(&finding.file);
            }
            let key = ledger_key(&finding.item, &finding.slot);
            let part = (finding.item.clone(), finding.slot.clone(), Vec::new());
            parts.entry(key).or_insert(part).2.extend(found);
        }
        if parts.is_empty() {
            return None;
        }
        let parts: Vec<_> = parts.into_values().collect();
        for (item, slot, found) in &parts {
            // An entry of this run carries on; any other is of an ask
            // since replaced, and this one starts afresh.
            let held = self.repairs().get(item, slot);
            let held = held.filter(|held| held.repairs.contains(&record.id));
            let mut repair = held.unwrap_or_else(|| Repair {
                item: item.clone(),
                slot: slot.clone(),
                agent: agent.clone(),
                asked: asked.clone().unwrap_or_default(),
                failures: Vec::new(),
                repairs: Vec::new(),
                running: false,
                sha256: None,
                exhausted: false,
                conversation: record.conversation.clone(),
            });
            repair.failures.push(Failure {
                task: record.id.clone(),
                diffs: found.clone(),
                late: false,
            });
            repair.repairs.push(record.id.clone());
            repair.running = true;
            self.repairs().put(repair);
        }
        let landing = record.landing.iter_mut();
        let hooked = landing.flat_map(|landing| landing.hookup.iter_mut());
        hooked.for_each(|hooked| hooked.continued += 1);
        Some(Told {
            run,
            text: told_text(&parts),
            region,
            cause: Cause::Contract,
        })
    }

    /// Take `live`'s task up again, its run continued with `told`: it is
    /// running once more, with the same record, card and activity, and its
    /// watcher follows the run to its next end.
    pub(crate) fn go_on(self: &Arc<Self>, mut live: LiveTask, told: Told) {
        let task = live.record.id.clone();
        live.record.status = TaskStatus::Running { stage: None };
        live.record.result = None;
        self.save_task(&live.record);
        self.emit(Event::TaskUpdated(Box::new(live.record.clone())));
        self.emit(Event::ActivityUpdated {
            id: live.activity,
            detail: told.cause.doing().to_owned(),
        });
        {
            let mut state = self.state();
            state
                .targets
                .insert(live.activity, Target::Task(task.clone()));
            state.tasks.insert(task.clone(), live);
        }
        self.watch(task, Begin::Continue(Box::new(told)));
    }
}

#[cfg(test)]
mod tests;
