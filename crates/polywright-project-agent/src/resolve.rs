//! The conflict resolver: the files a landing (or an undo) could not merge
//! go to the `conflict_resolver` specialist, and only what it cannot settle
//! goes to the user.
//!
//! It works in a fresh workspace where each conflicted text file holds its
//! line merge with conflict markers, and is told each file's versions (the
//! base, the project's, the task's and the marked merge), the task's title
//! and summary (why it made its change) and the project's facts. More than
//! two files fan out, one worker per file. Its answer says, per file,
//! whether it merged it (the file in its workspace is the result), kept the
//! project's version, would use the task's, or could not decide, with a
//! line of why. Only a merge and the project's own version are carried out
//! by PolyWright: the task's version replaces the project's file, so it is
//! only recommended, on the task's card, until the user presses it (through
//! [`Service::choose_command`], which lands it logged and undoable). Its write fence is the conflicted files: PolyWright puts anything
//! else it wrote back, and reads only those files; when that cannot be done,
//! none of its merges is used.
//!
//! Before each resolution lands ([`polywright_core::landing::Lander::resolve`]),
//! PolyWright checks the project's copy is still the one the conflict was
//! found against; one that changed again lands again instead, and a new
//! conflict goes round once more. A file that is still open after that, or
//! that the resolver could not settle, waits for the user: the calm sheet
//! with Keep mine, Use the task's and Compare.

use std::sync::Arc;

use polywright_backend::tools::{ConflictsResolved, DispatchArgs, Resolution};
use polywright_core::landing::{Conflict, Landing, Workspace};
use polywright_core::task::{
    OpenConflict, TaskDisposition, TaskLanding, TaskRecord, TaskResult, TaskStatus,
};
use polywright_core::worker::with_details;
use polywright_core::{ConversationId, TaskId};
use polywright_landing::merge;

use crate::context;
use crate::service::Service;
use crate::tasks::{Launch, changed_file, plural};

pub(crate) mod model;

/// The conflict resolver's id.
pub(crate) const CONFLICT_RESOLVER: &str = "conflict_resolver";

/// How many resolver tasks may work for one task before what is still open
/// waits for the user.
pub(crate) const MAX_ROUNDS: usize = 2;

/// The longest version of a file the resolver is shown in its `conflicts`
/// input; it reads the rest of a longer one from its workspace.
pub(crate) const MAX_SHOWN: usize = 64 * 1024;

/// Why a file waits for the user when the resolver could not start.
pub(crate) const NOT_STARTED: &str = "The conflict resolver couldn't start.";

/// Why a file waits for the user when the resolver did not finish.
pub(crate) const NOT_FINISHED: &str = "The conflict resolver didn't finish.";

/// Why a file waits for the user when the resolver's answer said nothing
/// about it.
pub(crate) const NOT_ANSWERED: &str = "The conflict resolver didn't say how to settle it.";

/// Why a file the resolver merged waits for the user anyway.
pub(crate) const STILL_MARKED: &str = "The conflict resolver left conflict markers in it.";

/// Why a file waits for the user when the resolver's merge could not be
/// read.
pub(crate) const NOT_WRITTEN: &str = "The conflict resolver didn't write its merge.";

/// Why a file the resolver merged waits for the user anyway: what it wrote
/// could not be checked against its fence.
pub(crate) const UNFENCED: &str =
    "PolyWright couldn't check what the conflict resolver wrote, so its merge wasn't used.";

/// Why a file waits for the user after it kept changing.
pub(crate) const KEPT_CHANGING: &str = "Your copy kept changing while it was being settled.";

/// Why a file waits for the user when its resolution could not land.
pub(crate) const NOT_LANDED: &str = "PolyWright couldn't write the settled file.";

/// Why a file waits for the user when the resolver chose a way to settle
/// a working copy for it.
pub(crate) const NOT_FOR_FILES: &str =
    "The conflict resolver chose a way to settle a working copy, not a file.";

/// What the card's button for the task's version says, for a landing.
pub(crate) const USE_THEIRS_LABEL: &str = "Use the task's";

/// What the card's button for the version from before the task says, for
/// an undo.
pub(crate) const UNDO_ANYWAY_LABEL: &str = "Undo it anyway";

/// What using the task's version loses, stated on the card.
pub(crate) const THEIRS_LOSES: &str = "It replaces the project's version of this file.";

