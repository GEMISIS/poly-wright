//! The lander: workspaces on disk, landing, undo and history.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use polywright_core::TaskId;
use polywright_core::landing::{FileChange, LandError, LandRecord, Lander, Landing, Workspace};

use crate::bound::{CHUNK, Needles, SCAN_CAP, bound};
use crate::history::{self, Entry, Record, changed_path};
use crate::layout::{BASE, WORK};
use crate::merge::{self, Outcome};
use crate::tree::{self, io};

/// The [`Lander`] for one project, keeping its workspaces and history in
/// that project's landing folder.
pub struct FsLander {
    /// The project root.
    project: PathBuf,
    /// The project's landing folder ([`crate::project_dir`]).
    dir: PathBuf,
    /// Held while landing, resolving or undoing, so two tasks never write
    /// the project's files at once.
    lock: Mutex<()>,
}

/// A workspace's work folder, where the task works, and its base folder,
/// the pristine copy it started from.
type Folders = (PathBuf, PathBuf);

/// One file's three versions, as landing reads them.
struct Versions {
    /// As the workspace started with it.
    base: Option<Vec<u8>>,
    /// In the project now.
    ours: Option<Vec<u8>>,
    /// As the task left it.
    theirs: Option<Vec<u8>>,
}

impl FsLander {
    /// The lander for the project at `project`, keeping everything in
    /// `dir`. Nothing is read or written until it is used.
    pub fn new(project: &Path, dir: &Path) -> Self {
        Self {
            project: project.to_path_buf(),
            dir: dir.to_path_buf(),
            lock: Mutex::new(()),
        }
    }

    /// Hold the lock that keeps two landings apart.
    fn hold(&self) -> MutexGuard<'_, ()> {
        self.lock.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// `task`'s work and base folders; [`LandError::Refused`] for an id that
    /// is not one plain folder name.
    fn folders(&self, task: &TaskId) -> Result<Folders, LandError> {
        let id = task.0.as_str();
        let plain = !id.is_empty() && id != "." && id != ".." && !id.contains(['/', '\\', ':']);
        match plain {
            true => Ok((self.dir.join(WORK).join(id), self.dir.join(BASE).join(id))),
            false => Err(LandError::Refused(id.to_string())),
        }
    }

    /// `workspace`'s folders, when both are there.
    fn require(&self, workspace: &Workspace) -> Result<Folders, LandError> {
        self.folders(&workspace.task).and_then(|(work, base)| {
            match work.is_dir() && base.is_dir() {
                true => Ok((work, base)),
                false => Err(missing("workspace", &workspace.task)),
            }
        })
    }

    /// `task`'s record, when it has one that has not been undone.
    fn landed(&self, task: &TaskId) -> Result<Record, LandError> {
        self.folders(task)
            .and_then(|_| history::load(&self.dir, task))
            .and_then(|record| {
                record
                    .filter(|record| !record.undone)
                    .ok_or_else(|| missing("landing", task))
            })
    }

    /// Copy the project into the folders of a new workspace.
    fn copy_project(&self, (work, base): &Folders) -> Result<(), LandError> {
        tree::project_files(&self.project).and_then(|files| {
            std::fs::create_dir_all(work)
                .and_then(|()| std::fs::create_dir_all(base))
                .map_err(|error| io("copy", &work.display().to_string(), error))
                .and_then(|()| {
                    files.iter().try_for_each(|path| {
                        tree::copy(&self.project.join(path), &base.join(path), path)
                            .and_then(|()| tree::copy(&base.join(path), &work.join(path), path))
                    })
                })
        })
    }

    /// `path`'s three versions: the workspace's base and work copies, and
    /// the project's.
    fn versions(&self, (work, base): &Folders, path: &str) -> Result<Versions, LandError> {
        tree::read(&base.join(path), path).and_then(|base| {
            tree::read(&work.join(path), path).and_then(|theirs| {
                tree::read(&self.project.join(path), path).map(|ours| Versions {
                    base,
                    ours,
                    theirs,
                })
            })
        })
    }

