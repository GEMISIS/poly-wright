//! Landing (contract §17.1): a finished task's changes reach the project on
//! their own, with no Apply step.
//!
//! When a task ends, [`Service::settle`] decides what becomes of its
//! workspace: a task that succeeded lands, a stopped one is thrown away, and
//! a failed one keeps its workspace for a while, so the user can see what it
//! did and land it anyway. A landing that conflicts hands the files that did
//! not merge to the conflict resolver ([`crate::resolve`]); the rest are in
//! the project already. Every landing can be undone from History, and an
//! undo that conflicts goes through the same resolver.
//!
//! None of it touches git, unless the user turned on "Commit each landed
//! task to git": then each landing (and each undo) is one commit of exactly
//! its files on the current branch.
//!
//! Errors reach the user as a plain sentence, with what went wrong behind
//! Details ([`polywright_core::worker::with_details`]); raw tool output never
//! leads.

use std::collections::BTreeSet;
use std::sync::Arc;

use polywright_core::MARKER_DIR;
use polywright_core::TaskId;
use polywright_core::landing::{Conflict, LandError, Landing, Workspace};
use polywright_core::panel_versions::ChangedBy;
use polywright_core::task::{
    ConflictChoice, OpenConflict, TaskDisposition, TaskLanding, TaskRecord, TaskStatus,
};
use polywright_core::worker::{Event, NoticeLevel, Subject, with_details};
use polywright_core::workspace::LOCAL_FILES;
use polywright_landing::merge;

use crate::service::Service;
use crate::versions::touched_panels;

/// Why a task's changes could not land.
pub(crate) const COULD_NOT_LAND: &str =
    "PolyWright couldn't bring this task's changes into your project.";

/// Why a task has nothing to land: its workspace is gone.
pub(crate) const NO_WORKSPACE: &str = "This task's copy of the project is gone, so there is \
    nothing left to land.";

/// Why nothing a task changed lands: its write fence could not tell what it
/// may keep.
pub(crate) const NOT_FENCED: &str = "PolyWright couldn't check which of this task's changes \
    it may keep, so none of them landed.";

/// Why nothing a task changed lands: it changed files no agent writes, and
/// they couldn't all be put back.
pub(crate) const FLOOR_HELD: &str = "This task changed files no agent may write (PolyWright's \
    own state, git's, or outside the project), and PolyWright couldn't put them all back, so \
    none of its changes landed.";

/// Why LandTask is refused for a task that is not waiting to land.
pub(crate) const NOTHING_TO_LAND: &str = "This task has nothing waiting to land.";

/// Why UndoTask is refused for a task that has not landed.
pub(crate) const NOTHING_TO_UNDO: &str = "This task has nothing to undo.";

/// Why an undo failed.
pub(crate) const COULD_NOT_UNDO: &str = "PolyWright couldn't undo this task.";

/// Why the user's choice for a conflict is refused: the file is settled.
pub(crate) const SETTLED: &str = "That file is settled already.";

/// Why the user's choice for a conflict could not be carried out.
pub(crate) const COULD_NOT_SETTLE: &str = "PolyWright couldn't settle that file.";

/// Why a landed task could not be committed.
pub(crate) const COULD_NOT_COMMIT: &str =
    "The task landed, but PolyWright couldn't commit it to git.";

/// Why History could not be read.
pub(crate) const NO_HISTORY: &str = "PolyWright couldn't read what has landed.";

impl Service {
    /// A task ended with its status in `record`: land it, throw it away, or
    /// keep it to land later. Saves and shows the record.
    pub(crate) fn settle(self: &Arc<Self>, record: &mut TaskRecord) {
        match record.status {
            TaskStatus::Succeeded => self.land_task(record),
            TaskStatus::Cancelled => {
                self.close_workspace(record);
                record.disposition = TaskDisposition::Discarded;
                self.save_and_show(record);
            }
            // A failed task keeps its workspace, to see what it did or land
            // it anyway.
            _ => {}
        }
    }