/// A landed file's conflict, as the `conflicts` input tags it.
pub(crate) const FILE_LANDING: &str = "file_landing";

/// What a resolver task is for: the task whose conflicts it settles, and
/// the files to write into its workspace before it starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Resolving {
    /// The task whose conflicts it settles.
    pub(crate) task: TaskId,
    /// Each conflicted text file, by path, as its line merge with markers.
    pub(crate) files: Vec<(String, Vec<u8>)>,
}

impl Resolving {
    /// Write the marked files into `workspace`. One that cannot be written
    /// is left as the project has it: the resolver still reads its versions
    /// in its `conflicts` input.
    pub(crate) fn seed(&self, workspace: &Workspace) {
        for (path, bytes) in &self.files {
            let file = workspace.dir.join(path);
            let written = file
                .parent()
                .map_or(Ok(()), std::fs::create_dir_all)
                .and_then(|()| std::fs::write(&file, bytes));
            if let Err(error) = written {
                tracing::warn!(%path, %error, "a marked file could not be written for the resolver");
            }
        }
    }
}

impl Service {
    /// Send `conflicts`, `record`'s open conflicts, to a new resolver task.
    /// When it cannot start, they wait for the user.
    pub(crate) fn start_resolver(self: &Arc<Self>, record: &TaskRecord, conflicts: &[Conflict]) {
        let problem = match self.run_problem() {
            Some(problem) => problem,
            None => match self.launch(self.resolver_launch(record, conflicts)) {
                Ok(()) => return,
                Err(problem) => problem,
            },
        };
        tracing::info!(%problem, "the conflict resolver could not start");
        let mut record = record.clone();
        self.unresolve_all(&mut record, &with_details(NOT_STARTED, &problem));
    }

    /// The resolver task for `conflicts`, `record`'s.
    fn resolver_launch(&self, record: &TaskRecord, conflicts: &[Conflict]) -> Launch {
        let count = conflicts.len();
        let files = conflicts
            .iter()
            .filter(|conflict| !conflict.binary)
            // A file the task removed has nothing to seed.
            .filter_map(|conflict| {
                let marked = conflict.marked.as_ref().or(conflict.theirs.as_ref());
                marked.map(|marked| (conflict.path.clone(), marked.clone().into_bytes()))
            })
            .collect();
        let paths: Vec<&str> = conflicts
            .iter()
            .map(|conflict| conflict.path.as_str())
            .collect();
        let summary = record
            .result
            .as_ref()
            .map_or("", |result| result.summary.as_str());
        let action = match record
            .landing
            .as_ref()
            .is_some_and(|landing| landing.undoing)
        {
            true => "Undoing",
            false => "Landing",
        };
        let task = format!(
            "{action} the task \"{}\" ran into {count} {} that the project also changed: {}. \
             Settle each one, as the conflicts input shows them.",
            record.title,
            plural(count, "file", "files"),
            paths.join(", ")
        );
        let original = format!("Title: {}\nSummary: {summary}", record.title);
        let project = context::project_block(self.manifest().as_ref(), &self.project.name);
        Launch {
            args: DispatchArgs {
                copy: Vec::new(),
                repairing: None,
                specialist: CONFLICT_RESOLVER.to_string(),
                title: format!(
                    "Resolve {count} {} in \"{}\"",
                    plural(count, "conflict", "conflicts"),
                    record.title
                ),
                task,
                constraints: Vec::new(),
                acceptance: Vec::new(),
                live_view: false,
                items: Vec::new(),
                target: None,
                new_panels: Vec::new(),
                focus: None,
                ambiguous: false,
                animation: None,
                slot: None,
                count: None,
                missing: false,
                file: None,
                inputs: Default::default(),
            },
            definition: self.catalog.conflict_resolver.clone(),
            conversation: record
                .conversation
                .clone()
                .unwrap_or_else(ConversationId::generate),
            caller: None,
            scout: None,
            context: vec![
                ("conflicts".to_string(), conflicts_input(conflicts)),
                ("original".to_string(), original),
                ("project".to_string(), project),
            ],
            allow: Vec::new(),
            filing: false,
            resolving: Some(Resolving {
                task: record.id.clone(),
                files,
            }),
        }
    }