    /// Write `bytes` to the project's `path` (or remove it), with the
    /// permissions of `like` when that file is there, and note the change
    /// from `before` in `record`.
    fn put(
        &self,
        record: &mut Record,
        path: &str,
        before: Option<&[u8]>,
        bytes: Option<&[u8]>,
        like: &Path,
    ) -> Result<(), LandError> {
        let file = self.project.join(path);
        tree::put(&self.project, &file, bytes, tree::permissions(like), path)
            .and_then(|()| history::keep_some(&self.dir, before))
            .and_then(|before| history::keep_some(&self.dir, bytes).map(|after| (before, after)))
            .and_then(|(before, after)| {
                record.note(path, before, after);
                history::save(&self.dir, record)
            })
    }

    /// Land `path` from the workspace in `folders`, adding what happened to
    /// `landing`.
    fn land_one(
        &self,
        folders: &Folders,
        path: &str,
        record: &mut Record,
        landing: &mut Landing,
    ) -> Result<(), LandError> {
        let Versions { base, ours, theirs } = tree::check(path)
            .and_then(|()| tree::plain(&self.project, path))
            .and_then(|()| tree::plain(&folders.0, path))
            .and_then(|()| self.versions(folders, path))?;
        let written =
            match merge::reconcile_at(path, base.as_deref(), ours.as_deref(), theirs.as_deref()) {
                Outcome::Unchanged => {
                    landing.merged.push(path.to_string());
                    Ok(())
                }
                Outcome::Take(bytes) => {
                    landing.landed.push(path.to_string());
                    let like = folders.0.join(path);
                    self.put(record, path, ours.as_deref(), bytes.as_deref(), &like)
                }
                Outcome::Merged(bytes) => {
                    landing.merged.push(path.to_string());
                    let like = self.project.join(path);
                    self.put(record, path, ours.as_deref(), Some(&bytes), &like)
                }
                Outcome::Conflict { marked, binary } => {
                    let conflict = merge::conflict(
                        path,
                        base.as_deref(),
                        ours.as_deref(),
                        theirs.as_deref(),
                        marked,
                        binary,
                    );
                    landing.conflicts.push(conflict);
                    return Ok(());
                }
            };
        written.and_then(|()| settle(folders, path))
    }

    /// Undo the landing of `entry`'s file, adding what happened to
    /// `landing`.
    fn undo_one(&self, entry: &Entry, landing: &mut Landing) -> Result<(), LandError> {
        let path = entry.path.as_str();
        let file = self.project.join(path);
        let after = history::fetch(&self.dir, entry.after.as_deref())?;
        let before = history::fetch(&self.dir, entry.before.as_deref())?;
        let ours = tree::check(path)
            .and_then(|()| tree::plain(&self.project, path))
            .and_then(|()| tree::read(&file, path))?;
        let mode = tree::permissions(&file);
        match merge::reconcile_at(path, after.as_deref(), ours.as_deref(), before.as_deref()) {
            Outcome::Unchanged => {
                landing.landed.push(path.to_string());
                Ok(())
            }
            Outcome::Take(bytes) => {
                landing.landed.push(path.to_string());
                tree::put(&self.project, &file, bytes.as_deref(), mode, path)
            }
            Outcome::Merged(bytes) => {
                landing.merged.push(path.to_string());
                tree::put(&self.project, &file, Some(&bytes), mode, path)
            }
            Outcome::Conflict { marked, binary } => {
                landing.conflicts.push(merge::conflict(
                    path,
                    after.as_deref(),
                    ours.as_deref(),
                    before.as_deref(),
                    marked,
                    binary,
                ));
                Ok(())
            }
        }
    }