    /// Land every change `record`'s workspace holds, or, when its write
    /// fence holds it ([`TaskLanding::fence`]), only what the fence lets
    /// through. A task whose fence could not tell what it may keep
    /// ([`TaskLanding::unfenced`]) lands nothing.
    pub(crate) fn land_task(self: &Arc<Self>, record: &mut TaskRecord) {
        // A task the floor held is checked again: once its workspace is
        // clean, it lands.
        if record
            .landing
            .as_ref()
            .is_some_and(|held| held.floor.is_some())
        {
            let mut result = record.result.clone().unwrap_or_default();
            self.hold_floor(record, &mut result);
            record.result = Some(result);
        }
        let held = record.landing.clone().unwrap_or_default();
        let found = self.lander.find(&record.id);
        if let Some(why) = held.floor.filter(|_| found.is_some()) {
            return self.not_landed(record, FLOOR_HELD, &why);
        }
        let landed = match (found, held.unfenced) {
            (Some(_), Some(why)) => return self.not_landed(record, NOT_FENCED, &why),
            (Some(workspace), None) => self
                .land_versioned(record, &workspace, held.fence.as_deref())
                .map(|landing| (workspace, landing)),
            (None, _) => Err(LandError::Missing {
                what: "workspace".to_string(),
                task: record.id.0.clone(),
            }),
        };
        match landed {
            Ok((workspace, landing)) => self.landed(record, &workspace, landing),
            Err(LandError::Missing { .. }) => self.not_landed(record, NO_WORKSPACE, ""),
            Err(error) => self.not_landed(record, COULD_NOT_LAND, &error.to_string()),
        }
    }

    /// Land `workspace`'s changes (or only `fence`) for `record`, keeping a
    /// version of each panel they touch before and after, by the task.
    fn land_versioned(
        &self,
        record: &TaskRecord,
        workspace: &Workspace,
        fence: Option<&[String]>,
    ) -> Result<Landing, LandError> {
        let changes = self.lander.changes(workspace).unwrap_or_default();
        let paths = changes.iter().map(crate::stage_times::changed_path);
        let paths: Vec<&str> = paths
            .filter(|path| fence.is_none_or(|fence| fence.iter().any(|kept| kept == path)))
            .collect();
        let ids = touched_panels(paths);
        let _changing = self.panel_change();
        self.before_panel_change(&ids);
        let landing = self.lander.land(workspace, fence);
        let by = ChangedBy::Task {
            title: record.title.clone(),
        };
        self.after_panel_change(&ids, by, "");
        landing
    }

    /// `record` could not land: say why, plainly, and keep it waiting.
    fn not_landed(&self, record: &mut TaskRecord, problem: &str, details: &str) {
        let landing = record.landing.get_or_insert_with(TaskLanding::default);
        landing.problem = Some(problem.to_string());
        landing.details = (!details.is_empty()).then(|| details.to_string());
        record.disposition = TaskDisposition::Pending;
        self.save_and_show(record);
        let title = &record.title;
        let text = format!("“{title}” finished, but its changes didn't land. {problem}");
        self.emit(Event::Notice {
            level: NoticeLevel::Warning,
            text: with_details(&text, details),
        });
    }

    /// `landing` came back for `record`: what merged is in the project, and
    /// what did not goes to the conflict resolver.
    pub(crate) fn landed(
        self: &Arc<Self>,
        record: &mut TaskRecord,
        workspace: &Workspace,
        landing: Landing,
    ) {
        self.record_landed(&record.id, &record.specialist, &landing);
        self.keep_reads(record);
        // What landed earlier, a panel at a time while the task built them,
        // is in the lander's history, not in this landing: it counts too.
        let earlier: Vec<String> = self
            .lander
            .history()
            .into_iter()
            .flatten()
            .filter(|landed| landed.task == record.id)
            .flat_map(|landed| landed.files)
            .map(|change| crate::stage_times::changed_path(&change).to_string())
            .collect();
        let entry = record.landing.get_or_insert_with(TaskLanding::default);
        entry.problem = None;
        entry.details = None;
        let mut new: Vec<String> = Vec::new();
        for path in earlier.iter().chain(&landing.landed).chain(&landing.merged) {
            if !entry.files.contains(path) && !new.contains(path) {
                new.push(path.clone());
            }
        }
        entry.files.extend(new);
        // Tool state the task generated in its copy stayed behind: its card
        // says how much, and where.
        if let Some(note) = polywright_landing::left_out_note(&landing.left_out) {
            entry.left_out = Some(note);
        }
        // Its changed files are what landed, or waits to be settled: what
        // stayed behind, left out or held back by its fence, is not among
        // them.
        let settling = landing.conflicts.iter().map(|conflict| &conflict.path);
        let reached: BTreeSet<&String> = entry.files.iter().chain(settling).collect();
        if let Some(result) = &mut record.result {
            result
                .changed_files
                .retain(|file| reached.contains(&file.path));
        }
        self.reload_panels(&landing);
        if landing.conflicts.is_empty() {
            return self.finish_landing(record, workspace);
        }
        entry.conflicts = landing
            .conflicts
            .iter()
            .map(|conflict| self.open_conflict(conflict))
            .collect();
        record.disposition = TaskDisposition::Resolving;
        self.save_and_show(record);
        self.emit_history();
        self.start_resolver(record, &landing.conflicts);
    }