    /// The resolver task `resolver` ended with `result`: land what it
    /// settled for the task it worked for, and leave the rest to the user.
    pub(crate) fn resolver_finished(
        self: &Arc<Self>,
        mut resolver: TaskRecord,
        result: &TaskResult,
    ) {
        if resolver.resolves.as_ref().is_some_and(model::is_batch) {
            return self.model_resolver_finished(resolver, result);
        }
        let workspace = self.lander.find(&resolver.id);
        let answer = match resolver.status {
            TaskStatus::Succeeded => parse_answer(&result.summary),
            _ => None,
        };
        let original = resolver
            .resolves
            .as_ref()
            .and_then(|task| self.task_record(task));
        let settled = match (original, answer) {
            (Some(mut record), Some(answer)) => {
                self.apply_answer(&mut record, workspace.as_ref(), &answer)
            }
            (Some(mut record), None) => {
                self.unresolve_all(&mut record, NOT_FINISHED);
                Vec::new()
            }
            (None, _) => Vec::new(),
        };
        if let Some(workspace) = workspace
            && let Err(error) = self.lander.close(&workspace)
        {
            tracing::warn!(%error, "the conflict resolver's workspace could not be removed");
        }
        resolver.landing = Some(TaskLanding {
            files: settled,
            ..TaskLanding::default()
        });
        resolver.disposition = TaskDisposition::Landed;
        self.save_and_show(&resolver);
    }

    /// Carry out `answer` for `record`'s open conflicts, reading merged
    /// files from the resolver's `workspace`. Returns the files settled.
    fn apply_answer(
        self: &Arc<Self>,
        record: &mut TaskRecord,
        workspace: Option<&Workspace>,
        answer: &ConflictsResolved,
    ) -> Vec<String> {
        let open: Vec<OpenConflict> = record
            .open_conflicts()
            .iter()
            .filter(|conflict| conflict.unresolved.is_none())
            .cloned()
            .collect();
        let fence: Vec<String> = open.iter().map(|conflict| conflict.path.clone()).collect();
        // A resolver whose workspace is gone wrote nothing to fence. One
        // whose fence failed is not trusted for its merges.
        let fenced = workspace
            .map(|workspace| self.fence_resolver(workspace, &fence).map(|()| workspace))
            .transpose();
        let workspace = fenced.as_ref().copied().map_err(String::as_str);
        let target = self.workspace_of(record);
        let undoing = record
            .landing
            .as_ref()
            .is_some_and(|landing| landing.undoing);
        let mut settled = Vec::new();
        let mut again = Vec::new();
        for conflict in &open {
            let said = answer.files.iter().find(|file| file.path == conflict.path);
            let contents = match said {
                None => Err(NOT_ANSWERED.to_string()),
                Some(file) => {
                    self.resolution(conflict, file.outcome, &file.why, undoing, workspace)
                }
            };
            let contents = match contents {
                Ok(contents) => contents,
                Err(why) => {
                    unresolve(record, &conflict.path, &why);
                    continue;
                }
            };
            let current = self.project_file(&conflict.path);
            if current.as_deref().map(merge::fingerprint) != conflict.ours {
                again.push(conflict.path.clone());
                continue;
            }
            match self
                .lander
                .resolve(&target, &conflict.path, contents.as_deref())
            {
                Ok(_) => {
                    settled.push(conflict.path.clone());
                    settle_path(record, &conflict.path);
                }
                Err(error) => {
                    let why = with_details(NOT_LANDED, &error.to_string());
                    unresolve(record, &conflict.path, &why);
                }
            }
        }
        let fresh = self.land_again(record, &target, &again);
        self.after_round(record, &target, &fresh);
        settled
    }

    /// Put back anything the resolver wrote outside `fence`, its conflicted
    /// files; `Err` with why when what it wrote cannot be told, or put back.
    fn fence_resolver(&self, workspace: &Workspace, fence: &[String]) -> Result<(), String> {
        let changes = self
            .lander
            .changes(workspace)
            .map_err(|error| error.to_string())?;
        let outside: Vec<String> = changes
            .iter()
            .map(|change| changed_file(change).path)
            .filter(|path| !fence.contains(path))
            .collect();
        match outside.is_empty() {
            true => Ok(()),
            false => self
                .lander
                .revert(workspace, &outside)
                .map_err(|error| error.to_string()),
        }
    }

