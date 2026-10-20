//! Round 4's tasks, brought in once (contract §17.1).
//!
//! Before landing, a finished task's changes waited on its own git branch,
//! `polywright/<task>`, in a worktree under `.polywright/worktrees/`, for
//! the user to apply or discard in Changes. Changes is gone, so the first
//! time a project opens, each task still waiting lands through the new
//! engine: every file its branch changed is merged three ways, from the
//! commit the branch started from, with the project as it is now, and what
//! does not merge goes to the conflict resolver like any landing. Its
//! worktree is removed; its branch is the user's, so it is left alone. One
//! notice says so.

use std::sync::Arc;

use polywright_core::landing::Landing;
use polywright_core::task::{TaskDisposition, TaskRecord};
use polywright_core::worker::{Event, NoticeLevel, with_details};
use polywright_landing::merge::{self, Outcome};

use crate::service::Service;

/// What the user is told once round 4's waiting tasks have been brought in.
pub(crate) fn migrated_notice(count: usize) -> String {
    let tasks = match count {
        1 => "1 task that was waiting in Changes has".to_string(),
        count => format!("{count} tasks that were waiting in Changes have"),
    };
    format!(
        "Task changes now land in your project on their own. {tasks} landed: see them, and undo \
         them, in History. PolyWright removed their worktrees and left their git branches as \
         they were."
    )
}

/// Why one of round 4's tasks could not be brought in.
pub(crate) fn not_migrated(title: &str) -> String {
    format!("PolyWright couldn't bring in “{title}”, which was waiting in Changes.")
}

impl Service {
    /// Bring in every round 4 task whose changes still wait on its branch,
    /// then say so once.
    pub(crate) fn migrate(self: &Arc<Self>) {
        let waiting: Vec<TaskRecord> = self
            .store
            .load_tasks()
            .unwrap_or_default()
            .into_iter()
            .filter(|record| {
                record.branch.is_some()
                    && record.status.is_terminal()
                    && record.disposition == TaskDisposition::Pending
            })
            .collect();
        let brought = waiting
            .into_iter()
            .filter(|record| self.migrate_task(&mut record.clone()))
            .count();
        if brought > 0 {
            self.emit(Event::Notice {
                level: NoticeLevel::Info,
                text: migrated_notice(brought),
            });
        }
    }

    /// Land `record`'s branch through a workspace of its own; whether it
    /// could be brought in.
    fn migrate_task(self: &Arc<Self>, record: &mut TaskRecord) -> bool {
        let branch = record.branch.clone().unwrap_or_default();
        let base = record.base.clone().unwrap_or_else(|| "HEAD".to_string());
        let read = self
            .vcs
            .changed_files(record.base.as_deref(), &branch)
            .map_err(|error| error.to_string())
            .and_then(|files| {
                self.lander
                    .open(&record.id)
                    .map(|workspace| (files, workspace))
                    .map_err(|error| error.to_string())
            });
        let (files, workspace) = match read {
            Ok(read) => read,
            Err(error) => {
                self.warn(with_details(&not_migrated(&record.title), &error));
                return false;
            }
        };
        let mut landing = Landing::default();
        for file in files {
            let path = file.path;
            let versions = self
                .vcs
                .show(&base, &path)
                .and_then(|before| self.vcs.show(&branch, &path).map(|after| (before, after)));
            let (before, after) = match versions {
                Ok(versions) => versions,
                Err(error) => {
                    self.warn(with_details(
                        &not_migrated(&record.title),
                        &error.to_string(),
                    ));
                    continue;
                }
            };
            // The task's version goes in its workspace, so a file that lands
            // again later lands the task's change.
            let theirs = workspace.dir.join(&path);
            let _ = match &after {
                Some(bytes) => theirs
                    .parent()
                    .map_or(Ok(()), std::fs::create_dir_all)
                    .and_then(|()| std::fs::write(&theirs, bytes)),
                None => std::fs::remove_file(&theirs),
            };
            let ours = self.project_file(&path);
            let contents =
                match merge::reconcile(before.as_deref(), ours.as_deref(), after.as_deref()) {
                    Outcome::Unchanged => continue,
                    Outcome::Take(contents) => contents,
                    Outcome::Merged(contents) => Some(contents),
                    Outcome::Conflict { marked, binary } => {
                        landing.conflicts.push(merge::conflict(
                            &path,
                            before.as_deref(),
                            ours.as_deref(),
                            after.as_deref(),
                            marked,
                            binary,
                        ));
                        continue;
                    }
                };
            match self.lander.resolve(&workspace, &path, contents.as_deref()) {
                Ok(_) => landing.merged.push(path),
                Err(error) => {
                    self.warn(with_details(
                        &not_migrated(&record.title),
                        &error.to_string(),
                    ));
                }
            }
        }
        if let Err(error) = self.vcs.remove_worktree(&record.workdir) {
            tracing::warn!(%error, "a round 4 task's worktree could not be removed");
        }
        record.workdir = workspace.dir.clone();
        self.landed(record, &workspace, landing);
        true
    }
}
