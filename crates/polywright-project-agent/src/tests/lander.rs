//! A landing engine for the tests: each workspace is a folder holding a copy
//! of the project's files, its changes are what differs from that copy, and
//! landing copies them into the project.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use polywright_core::TaskId;
use polywright_core::landing::{
    Conflict, FileChange, LandError, LandRecord, Lander, Landing, Workspace,
};

use super::support::Failures;
use crate::pipeline::changed_path;

/// The files under a folder, by `/`-separated path relative to it.
type Files = BTreeMap<String, Vec<u8>>;

/// A [`Lander`] on the file system, recording its calls.
pub(crate) struct FakeLander {
    project: PathBuf,
    home: tempfile::TempDir,
    /// Each workspace's files as it started, by task.
    bases: Mutex<BTreeMap<TaskId, Files>>,
    calls: Mutex<Vec<String>>,
    /// The operations that fail: `open`, `close`, `changes`, `land`,
    /// `revert`, `resolve`, `undo`, `history`.
    pub(crate) fail: Failures,
    /// The paths that do not merge when they land.
    pub(crate) conflicts: Mutex<BTreeSet<String>>,
}

impl FakeLander {
    /// Workspaces of the project at `project`.
    pub(crate) fn new(project: &Path) -> Self {
        Self {
            project: project.to_path_buf(),
            home: tempfile::tempdir().expect("a temporary folder"),
            bases: Mutex::new(BTreeMap::new()),
            calls: Mutex::new(Vec::new()),
            fail: Failures::default(),
            conflicts: Mutex::new(BTreeSet::new()),
        }
    }

    /// Every call so far.
    pub(crate) fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }

    /// Record `call`, then fail if `op` is set to.
    fn call(&self, call: String, op: &'static str) -> Result<(), LandError> {
        self.calls.lock().unwrap().push(call);
        match self.fail.has(op) {
            true => Err(LandError::Io {
                action: op.to_string(),
                path: "workspace".to_string(),
                message: "a test failure".to_string(),
            }),
            false => Ok(()),
        }
    }

    /// Where `task`'s workspace is.
    fn dir(&self, task: &TaskId) -> PathBuf {
        self.home.path().join(&task.0)
    }

    /// The files `workspace` started with.
    fn base(&self, workspace: &Workspace) -> Files {
        let bases = self.bases.lock().unwrap();
        bases.get(&workspace.task).cloned().unwrap_or_default()
    }
}

/// Every file under `root`, but PolyWright's task worktrees.
fn files_under(root: &Path) -> Files {
    let mut files = Files::new();
    let mut folders = vec![root.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
            let path = entry.path();
            let relative = path.strip_prefix(root).unwrap().to_string_lossy();
            let relative = relative.replace('\\', "/");
            if relative.starts_with(".polywright/worktrees") {
                continue;
            }
            match path.is_dir() {
                true => folders.push(path),
                false => {
                    files.insert(relative, std::fs::read(&path).unwrap());
                }
            }
        }
    }
    files
}

/// Write `bytes` to `path`, making its folder.
fn put(path: &Path, bytes: &[u8]) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, bytes).unwrap();
}

impl Lander for FakeLander {
    fn open(&self, task: &TaskId) -> Result<Workspace, LandError> {
        self.call(format!("open {}", task.0), "open")?;
        let dir = self.dir(task);
        let files = files_under(&self.project);
        std::fs::create_dir_all(&dir).unwrap();
        for (path, bytes) in &files {
            put(&dir.join(path), bytes);
        }
        self.bases.lock().unwrap().insert(task.clone(), files);
        Ok(Workspace {
            task: task.clone(),
            dir,
        })
    }

    fn find(&self, task: &TaskId) -> Option<Workspace> {
        let known = self.bases.lock().unwrap().contains_key(task);
        known.then(|| Workspace {
            task: task.clone(),
            dir: self.dir(task),
        })
    }

    fn changes(&self, workspace: &Workspace) -> Result<Vec<FileChange>, LandError> {
        self.call("changes".to_string(), "changes")?;
        let base = self.base(workspace);
        let now = files_under(&workspace.dir);
        let mut changes: Vec<FileChange> = now
            .iter()
            .filter_map(|(path, bytes)| match base.get(path) {
                None => Some(FileChange::Added(path.clone())),
                Some(was) if was != bytes => Some(FileChange::Modified(path.clone())),
                Some(_) => None,
            })
            .collect();
        let gone = base.keys().filter(|path| !now.contains_key(*path));
        changes.extend(gone.map(|path| FileChange::Deleted(path.clone())));
        changes.sort_by(|a, b| changed_path(a).cmp(changed_path(b)));
        Ok(changes)
    }

    fn revert(&self, workspace: &Workspace, paths: &[String]) -> Result<(), LandError> {
        self.call(format!("revert {}", paths.join(" ")), "revert")?;
        let base = self.base(workspace);
        for path in paths {
            let at = workspace.dir.join(path);
            match base.get(path) {
                Some(bytes) => put(&at, bytes),
                None => {
                    let _ = std::fs::remove_file(at);
                }
            }
        }
        Ok(())
    }