    /// The diff of what `record` landed, file by file.
    fn landed_diff(&self, record: &Record) -> Result<String, LandError> {
        let mut entries: Vec<&Entry> = record.files.iter().collect();
        entries.sort_by(|a, b| a.path.cmp(&b.path));
        entries.iter().try_fold(String::new(), |mut diff, entry| {
            history::fetch(&self.dir, entry.before.as_deref()).and_then(|before| {
                history::fetch(&self.dir, entry.after.as_deref()).map(|after| {
                    let (before, after) = (before.as_deref(), after.as_deref());
                    diff.push_str(&merge::unified(&entry.path, before, after));
                    diff
                })
            })
        })
    }

    /// The diff of what `task`'s open workspace changed, file by file.
    fn workspace_diff(&self, task: &TaskId) -> Result<String, LandError> {
        let workspace = Workspace {
            task: task.clone(),
            dir: PathBuf::new(),
        };
        let (work, base) = self
            .require(&workspace)
            .map_err(|_| missing("landing", task))?;
        self.changes(&workspace).and_then(|changes| {
            changes
                .iter()
                .map(changed_path)
                .try_fold(String::new(), |mut diff, path| {
                    tree::read(&base.join(path), path).and_then(|before| {
                        tree::read(&work.join(path), path).map(|after| {
                            let (before, after) = (before.as_deref(), after.as_deref());
                            diff.push_str(&merge::unified(path, before, after));
                            diff
                        })
                    })
                })
        })
    }
}

impl Lander for FsLander {
    fn open(&self, task: &TaskId) -> Result<Workspace, LandError> {
        let folders = self.folders(task)?;
        tree::private_dir(&self.dir)
            .and_then(|()| tree::remove_tree(&folders.0))
            .and_then(|()| tree::remove_tree(&folders.1))
            .and_then(|()| {
                self.copy_project(&folders).inspect_err(|_| {
                    let _ = tree::remove_tree(&folders.0);
                    let _ = tree::remove_tree(&folders.1);
                })
            })
            .map(|()| Workspace {
                task: task.clone(),
                dir: folders.0.clone(),
            })
    }

    fn find(&self, task: &TaskId) -> Option<Workspace> {
        let (work, base) = self.folders(task).ok()?;
        (work.is_dir() && base.is_dir()).then(|| Workspace {
            task: task.clone(),
            dir: work,
        })
    }

    fn changes(&self, workspace: &Workspace) -> Result<Vec<FileChange>, LandError> {
        self.require(workspace).and_then(|(work, base)| {
            tree::plain_files(&base).and_then(|started| {
                tree::project_files(&work).map(|now| {
                    started
                        .union(&now)
                        .filter_map(|path| {
                            let was = started.contains(path);
                            let is = now.contains(path) || work.join(path).is_file();
                            match (was, is) {
                                (true, true) => differ(&base.join(path), &work.join(path))
                                    .then(|| FileChange::Modified(path.clone())),
                                (true, false) => Some(FileChange::Deleted(path.clone())),
                                (false, _) => Some(FileChange::Added(path.clone())),
                            }
                        })
                        .collect()
                })
            })
        })
    }

    fn revert(&self, workspace: &Workspace, paths: &[String]) -> Result<(), LandError> {
        tree::check_all(paths)?;
        let (work, base) = self.require(workspace)?;
        paths.iter().try_for_each(|path| {
            let started = base.join(path);
            match started.is_file() {
                true => tree::copy(&started, &work.join(path), path),
                false => tree::remove(&work.join(path), path),
            }
        })
    }