    /// Everything `record` changed is settled: it reads as landed (or, for
    /// an undo, undone), its workspace closes, and it is committed when the
    /// user asked for that.
    pub(crate) fn finish_landing(self: &Arc<Self>, record: &mut TaskRecord, workspace: &Workspace) {
        let landing = record.landing.get_or_insert_with(TaskLanding::default);
        let undoing = landing.undoing;
        landing.conflicts.clear();
        landing.undoing = false;
        record.disposition = match undoing {
            true => TaskDisposition::Undone,
            false => TaskDisposition::Landed,
        };
        // Its files are in: what it staged about the items is placed; or,
        // undone, what was placed is put back with them.
        match undoing {
            false => self.place_task(record),
            true => self.unplace_task(record),
        }
        if let Err(error) = self.lander.close(workspace) {
            tracing::warn!(%error, "a landed task's workspace could not be removed");
        }
        self.save_and_show(record);
        self.emit_history();
        let verb = match undoing {
            true => "Undo ",
            false => "",
        };
        let files = record
            .landing
            .as_ref()
            .map(|landing| landing.files.clone())
            .unwrap_or_default();
        self.commit_landed(&files, &format!("PolyWright: {verb}{}", record.title));
        // A setup's scaffold, landed or undone, carries its setup on.
        self.scaffold_settled(record);
        // And a plan in order that waited on its files being settled.
        self.chain_task_landed(record);
    }

    /// The conflict as the record keeps it: with Compare's diff of the
    /// project's version against the task's, the task's version to use,
    /// and a fingerprint of the project's version now.
    pub(crate) fn open_conflict(&self, conflict: &Conflict) -> OpenConflict {
        let ours = merge::version_bytes(conflict.ours.as_deref(), conflict.binary);
        let theirs = merge::version_bytes(conflict.theirs.as_deref(), conflict.binary);
        OpenConflict {
            path: conflict.path.clone(),
            binary: conflict.binary,
            unresolved: None,
            compare: merge::unified(&conflict.path, ours.as_deref(), theirs.as_deref()),
            theirs: conflict.theirs.clone(),
            ours: ours.as_deref().map(merge::fingerprint),
        }
    }

    /// Commit `files` to git with `message`, when the user asked for each
    /// landing to be committed and the project uses git.
    fn commit_landed(&self, files: &[String], message: &str) {
        if files.is_empty() || !self.user_settings().commit_landed || !self.vcs.is_repo() {
            return;
        }
        if let Err(error) = self.vcs.commit_paths(files, message) {
            self.emit(Event::Notice {
                level: NoticeLevel::Warning,
                text: with_details(COULD_NOT_COMMIT, &error.to_string()),
            });
        }
    }

    /// Show the workspace again when `landing` changed a panel's file, so a
    /// landed panel shows at once.
    fn reload_panels(&self, landing: &Landing) {
        let panels = [
            format!("{MARKER_DIR}/panels/"),
            format!("{LOCAL_FILES}panels/"),
        ];
        let touched = landing
            .landed
            .iter()
            .chain(&landing.merged)
            .any(|path| panels.iter().any(|dir| path.starts_with(dir.as_str())));
        if touched {
            self.load_workspace();
        }
    }

