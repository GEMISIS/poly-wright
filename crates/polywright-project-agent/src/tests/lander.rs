//! The real landing engine ([`polywright_landing::FsLander`]) for the tests,
//! with its workspaces in a temporary folder beside the project, recording
//! its calls and failing the operations a test names.

use std::path::Path;
use std::sync::Mutex;

use polywright_core::TaskId;
use polywright_core::landing::{FileChange, LandError, LandRecord, Lander, Landing, Workspace};

use super::support::Failures;

/// The real [`Lander`] on the file system, recording its calls.
pub(crate) struct FsLander {
    /// The real lander.
    inner: polywright_landing::FsLander,
    /// Its landing folder, removed with it.
    _home: tempfile::TempDir,
    calls: Mutex<Vec<String>>,
    /// The operations that fail: `open`, `close`, `changes`, `land`,
    /// `revert`, `resolve`, `undo`, `history`.
    pub(crate) fail: Failures,
}

impl FsLander {
    /// Workspaces of the project at `project`.
    pub(crate) fn new(project: &Path) -> Self {
        let home = tempfile::tempdir().expect("a temporary folder");
        Self {
            inner: polywright_landing::FsLander::new(project, home.path()),
            _home: home,
            calls: Mutex::new(Vec::new()),
            fail: Failures::default(),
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
}

impl Lander for FsLander {
    fn open(&self, task: &TaskId) -> Result<Workspace, LandError> {
        self.call(format!("open {}", task.0), "open")
            .and_then(|()| self.inner.open(task))
    }

    fn find(&self, task: &TaskId) -> Option<Workspace> {
        self.inner.find(task)
    }

    fn changes(&self, workspace: &Workspace) -> Result<Vec<FileChange>, LandError> {
        self.call("changes".to_string(), "changes")
            .and_then(|()| self.inner.changes(workspace))
    }

    fn revert(&self, workspace: &Workspace, paths: &[String]) -> Result<(), LandError> {
        self.call(format!("revert {}", paths.join(" ")), "revert")
            .and_then(|()| self.inner.revert(workspace, paths))
    }

    fn land(&self, workspace: &Workspace, paths: Option<&[String]>) -> Result<Landing, LandError> {
        let named = paths.map_or("everything".to_string(), |paths| paths.join(" "));
        self.call(format!("land {named}"), "land")
            .and_then(|()| self.inner.land(workspace, paths))
    }

    fn resolve(
        &self,
        workspace: &Workspace,
        path: &str,
        contents: Option<&[u8]>,
    ) -> Result<Landing, LandError> {
        let size = contents.map_or(0, <[u8]>::len);
        self.call(format!("resolve {path} ({size} bytes)"), "resolve")
            .and_then(|()| self.inner.resolve(workspace, path, contents))
    }

    fn undo(&self, task: &TaskId) -> Result<Landing, LandError> {
        self.call(format!("undo {}", task.0), "undo")
            .and_then(|()| self.inner.undo(task))
    }

    fn close(&self, workspace: &Workspace) -> Result<(), LandError> {
        self.call(format!("close {}", workspace.task.0), "close")
            .and_then(|()| self.inner.close(workspace))
    }

    fn history(&self) -> Result<Vec<LandRecord>, LandError> {
        self.call("history".to_string(), "history")
            .and_then(|()| self.inner.history())
    }

    fn diff(&self, task: &TaskId) -> Result<String, LandError> {
        self.inner.diff(task)
    }
}

#[test]
fn the_real_lander_lands_and_records_its_calls_and_fails_when_told() {
    let project = tempfile::tempdir().unwrap();
    let put = |path: &Path, bytes: &str| {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    };
    put(&project.path().join("docs/old.md"), "old\n");
    put(&project.path().join("keep.txt"), "keep\n");
    let lander = FsLander::new(project.path());
    let task = TaskId("t1".to_string());
    assert_eq!(lander.find(&task), None);
    let workspace = lander.open(&task).unwrap();
    assert_eq!(lander.find(&task), Some(workspace.clone()));
    put(&workspace.dir.join("docs/new.md"), "new\n");
    put(&workspace.dir.join("keep.txt"), "changed\n");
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
        .revert(&workspace, &["keep.txt".to_string()])
        .unwrap();
    let some = ["docs/new.md".to_string()];
    assert_eq!(
        lander.land(&workspace, Some(&some)).unwrap().landed,
        ["docs/new.md"]
    );
    assert_eq!(
        lander.land(&workspace, None).unwrap().landed,
        ["docs/old.md"]
    );
    assert!(project.path().join("docs/new.md").exists());
    assert!(!project.path().join("docs/old.md").exists());
    assert!(lander.diff(&task).unwrap().contains("docs/new.md"));
    assert_eq!(lander.history().unwrap()[0].task, task);
    assert!(lander.resolve(&workspace, "keep.txt", Some(b"x")).is_ok());
    assert!(lander.undo(&task).is_ok());
    lander.close(&workspace).unwrap();
    assert_eq!(lander.find(&task), None);
    assert_eq!(
        lander.calls(),
        [
            "open t1",
            "changes",
            "revert keep.txt",
            "land docs/new.md",
            "land everything",
            "history",
            "resolve keep.txt (1 bytes)",
            "undo t1",
            "close t1",
        ]
    );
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
}
