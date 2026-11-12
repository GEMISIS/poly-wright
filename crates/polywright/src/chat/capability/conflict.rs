//! Landing conflicts left to the user, in `polywright chat`.
//!
//! When a task's changes and the user's own edits both changed a file and
//! the conflict resolver could not settle it, the task comes back as
//! needing the user ([`TaskDisposition::NeedsYou`]), and the window's
//! conflict sheet asks about each such file: Keep mine, or Use the task's
//! (Undo it anyway, for an undo), with Compare to see the two versions.
//! Before this, the chat printed the task's state and offered nothing (the
//! table in `coverage_tests.rs` marked it as a gap, #243).
//!
//! Each file waiting prints once, in the sheet's words
//! ([`polywright_ui::asks_text`]), numbered from the same count as the
//! model requests: `/resolve [N] mine` and `/resolve [N] theirs` send the
//! sheet's two choices ([`Command::ResolveConflict`]), and `/compare [N]`
//! prints the two versions' diff, as Compare shows it, deciding nothing.
//! The service answers a choice with the task again, the file no longer
//! open; until it does, the choice is under way and the session's wait
//! goes on. News that still lists the file then is older than the answer
//! and changes nothing; only the file's own refusal
//! ([`Subject::Conflict`]) puts it back to waiting. A refusal because the
//! file is no longer open comes after the task as it stands (or the task
//! list, when the task is gone), which drops it, so it puts nothing back.
//! While a file waits, each record's values are taken: a changed reason or
//! an undo where there was a landing prints it again, saying it changed.
//!
//! A conflict holds nothing of setting up up: a starting setup whose
//! landing waits on the user reads as done, saying what is left, and
//! setting up goes on.
//!
//! [`TaskDisposition::NeedsYou`]: polywright_core::task::TaskDisposition::NeedsYou
//! [`Subject::Conflict`]: polywright_core::Subject::Conflict

use polywright_core::task::{ConflictChoice, OpenConflict, TaskRecord};
use polywright_core::{Command, TaskId};
use polywright_ui::asks_text;

use super::{Act, Requests, Stage, numbered};

/// A file of a task's landing that waits for the user.
#[derive(Debug, Clone)]
pub(super) struct Conflict {
    task: TaskId,
    path: String,
    /// The sheet's title, from line, reason and binary note, as shown.
    shown: String,
    /// What takes the task's side: its version, or for an undo, the
    /// version from before it.
    theirs: &'static str,
    /// The two versions' diff, for `/compare`.
    compare: String,
    stage: Stage,
}

impl Requests {
    /// The task `record` as the service last sent it: what to print of its
    /// files that wait for the user.
    pub fn task_conflicts(&mut self, record: &TaskRecord) -> String {
        let waiting = asks_text::waiting(record);
        let mut text = String::new();
        for (&number, known) in &mut self.conflicts {
            let open = waiting.iter().any(|conflict| conflict.path == known.path);
            if known.task != record.id || open {
                continue;
            }
            text.push_str(&no_longer(number, known));
        }
        for conflict in waiting {
            text.push_str(&self.conflict_waits(record, conflict));
        }
        text
    }

    /// A full listing of the tasks, `listed`: a file of a task it no longer
    /// holds no longer waits. What to print.
    pub fn tasks_listed(&mut self, listed: &[TaskRecord]) -> String {
        let mut text = String::new();
        for (&number, known) in &mut self.conflicts {
            if !listed.iter().any(|record| record.id == known.task) {
                text.push_str(&no_longer(number, known));
            }
        }
        for record in listed {
            text.push_str(&self.task_conflicts(record));
        }
        text
    }

    /// One file of `record` waiting: printed when it is new, back after it
    /// no longer waited, or changed in what the sheet shows (a new reason,
    /// or an undo where there was a landing); each record's comparison is
    /// taken silently. News that still lists a file being settled is older
    /// than the answer, and changes nothing.
    fn conflict_waits(&mut self, record: &TaskRecord, conflict: &OpenConflict) -> String {
        let key = (record.id.clone(), conflict.path.clone());
        let number = numbered(&mut self.conflict_numbers, &mut self.given, &key);
        let before = self.conflicts.get(&number).map(|known| known.stage);
        if before == Some(Stage::Answering) {
            return String::new();
        }
        let now = Conflict {
            task: record.id.clone(),
            path: conflict.path.clone(),
            shown: sheet(record, conflict),
            theirs: asks_text::theirs_label(record),
            compare: conflict.compare.clone(),
            stage: Stage::Waiting,
        };
        let same = self
            .conflicts
            .get(&number)
            .is_some_and(|known| known.shown == now.shown && known.theirs == now.theirs);
        let text = match before {
            Some(Stage::Waiting) if same => String::new(),
            Some(Stage::Waiting) => format!("conflict {number} changed: {}", now.shown),
            Some(_) => format!("conflict {number} waits for you again: {}", now.shown),
            None => format!("conflict {number}: {}", now.shown),
        };
        let text = match text.is_empty() {
            true => text,
            false => format!("{text}  {}\n", how(number, now.theirs)),
        };
        self.conflicts.insert(number, now);
        text
    }