    fn land(&self, workspace: &Workspace, paths: Option<&[String]>) -> Result<Landing, LandError> {
        let named = paths.map_or("everything".to_string(), |paths| paths.join(" "));
        self.call(format!("land {named}"), "land")?;
        let conflicts = self.conflicts.lock().unwrap().clone();
        let mut landing = Landing::default();
        for change in self.changes(workspace)? {
            let path = changed_path(&change).to_string();
            if paths.is_some_and(|paths| !paths.contains(&path)) {
                continue;
            }
            if conflicts.contains(&path) {
                landing.conflicts.push(Conflict {
                    path,
                    base: None,
                    ours: None,
                    theirs: None,
                    marked: None,
                    binary: false,
                });
                continue;
            }
            match change {
                FileChange::Deleted(_) => {
                    let _ = std::fs::remove_file(self.project.join(&path));
                }
                FileChange::Added(_) | FileChange::Modified(_) => {
                    let bytes = std::fs::read(workspace.dir.join(&path)).unwrap();
                    put(&self.project.join(&path), &bytes);
                }
            }
            landing.landed.push(path);
        }
        Ok(landing)
    }

    fn resolve(
        &self,
        workspace: &Workspace,
        path: &str,
        contents: Option<&[u8]>,
    ) -> Result<Landing, LandError> {
        let size = contents.map_or(0, <[u8]>::len);
        self.call(format!("resolve {path} ({size} bytes)"), "resolve")?;
        let _ = workspace;
        Ok(Landing::default())
    }

    fn undo(&self, task: &TaskId) -> Result<Landing, LandError> {
        self.call(format!("undo {}", task.0), "undo")?;
        Ok(Landing::default())
    }

    fn close(&self, workspace: &Workspace) -> Result<(), LandError> {
        self.call(format!("close {}", workspace.task.0), "close")?;
        self.bases.lock().unwrap().remove(&workspace.task);
        let _ = std::fs::remove_dir_all(&workspace.dir);
        Ok(())
    }

    fn history(&self) -> Result<Vec<LandRecord>, LandError> {
        self.call("history".to_string(), "history")?;
        Ok(Vec::new())
    }
}

#[test]
fn the_fake_lands_what_a_workspace_changed() {
    let project = tempfile::tempdir().unwrap();
    put(&project.path().join("docs/old.md"), b"old");
    put(&project.path().join("keep.txt"), b"keep");
    put(&project.path().join("same.txt"), b"same");
    put(
        &project.path().join(".polywright/worktrees/t/x"),
        b"not copied",
    );
    let lander = FakeLander::new(project.path());
    let task = TaskId("t1".to_string());
    assert_eq!(lander.find(&task), None);
    let workspace = lander.open(&task).unwrap();
    assert_eq!(lander.find(&task), Some(workspace.clone()));
    assert!(!workspace.dir.join(".polywright/worktrees").exists());
    put(&workspace.dir.join("docs/new.md"), b"new");
    put(&workspace.dir.join("keep.txt"), b"changed");
    std::fs::remove_file(workspace.dir.join("docs/old.md")).unwrap();
    assert_eq!(
        lander.changes(&workspace).unwrap(),
        [
            FileChange::Added("docs/new.md".to_string()),
            FileChange::Deleted("docs/old.md".to_string()),
            FileChange::Modified("keep.txt".to_string()),
        ]
    );
    lander
        .conflicts
        .lock()
        .unwrap()
        .insert("keep.txt".to_string());
    let some = ["docs/new.md".to_string(), "keep.txt".to_string()];
    let landing = lander.land(&workspace, Some(&some)).unwrap();
    assert_eq!(landing.landed, ["docs/new.md"]);
    assert_eq!(landing.conflicts[0].path, "keep.txt");
    assert!(project.path().join("docs/new.md").exists());
    assert!(project.path().join("docs/old.md").exists());
    let rest = lander.land(&workspace, None).unwrap();
    assert_eq!(rest.landed, ["docs/new.md", "docs/old.md"]);
    assert!(!project.path().join("docs/old.md").exists());
    lander
        .revert(
            &workspace,
            &["keep.txt".to_string(), "docs/new.md".to_string()],
        )
        .unwrap();
    assert_eq!(
        std::fs::read(workspace.dir.join("keep.txt")).unwrap(),
        b"keep"
    );
    assert!(!workspace.dir.join("docs/new.md").exists());
    assert_eq!(
        lander.resolve(&workspace, "keep.txt", Some(b"x")),
        Ok(Landing::default())
    );
    assert_eq!(lander.undo(&task), Ok(Landing::default()));
    assert_eq!(lander.history(), Ok(Vec::new()));
    lander.close(&workspace).unwrap();
    assert_eq!(lander.find(&task), None);
    assert!(lander.calls().contains(&"close t1".to_string()));
    for op in [
        "open", "close", "changes", "land", "revert", "resolve", "undo", "history",
    ] {
        lander.fail.set(op);
    }
    assert!(lander.open(&task).is_err());
    assert!(lander.changes(&workspace).is_err());
    assert!(lander.land(&workspace, None).is_err());
    assert!(lander.revert(&workspace, &[]).is_err());
    assert!(lander.resolve(&workspace, "a", None).is_err());
    assert!(lander.undo(&task).is_err());
    assert!(lander.close(&workspace).is_err());
    assert!(lander.history().is_err());
    // A landing whose changes cannot be read fails too.
    lander.fail.clear("land");
    assert!(lander.land(&workspace, None).is_err());
}