    /// The contents `outcome` settles `conflict` with: the resolver's merge
    /// from its `workspace` or the project's version; `Err` with why it
    /// waits for the user instead, as the task's version always does: it
    /// replaces the user's file, so it is only recommended. A merge is used only from a
    /// workspace whose fence held, and only from a regular file there, never
    /// through a link.
    fn resolution(
        &self,
        conflict: &OpenConflict,
        outcome: Resolution,
        why: &str,
        undoing: bool,
        workspace: Result<Option<&Workspace>, &str>,
    ) -> Result<Option<Vec<u8>>, String> {
        match outcome {
            Resolution::Rebase | Resolution::Fork | Resolution::Discard => {
                Err(NOT_FOR_FILES.to_string())
            }
            Resolution::Unresolved => Err(match why.trim() {
                "" => NOT_ANSWERED.to_string(),
                why => why.to_string(),
            }),
            Resolution::Ours => Ok(self.project_file(&conflict.path)),
            // The task's version replaces the user's file: only the user
            // presses that, on the card, so the resolver recommends it.
            Resolution::Theirs => Err(recommended(why, undoing)),
            Resolution::Merged => workspace
                .map_err(|error| with_details(UNFENCED, error))?
                .map(|workspace| workspace.dir.join(&conflict.path))
                .filter(|file| file.symlink_metadata().is_ok_and(|meta| meta.is_file()))
                .and_then(|file| std::fs::read(file).ok())
                .ok_or_else(|| NOT_WRITTEN.to_string())
                .and_then(
                    |bytes| match merge::has_markers(&String::from_utf8_lossy(&bytes)) {
                        true => Err(STILL_MARKED.to_string()),
                        false => Ok(Some(bytes)),
                    },
                ),
        }
    }

    /// Land `paths` again, which changed in the project while they were
    /// being resolved: what merges now lands, and a new conflict replaces
    /// the old one, to go round again (returned). An undo's file, which
    /// cannot land again, waits for the user.
    fn land_again(
        &self,
        record: &mut TaskRecord,
        workspace: &Workspace,
        paths: &[String],
    ) -> Vec<Conflict> {
        if paths.is_empty() {
            return Vec::new();
        }
        let undoing = record
            .landing
            .as_ref()
            .is_some_and(|landing| landing.undoing);
        let landed = match undoing {
            true => None,
            false => self.lander.land(workspace, Some(paths)).ok(),
        };
        let Some(Landing { conflicts, .. }) = landed else {
            for path in paths {
                unresolve(record, path, KEPT_CHANGING);
            }
            return Vec::new();
        };
        for path in paths {
            match conflicts.iter().find(|conflict| &conflict.path == path) {
                Some(conflict) => {
                    let fresh = self.open_conflict(conflict);
                    let open = record
                        .landing
                        .iter_mut()
                        .flat_map(|landing| landing.conflicts.iter_mut())
                        .filter(|open| open.path == *path);
                    open.for_each(|open| *open = fresh.clone());
                }
                // It landed, merged, or the project caught up with it.
                None => settle_path(record, path),
            }
        }
        conflicts
    }

    /// After a round: go round again for `fresh` conflicts, while rounds
    /// are left; otherwise the task has landed, or it waits for the user.
    fn after_round(
        self: &Arc<Self>,
        record: &mut TaskRecord,
        workspace: &Workspace,
        fresh: &[Conflict],
    ) {
        if record.open_conflicts().is_empty() {
            return self.finish_landing(record, workspace);
        }
        if !fresh.is_empty() && self.rounds(&record.id) < MAX_ROUNDS {
            record.disposition = TaskDisposition::Resolving;
            self.save_and_show(record);
            return self.start_resolver(record, fresh);
        }
        self.unresolve_all(record, KEPT_CHANGING);
        self.emit_history();
    }

    /// How many resolver tasks have worked for the task `id` so far. When
    /// that can't be told, the tasks unreadable, it has had them all.
    fn rounds(&self, id: &TaskId) -> usize {
        let Ok(tasks) = self.store.load_tasks() else {
            return MAX_ROUNDS;
        };
        tasks
            .iter()
            .filter(|task| task.resolves.as_ref() == Some(id))
            .count()
    }