    /// The service refused to settle `path` of `task`: it waits again, with
    /// what to print. A file not being settled changes nothing.
    pub fn conflict_refused(&mut self, task: &TaskId, path: &str) -> String {
        let key = (task.clone(), path.to_string());
        let Some(&number) = self.conflict_numbers.get(&key) else {
            return String::new();
        };
        let known = self
            .conflicts
            .get_mut(&number)
            .expect("numbered when known");
        if known.stage != Stage::Answering {
            return String::new();
        }
        known.stage = Stage::Waiting;
        format!(
            "conflict {number} waits for you again: {}\n",
            how(number, known.theirs)
        )
    }

    /// Whether a file waits for the user's choice.
    pub(super) fn conflicts_wait(&self) -> bool {
        self.latest_conflict().is_some()
    }

    /// Whether a choice is being settled.
    pub(super) fn conflicts_busy(&self) -> bool {
        self.conflicts
            .values()
            .any(|known| known.stage == Stage::Answering)
    }

    /// Whether `number` is a conflict's.
    pub(super) fn is_conflict(&self, number: usize) -> bool {
        self.conflicts.contains_key(&number)
    }

    /// Each file waiting, by number: its phrase, and what `/requests` lists.
    pub(super) fn conflicts_waiting(&self) -> impl Iterator<Item = (usize, String, String)> + '_ {
        self.conflicts
            .iter()
            .filter(|(_, known)| known.stage == Stage::Waiting)
            .map(|(&number, known)| {
                let listed = format!(
                    "conflict {number}: {}  {}\n",
                    known.shown,
                    how(number, known.theirs)
                );
                (
                    number,
                    format!("conflict {number} ({})", known.path),
                    listed,
                )
            })
    }

    fn latest_conflict(&self) -> Option<usize> {
        self.conflicts_waiting().map(|(number, ..)| number).last()
    }

    /// The waiting file `number` names, or else the latest.
    fn waiting_conflict(&self, number: Option<usize>, command: &str) -> Result<usize, String> {
        let number = match number.or_else(|| self.latest_conflict()) {
            Some(number) => number,
            None => return Err(format!("No conflict is waiting for {command}.\n")),
        };
        match self.conflicts.get(&number).map(|known| known.stage) {
            Some(Stage::Waiting) => Ok(number),
            Some(_) => Err(format!("Conflict {number} isn't waiting for {command}.\n")),
            None => Err(self.not_a("conflict", number, command)),
        }
    }

    /// `/resolve [N] mine` or `/resolve [N] theirs`: settle file N (or the
    /// latest) as the sheet's Keep mine or Use the task's does.
    pub fn resolve(&mut self, number: Option<usize>, mine: bool) -> Act {
        let number = match self.waiting_conflict(number, "/resolve") {
            Ok(number) => number,
            Err(why) => return Act::Say(why),
        };
        let known = self.conflicts.get_mut(&number).expect("waiting");
        known.stage = Stage::Answering;
        let (choice, label) = match mine {
            true => (ConflictChoice::KeepMine, asks_text::KEEP_MINE),
            false => (ConflictChoice::UseTheirs, known.theirs),
        };
        let command = Command::ResolveConflict {
            task: known.task.clone(),
            path: known.path.clone(),
            choice,
        };
        let said = format!("conflict {number}: {label}.\n");
        Act::Send(vec![command], said)
    }

    /// `/compare [N]`: the two versions of file N (or the latest), as
    /// Compare shows them. It decides nothing.
    pub fn compare(&self, number: Option<usize>) -> String {
        let number = match self.waiting_conflict(number, "/compare") {
            Ok(number) => number,
            Err(why) => return why,
        };
        let known = &self.conflicts[&number];
        match known.compare.trim().is_empty() {
            true => format!("Conflict {number} has no comparison to show.\n"),
            false => format!(
                "conflict {number}, your version against the task's:\n{}\n",
                known.compare.trim_end()
            ),
        }
    }
}

/// Conflict `number`, `known`, no longer waits: it is gone, with what to
/// print. Only that it no longer waits is known (settled in the window,
/// the task discarded, or landed again): the task's own line says why.
/// One being answered here says nothing.
fn no_longer(number: usize, known: &mut Conflict) -> String {
    let before = std::mem::replace(&mut known.stage, Stage::Gone);
    match before {
        Stage::Waiting => format!("conflict {number} no longer waits for you.\n"),
        Stage::Answering | Stage::Gone => String::new(),
    }
}

/// The conflict sheet for `conflict` of `record`, as text: its title, the
/// task it is from, the file, why the resolver left it, and whether only a
/// whole version can win.
fn sheet(record: &TaskRecord, conflict: &OpenConflict) -> String {
    let mut text = format!(
        "{}\n  From “{}”\n  {}\n  {}\n",
        asks_text::conflict_title(record, conflict),
        record.title,
        conflict.path,
        asks_text::conflict_reason(conflict)
    );
    if conflict.binary {
        text.push_str(&format!("  {}\n", asks_text::BINARY));
    }
    text
}

/// The commands that answer conflict `number`, in the sheet's words.
fn how(number: usize, theirs: &str) -> String {
    format!(
        "/resolve {number} mine: {}; /resolve {number} theirs: {theirs}; /compare {number} shows \
         the two versions.",
        asks_text::KEEP_MINE
    )
}

#[cfg(test)]
#[path = "conflict_tests.rs"]
mod tests;