    fn land(&self, workspace: &Workspace, paths: Option<&[String]>) -> Result<Landing, LandError> {
        let _held = self.hold();
        tree::check_all(paths.unwrap_or_default())?;
        let task = &workspace.task;
        let folders = self.require(workspace)?;
        let changes = tree::private_dir(&self.dir).and_then(|()| self.changes(workspace))?;
        let mut record = history::load(&self.dir, task)?.unwrap_or_else(|| Record::new(task));
        let wanted: Vec<&str> = changes
            .iter()
            .map(changed_path)
            .filter(|path| paths.is_none_or(|paths| paths.iter().any(|wanted| wanted == path)))
            .collect();
        // Tool state the task generated in its copy, holding the copy's own
        // path, works nowhere else: it stays behind.
        let needles = Needles::of(&[&workspace.dir, &folders.0]);
        let left_out = bound(&folders.0, &wanted, &needles, CHUNK, SCAN_CAP);
        let mut landing = Landing {
            left_out: left_out.iter().cloned().collect(),
            ..Landing::default()
        };
        wanted
            .into_iter()
            .filter(|path| !left_out.contains(*path))
            .try_for_each(|path| self.land_one(&folders, path, &mut record, &mut landing))
            .map(|()| landing)
    }

    fn resolve(
        &self,
        workspace: &Workspace,
        path: &str,
        contents: Option<&[u8]>,
    ) -> Result<Landing, LandError> {
        let _held = self.hold();
        let task = &workspace.task;
        let folders = self.folders(task)?;
        let file = self.project.join(path);
        let ours = tree::check(path)
            .and_then(|()| tree::plain(&self.project, path))
            .and_then(|()| tree::private_dir(&self.dir))
            .and_then(|()| tree::read(&file, path))?;
        let like = match ours.is_some() {
            true => file.clone(),
            false => folders.0.join(path),
        };
        let mut record = history::load(&self.dir, task)?.unwrap_or_else(|| Record::new(task));
        let written = match record.undone {
            true => tree::put(
                &self.project,
                &file,
                contents,
                tree::permissions(&like),
                path,
            ),
            false => self.put(&mut record, path, ours.as_deref(), contents, &like),
        };
        written
            .and_then(|()| match folders.0.is_dir() && folders.1.is_dir() {
                true => settle(&folders, path),
                false => Ok(()),
            })
            .map(|()| Landing {
                merged: vec![path.to_string()],
                ..Landing::default()
            })
    }

    fn undo(&self, task: &TaskId) -> Result<Landing, LandError> {
        let _held = self.hold();
        let mut record = self.landed(task)?;
        let mut landing = Landing::default();
        record
            .files
            .iter()
            .try_for_each(|entry| self.undo_one(entry, &mut landing))
            .and_then(|()| {
                record.undone = true;
                history::save(&self.dir, &record)
            })
            .map(|()| landing)
    }

    fn close(&self, workspace: &Workspace) -> Result<(), LandError> {
        self.folders(&workspace.task).and_then(|(work, base)| {
            tree::remove_tree(&work).and_then(|()| tree::remove_tree(&base))
        })
    }

    fn history(&self) -> Result<Vec<LandRecord>, LandError> {
        history::all(&self.dir).map(|records| records.iter().map(Record::summary).collect())
    }

    fn diff(&self, task: &TaskId) -> Result<String, LandError> {
        self.folders(task)
            .and_then(|_| history::load(&self.dir, task))
            .and_then(|record| match record {
                Some(record) => self.landed_diff(&record),
                None => self.workspace_diff(task),
            })
    }
}

/// [`LandError::Missing`] for `what` of `task`.
fn missing(what: &str, task: &TaskId) -> LandError {
    LandError::Missing {
        what: what.to_string(),
        task: task.0.clone(),
    }
}

/// Make the workspace's base copy of `path` what the workspace holds now,
/// so a later landing leaves it be.
fn settle((work, base): &Folders, path: &str) -> Result<(), LandError> {
    match work.join(path).is_file() {
        true => tree::copy(&work.join(path), &base.join(path), path),
        false => tree::remove(&base.join(path), path),
    }
}

/// Whether the files at `a` and `b` differ. One that cannot be read counts
/// as differing, so landing reads it again and says why it cannot.
fn differ(a: &Path, b: &Path) -> bool {
    let size = |file: &Path| std::fs::metadata(file).map(|meta| meta.len()).ok();
    size(a) != size(b) || std::fs::read(a).ok() != std::fs::read(b).ok()
}

#[cfg(test)]
mod tests;