    /// Every conflict of `record` the resolver has not settled waits for
    /// the user, for `why`.
    pub(crate) fn unresolve_all(&self, record: &mut TaskRecord, why: &str) {
        for conflict in record.open_conflicts().to_vec() {
            if conflict.unresolved.is_none() {
                unresolve(record, &conflict.path, why);
            }
        }
        record.disposition = TaskDisposition::NeedsYou;
        self.save_and_show(record);
    }
}

/// Why a file waits for the user when the resolver would use the task's
/// version (or, for an undo, the one from before it): its suggestion by
/// the card's label for it, its reason, and what it loses.
pub(crate) fn recommended(why: &str, undoing: bool) -> String {
    let label = match undoing {
        true => UNDO_ANYWAY_LABEL,
        false => USE_THEIRS_LABEL,
    };
    match why.trim().trim_end_matches('.') {
        "" => format!("The conflict resolver suggests \"{label}\". {THEIRS_LOSES}"),
        why => format!("The conflict resolver suggests \"{label}\": {why}. {THEIRS_LOSES}"),
    }
}

/// `path` of `record` is settled: off its conflicts, onto its files.
fn settle_path(record: &mut TaskRecord, path: &str) {
    let landing = record.landing.get_or_insert_with(TaskLanding::default);
    landing.conflicts.retain(|conflict| conflict.path != path);
    let known = landing.files.iter().any(|file| file == path);
    landing.files.extend((!known).then(|| path.to_string()));
}

/// `path`'s conflict in `record` waits for the user, for `why`.
fn unresolve(record: &mut TaskRecord, path: &str, why: &str) {
    let conflicts = record
        .landing
        .iter_mut()
        .flat_map(|landing| landing.conflicts.iter_mut());
    for conflict in conflicts.filter(|conflict| conflict.path == path) {
        conflict.unresolved = Some(why.to_string());
    }
}

/// The resolver's answer in `summary`: its JSON, alone or in a fenced
/// block.
pub(crate) fn parse_answer(summary: &str) -> Option<ConflictsResolved> {
    let text = summary.trim();
    let text = text
        .strip_prefix("```json")
        .or_else(|| text.strip_prefix("```"))
        .and_then(|inner| inner.strip_suffix("```"))
        .unwrap_or(text);
    serde_json::from_str(text.trim()).ok()
}

/// `text`, cut at [`MAX_SHOWN`] bytes with a note when it is longer.
fn shown(text: &str) -> String {
    if text.len() <= MAX_SHOWN {
        return text.to_string();
    }
    let end = (0..=MAX_SHOWN)
        .rev()
        .find(|at| text.is_char_boundary(*at))
        .unwrap_or(0);
    let head = text.get(..end).unwrap_or_default();
    format!("{head}\n(cut here: read the rest from the file)")
}

/// The resolver's `conflicts` input: for each file, whether it is binary,
/// then its base, the project's version, the task's version and the marked
/// line merge, each cut at [`MAX_SHOWN`] bytes.
pub(crate) fn conflicts_input(conflicts: &[Conflict]) -> String {
    let version = |text: &Option<String>, binary: bool, missing: &str| match (text, binary) {
        (None, _) => missing.to_string(),
        (Some(_), true) => "(binary)".to_string(),
        (Some(text), false) => shown(text),
    };
    let blocks: Vec<String> = conflicts
        .iter()
        .map(|conflict| {
            let binary = conflict.binary;
            let kind = match binary {
                true => "binary: only a whole version can win (ours or theirs)",
                false => "text: the file in your workspace holds the marked line merge",
            };
            format!(
                "--- conflict: {} ---\nkind: {FILE_LANDING}\n{kind}\n\n[base: before either changed it]\n{}\n\n\
                 [ours: the project's version now]\n{}\n\n[theirs: the task's version]\n{}\n\n\
                 [marked: the line merge with conflict markers]\n{}\n",
                conflict.path,
                version(
                    &conflict.base,
                    binary,
                    "(no such file: both sides added it)"
                ),
                version(&conflict.ours, binary, "(the project removed it)"),
                version(&conflict.theirs, binary, "(the task removed it)"),
                version(&conflict.marked, binary, "(none: a whole version must win)"),
            )
        })
        .collect();
    blocks.join("\n")
}

#[cfg(test)]
mod tests;