    /// Close `record`'s workspace, if it has one.
    pub(crate) fn close_workspace(&self, record: &TaskRecord) {
        if let Some(workspace) = self.lander.find(&record.id)
            && let Err(error) = self.lander.close(&workspace)
        {
            tracing::warn!(%error, "a task's workspace could not be removed");
        }
        // What it staged goes with it: nothing it did lands.
        let staged = polywright_context::stage::StagedRun::new(&self.project.root, &record.id.0);
        if let Err(error) = staged.clear() {
            tracing::warn!(%error, "a task's staged outputs could not be removed");
        }
    }

    /// Save `record` and show it.
    pub(crate) fn save_and_show(&self, record: &TaskRecord) {
        self.save_task(record);
        self.emit(Event::TaskUpdated(Box::new(record.clone())));
    }

    /// Show every landed task, for History.
    pub(crate) fn emit_history(&self) {
        match self.lander.history() {
            Ok(history) => self.emit(Event::History(history)),
            Err(error) => self.emit(Event::Notice {
                level: NoticeLevel::Warning,
                text: with_details(NO_HISTORY, &error.to_string()),
            }),
        }
    }

    // ── Commands ────────────────────────────────────────────────────────

    /// LandTask: land a finished task whose changes did not land on their
    /// own (a failed task's, after the user confirmed, or one whose landing
    /// went wrong), on its own task.
    pub(crate) fn land_command(self: &Arc<Self>, task: TaskId) {
        self.spawn(Box::new(move |service| {
            let waiting = service.task_record(&task).filter(|record| {
                record.status.is_terminal() && record.disposition == TaskDisposition::Pending
            });
            match waiting {
                Some(mut record) => service.land_task(&mut record),
                None => service.refuse_with(
                    NoticeLevel::Warning,
                    Subject::Task(task),
                    NOTHING_TO_LAND.to_string(),
                ),
            }
        }));
    }

    /// UndoTask: put a landed task's files back, on its own task. What was
    /// changed since merges back; what does not goes to the resolver.
    pub(crate) fn undo_command(self: &Arc<Self>, task: TaskId) {
        self.spawn(Box::new(move |service| service.undo(&task)));
    }

    fn undo(self: &Arc<Self>, task: &TaskId) {
        let subject = Subject::Task(task.clone());
        let landed = self
            .task_record(task)
            .filter(|record| record.disposition == TaskDisposition::Landed);
        let Some(mut record) = landed else {
            return self.refuse_with(NoticeLevel::Warning, subject, NOTHING_TO_UNDO.to_string());
        };
        let files = record.landing.as_ref().map(|landing| landing.files.clone());
        let ids = touched_panels(files.iter().flatten().map(String::as_str));
        let changing = self.panel_change();
        self.before_panel_change(&ids);
        let undone = self.lander.undo(task);
        let summary = format!("Undid “{}”", record.title);
        self.after_panel_change(&ids, ChangedBy::You, &summary);
        drop(changing);
        let landing = match undone {
            Ok(landing) => landing,
            Err(LandError::Missing { .. }) => {
                return self.refuse_with(
                    NoticeLevel::Warning,
                    subject,
                    NOTHING_TO_UNDO.to_string(),
                );
            }
            Err(error) => {
                let message = with_details(COULD_NOT_UNDO, &error.to_string());
                return self.refuse_with(NoticeLevel::Error, subject, message);
            }
        };
        self.reload_panels(&landing);
        let entry = record.landing.get_or_insert_with(TaskLanding::default);
        entry.undoing = true;
        // An undo settles through a workspace that is gone: the lander
        // writes the project and keeps the record.
        let workspace = Workspace {
            task: task.clone(),
            dir: record.workdir.clone(),
        };
        if landing.conflicts.is_empty() {
            return self.finish_landing(&mut record, &workspace);
        }
        entry.conflicts = landing
            .conflicts
            .iter()
            .map(|conflict| self.open_conflict(conflict))
            .collect();
        record.disposition = TaskDisposition::Resolving;
        self.save_and_show(&record);
        self.emit_history();
        self.start_resolver(&record, &landing.conflicts);
    }

    /// ResolveConflict: the user settled a file the resolver could not, on
    /// its own task.
    pub(crate) fn choose_command(
        self: &Arc<Self>,
        task: TaskId,
        path: String,
        choice: ConflictChoice,
    ) {
        self.spawn(Box::new(move |service| {
            service.choose(&task, &path, choice)
        }));
    }

    fn choose(self: &Arc<Self>, task: &TaskId, path: &str, choice: ConflictChoice) {
        let subject = Subject::Conflict {
            task: task.clone(),
            path: path.to_string(),
        };
        // Read once: a read that fails says so and sends nothing else, so
        // nothing is taken as the task being gone.
        let records = match self.store.load_tasks() {
            Ok(records) => records,
            Err(error) => {
                let message = format!("Could not read the task records: {error}");
                return self.refuse_with(NoticeLevel::Warning, subject, message);
            }
        };
        let record = records.iter().find(|record| record.id == *task).cloned();
        let found = record.clone().and_then(|record| {
            let conflict = record
                .open_conflicts()
                .iter()
                .find(|conflict| conflict.path == path)
                .cloned();
            conflict.map(|conflict| (record, conflict))
        });
        let Some((mut record, conflict)) = found else {
            // What is true first (the task as it stands, or the tasks when
            // it is gone), so the refusal is never read as the file waiting
            // on the user again.
            match record {
                Some(record) => self.emit(Event::TaskUpdated(Box::new(record))),
                None => self.emit(Event::Tasks(records)),
            }
            return self.refuse_with(NoticeLevel::Warning, subject, SETTLED.to_string());
        };
        let contents = match choice {
            ConflictChoice::KeepMine => self.project_file(path),
            ConflictChoice::UseTheirs => {
                merge::version_bytes(conflict.theirs.as_deref(), conflict.binary)
            }
        };
        let workspace = self.workspace_of(&record);
        if let Err(error) = self.lander.resolve(&workspace, path, contents.as_deref()) {
            let message = with_details(COULD_NOT_SETTLE, &error.to_string());
            return self.refuse_with(NoticeLevel::Error, subject, message);
        }
        self.settled(&mut record, &workspace, path);
    }

    /// `path` of `record` is settled: once nothing is left open, the task
    /// has landed (or been undone); otherwise it still needs the user.
    pub(crate) fn settled(
        self: &Arc<Self>,
        record: &mut TaskRecord,
        workspace: &Workspace,
        path: &str,
    ) {
        let entry = record.landing.get_or_insert_with(TaskLanding::default);
        entry.conflicts.retain(|conflict| conflict.path != path);
        if !entry.files.iter().any(|file| file == path) {
            entry.files.push(path.to_string());
        }
        if entry.conflicts.is_empty() {
            return self.finish_landing(record, workspace);
        }
        self.save_and_show(record);
        self.emit_history();
    }

    /// The workspace `record` lands through: its own, or, once that is
    /// closed, one that names it, which the lander still records under.
    pub(crate) fn workspace_of(&self, record: &TaskRecord) -> Workspace {
        self.lander.find(&record.id).unwrap_or_else(|| Workspace {
            task: record.id.clone(),
            dir: record.workdir.clone(),
        })
    }

    /// The project's own copy of `path`, if it has one.
    pub(crate) fn project_file(&self, path: &str) -> Option<Vec<u8>> {
        std::fs::read(self.project.root.join(path)).ok()
    }
}

/// How a scaffold's landing came out, for the creator's Scaffold step:
/// `Ok` once it is in the project, otherwise why not.
pub(crate) fn landing_outcome(record: &TaskRecord) -> Result<(), String> {
    match record.disposition {
        TaskDisposition::Landed => Ok(()),
        TaskDisposition::Resolving | TaskDisposition::NeedsYou => Err(format!(
            "{} of its files also changed in your project, so they're being settled",
            record.open_conflicts().len()
        )),
        _ => Err(record
            .landing
            .as_ref()
            .and_then(|landing| landing.problem.clone())
            .unwrap_or_else(|| COULD_NOT_LAND.to_string())),
    }
}
