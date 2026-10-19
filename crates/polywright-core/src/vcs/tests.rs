//! Real git in temporary folders. Every command gets its environment from the
//! command itself, never the test process: no system or user configuration
//! (`GIT_CONFIG_NOSYSTEM`, `GIT_CONFIG_GLOBAL`), no discovery of a repository
//! above the folder (`GIT_CEILING_DIRECTORIES`), and a fixed identity unless a
//! test is about the identity.

use std::process::ExitStatus;

use super::*;
use polywright_testkit::TempProject;

const AUTHOR: &str = "Test Author <author@example.com>";

/// A project folder with its own (empty) global git configuration beside it.
struct Fixture {
    temp: TempProject,
}

impl Fixture {
    fn new() -> Self {
        let temp = TempProject::named("project");
        std::fs::write(temp.path().parent().unwrap().join("gitconfig"), "").unwrap();
        Self { temp }
    }

    fn root(&self) -> &Path {
        self.temp.path()
    }

    fn isolated(&self, vcs: GitVcs) -> GitVcs {
        let outside = self.root().parent().unwrap();
        vcs.with_env("GIT_CONFIG_NOSYSTEM", OsStr::new("1"))
            .with_env("GIT_CONFIG_GLOBAL", outside.join("gitconfig").as_os_str())
            .with_env("GIT_CEILING_DIRECTORIES", outside.as_os_str())
    }

    /// git with no identity anywhere: commits fall back to PolyWright's.
    fn anonymous(&self) -> GitVcs {
        self.isolated(GitVcs::new(self.root()))
    }

    /// git with a test identity from the environment.
    fn vcs(&self) -> GitVcs {
        self.with_identity(self.anonymous())
    }

    fn with_identity(&self, vcs: GitVcs) -> GitVcs {
        vcs.with_env("GIT_AUTHOR_NAME", OsStr::new("Test Author"))
            .with_env("GIT_AUTHOR_EMAIL", OsStr::new("author@example.com"))
            .with_env("GIT_COMMITTER_NAME", OsStr::new("Test Author"))
            .with_env("GIT_COMMITTER_EMAIL", OsStr::new("author@example.com"))
    }

    /// Run git in `dir` the way the fixture's [`GitVcs`] does, and return its
    /// stdout, panicking if it fails.
    fn git(&self, dir: &Path, args: &[&str]) -> String {
        let vcs = self.vcs();
        let output = vcs.git(dir).args(args).output().unwrap();
        assert!(output.status.success(), "git {args:?}: {output:?}");
        String::from_utf8(output.stdout).unwrap()
    }

    /// Whether git succeeds in `dir`.
    fn git_succeeds(&self, dir: &Path, args: &[&str]) -> bool {
        self.vcs()
            .git(dir)
            .args(args)
            .output()
            .unwrap()
            .status
            .success()
    }

    fn write(&self, relative: &str, contents: &str) {
        write(&self.root().join(relative), contents);
    }

    fn read(&self, relative: &str) -> String {
        std::fs::read_to_string(self.root().join(relative)).unwrap()
    }

    /// A repository holding `a.txt`, `c.txt` and the state directory's
    /// ignore file (as [`crate::store::FsStateStore`] writes it, so task
    /// worktrees are not untracked files), committed by [`Vcs::init`].
    fn repo() -> Self {
        let fixture = Self::new();
        fixture.write("a.txt", "one\n");
        fixture.write("c.txt", "doomed\n");
        fixture.write(".polywright/.gitignore", crate::store::GITIGNORE);
        fixture.vcs().init().unwrap();
        fixture
    }

    fn worktree(&self, task: &TaskId) -> PathBuf {
        self.root()
            .join(".polywright")
            .join("worktrees")
            .join(&task.0)
    }

    /// A task branch whose one commit changes `a.txt` to `contents`.
    fn task_changing_a(&self, contents: &str) -> (String, PathBuf) {
        self.task_changing_a_with(&self.vcs(), contents)
    }

    /// [`Fixture::task_changing_a`], committed through `vcs`.
    fn task_changing_a_with(&self, vcs: &GitVcs, contents: &str) -> (String, PathBuf) {
        let task = TaskId::generate();
        let worktree = self.worktree(&task);
        let branch = vcs.create_task_worktree(&task, &worktree).unwrap();
        write(&worktree.join("a.txt"), contents);
        assert!(vcs.commit_task(&worktree, "polywright: change a").unwrap());
        (branch.name, worktree)
    }

    /// The commit HEAD points at.
    fn head(&self) -> String {
        self.git(self.root(), &["rev-parse", "HEAD"])
            .trim()
            .to_string()
    }

    /// A merge of the user's own that stopped on a conflict in `a.txt`.
    fn conflicted_merge(&self) {
        self.git(self.root(), &["checkout", "-q", "-b", "feature"]);
        self.write("a.txt", "feature\n");
        self.git(self.root(), &["commit", "-qam", "feature"]);
        self.git(self.root(), &["checkout", "-q", "-"]);
        self.write("a.txt", "main\n");
        self.git(self.root(), &["commit", "-qam", "main"]);
        assert!(!self.git_succeeds(self.root(), &["merge", "feature"]));
        assert!(self.merge_in_progress());
    }

    fn last_author(&self, dir: &Path) -> String {
        self.git(dir, &["log", "-1", "--format=%an <%ae>|%cn <%ce>"])
            .trim()
            .to_string()
    }

    fn merge_in_progress(&self) -> bool {
        self.git_succeeds(self.root(), &["rev-parse", "-q", "--verify", "MERGE_HEAD"])
    }

    fn status(&self) -> String {
        self.git(self.root(), &["status", "--porcelain"])
    }
}

fn write(path: &Path, contents: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, contents).unwrap();
}

fn changed(path: &str, change: FileChange) -> ChangedFile {
    ChangedFile {
        path: path.to_string(),
        change,
    }
}

fn command_of(err: &VcsError) -> &str {
    match err {
        VcsError::Failed { command, .. } => command,
        VcsError::NotARepository => "<not a repository>",
        VcsError::Unavailable(_) => "<unavailable>",
    }
}

#[test]
fn a_plain_folder_is_not_a_repository() {
    let fixture = Fixture::new();
    let vcs = fixture.vcs();
    let task = TaskId::generate();
    let worktree = fixture.worktree(&task);
    assert!(!vcs.is_repo());
    assert_eq!(vcs.enclosing_repo(), None);
    let errors = [
        vcs.create_task_worktree(&task, &worktree).unwrap_err(),
        vcs.changed_files(None, "polywright/x").unwrap_err(),
        vcs.diff(Some("HEAD"), "polywright/x").unwrap_err(),
        vcs.apply("polywright/x").unwrap_err(),
        vcs.discard("polywright/x", &worktree).unwrap_err(),
        vcs.remove_worktree(&worktree).unwrap_err(),
    ];
    for err in &errors {
        assert_eq!(command_of(err), "<not a repository>");
        assert_eq!(err.to_string(), "this project is not a git repository");
    }
    let err = vcs.commit_task(fixture.root(), "x").unwrap_err();
    assert_eq!(command_of(&err), "add");
}

#[test]
fn the_root_of_a_repository_is_a_repository() {
    let fixture = Fixture::repo();
    let vcs = fixture.vcs();
    assert!(vcs.is_repo());
    assert_eq!(vcs.enclosing_repo(), None, "it is its own repository");
}

#[test]
fn a_folder_nested_in_a_repository_is_not_one() {
    let fixture = Fixture::repo();
    let nested = fixture.root().join("site");
    std::fs::create_dir(&nested).unwrap();
    let vcs = fixture.isolated(GitVcs::new(&nested));
    assert!(!vcs.is_repo());
    let parent = vcs.enclosing_repo().unwrap();
    assert!(same_dir(&parent, fixture.root()), "{}", parent.display());

    // Nothing runs on, or merges into, the parent repository.
    let task = TaskId::generate();
    let err = vcs
        .create_task_worktree(&task, &nested.join("wt"))
        .unwrap_err();
    assert_eq!(command_of(&err), "<not a repository>");
    assert_eq!(
        command_of(&vcs.apply("polywright/x").unwrap_err()),
        "<not a repository>"
    );

    // Once the folder is its own repository, it no longer reports the parent.
    vcs.init().unwrap();
    assert!(vcs.is_repo());
    assert_eq!(vcs.enclosing_repo(), None);
}

#[test]
fn a_repository_with_no_commit_yet_has_no_base_for_a_task() {
    let fixture = Fixture::new();
    fixture.git(fixture.root(), &["init", "-q"]);
    let vcs = fixture.vcs();
    assert!(vcs.is_repo());
    let task = TaskId::generate();
    let err = vcs
        .create_task_worktree(&task, &fixture.worktree(&task))
        .unwrap_err();
    assert_eq!(command_of(&err), "rev-parse");
}

#[test]
fn directories_compare_by_their_canonical_form() {
    let fixture = Fixture::new();
    let root = fixture.root();
    std::fs::create_dir(root.join("sub")).unwrap();
    assert!(same_dir(root, &root.join("sub").join("..")));
    assert!(!same_dir(root, root.parent().unwrap()));
    // Paths that do not exist compare as they are written.
    let missing = root.join("missing");
    assert!(same_dir(&missing, &missing));
    assert!(!same_dir(&missing, &root.join("other")));
}

#[test]
fn the_git_directory_itself_is_not_a_work_tree() {
    let fixture = Fixture::repo();
    let inside = fixture.isolated(GitVcs::new(&fixture.root().join(".git")));
    assert!(!inside.is_repo());
}

#[test]
fn init_commits_what_is_there() {
    let fixture = Fixture::repo();
    let vcs = fixture.vcs();
    assert!(vcs.is_repo());
    assert_eq!(
        fixture.git(fixture.root(), &["log", "--format=%s"]).trim(),
        INITIAL_COMMIT_MESSAGE
    );
    assert_eq!(
        fixture.git(fixture.root(), &["ls-files"]),
        ".polywright/.gitignore\na.txt\nc.txt\n"
    );
    assert_eq!(fixture.status(), "");
    assert_eq!(
        fixture.last_author(fixture.root()),
        format!("{AUTHOR}|{AUTHOR}")
    );
}

#[test]
fn init_commits_an_empty_folder_too() {
    let fixture = Fixture::new();
    fixture.vcs().init().unwrap();
    assert!(fixture.git_succeeds(fixture.root(), &["rev-parse", "--verify", "HEAD"]));
}

#[test]
fn init_leaves_an_existing_repository_alone() {
    let fixture = Fixture::repo();
    fixture.write("b.txt", "uncommitted\n");
    fixture.vcs().init().unwrap();
    assert_eq!(
        fixture
            .git(fixture.root(), &["rev-list", "--count", "HEAD"])
            .trim(),
        "1"
    );
    assert_eq!(fixture.status(), "?? b.txt\n");
}

#[test]
fn without_an_identity_polywright_commits_as_itself() {
    let fixture = Fixture::new();
    fixture.write("a.txt", "one\n");
    let vcs = fixture.anonymous();
    vcs.init().unwrap();
    let polywright = format!("{FALLBACK_NAME} <{FALLBACK_EMAIL}>");
    assert_eq!(
        fixture.last_author(fixture.root()),
        format!("{polywright}|{polywright}")
    );
    assert!(
        !fixture
            .git(fixture.root(), &["config", "--list", "--local"])
            .contains("user."),
        "the fallback identity is never written to the repository"
    );
}

#[test]
fn a_configured_identity_is_used_as_it_is() {
    let fixture = Fixture::new();
    fixture.write("a.txt", "one\n");
    let vcs = fixture.anonymous();
    vcs.init().unwrap();
    fixture.git(fixture.root(), &["config", "user.name", "Repo Owner"]);
    fixture.git(
        fixture.root(),
        &["config", "user.email", "owner@example.com"],
    );

    let task = TaskId::generate();
    let worktree = fixture.worktree(&task);
    vcs.create_task_worktree(&task, &worktree).unwrap();
    write(&worktree.join("a.txt"), "two\n");
    assert!(vcs.commit_task(&worktree, "polywright: change a").unwrap());
    let owner = "Repo Owner <owner@example.com>";
    assert_eq!(fixture.last_author(&worktree), format!("{owner}|{owner}"));
}

#[test]
fn a_task_works_on_its_own_branch_and_is_applied_then_discarded() {
    let fixture = Fixture::repo();
    let vcs = fixture.vcs();
    let task = TaskId("task_1".to_string());
    let worktree = fixture.worktree(&task);

    let start = fixture.head();
    let branch = vcs.create_task_worktree(&task, &worktree).unwrap();
    assert_eq!(
        branch,
        TaskBranch {
            name: "polywright/task_1".to_string(),
            base: start,
        }
    );
    let TaskBranch { name: branch, base } = branch;
    let base = Some(base.as_str());
    assert_eq!(
        std::fs::read_to_string(worktree.join("a.txt")).unwrap(),
        "one\n"
    );
    assert!(!vcs.commit_task(&worktree, "nothing yet").unwrap());

    write(&worktree.join("a.txt"), "one\ntwo\n");
    write(&worktree.join("b.txt"), "new\n");
    std::fs::remove_file(worktree.join("c.txt")).unwrap();
    assert!(vcs.commit_task(&worktree, "polywright: the task").unwrap());
    assert_eq!(
        fixture.git(&worktree, &["log", "-1", "--format=%s"]).trim(),
        "polywright: the task"
    );
    assert_eq!(fixture.git(&worktree, &["status", "--porcelain"]), "");

    let changes = vec![
        changed("a.txt", FileChange::Modified),
        changed("b.txt", FileChange::Added),
        changed("c.txt", FileChange::Deleted),
    ];
    assert_eq!(vcs.changed_files(None, &branch).unwrap(), changes);
    assert_eq!(vcs.changed_files(base, &branch).unwrap(), changes);
    let diff = vcs.diff(None, &branch).unwrap();
    assert!(diff.contains("diff --git a/a.txt b/a.txt"), "{diff}");
    assert!(diff.contains("\n+two\n"), "{diff}");
    assert!(diff.contains("b.txt"), "{diff}");
    assert_eq!(vcs.diff(base, &branch).unwrap(), diff);
    assert_eq!(fixture.read("a.txt"), "one\n", "nothing applied yet");

    vcs.apply(&branch).unwrap();
    assert_eq!(fixture.read("a.txt"), "one\ntwo\n");
    assert_eq!(fixture.read("b.txt"), "new\n");
    assert!(!fixture.root().join("c.txt").exists());
    assert_eq!(
        fixture
            .git(fixture.root(), &["rev-list", "--count", "--merges", "HEAD"])
            .trim(),
        "1",
        "--no-ff always records a merge commit"
    );
    assert_eq!(
        vcs.changed_files(None, &branch).unwrap(),
        vec![],
        "measured from HEAD, nothing is left once merged"
    );
    assert_eq!(
        vcs.changed_files(base, &branch).unwrap(),
        changes,
        "measured from its base, an applied task still shows what it changed"
    );
    assert_eq!(vcs.diff(base, &branch).unwrap(), diff);

    vcs.discard(&branch, &worktree).unwrap();
    assert!(!worktree.exists());
    assert_eq!(
        fixture.git(fixture.root(), &["branch", "--list", "polywright/*"]),
        ""
    );
}

#[test]
fn an_applied_task_loses_its_worktree_and_keeps_its_branch() {
    let fixture = Fixture::repo();
    let vcs = fixture.vcs();
    let (branch, worktree) = fixture.task_changing_a("theirs\n");
    vcs.apply(&branch).unwrap();

    vcs.remove_worktree(&worktree).unwrap();
    assert!(!worktree.exists());
    assert_eq!(
        fixture
            .git(fixture.root(), &["worktree", "list", "--porcelain"])
            .matches("worktree ")
            .count(),
        1
    );
    assert_eq!(
        fixture
            .git(fixture.root(), &["branch", "--list", "polywright/*"])
            .trim(),
        branch
    );
    assert_eq!(fixture.read("a.txt"), "theirs\n");
}

#[test]
fn removing_a_worktree_deleted_by_hand_prunes_git_s_record_of_it() {
    let fixture = Fixture::repo();
    let vcs = fixture.vcs();
    let (branch, worktree) = fixture.task_changing_a("theirs\n");
    std::fs::remove_dir_all(&worktree).unwrap();
    let worktrees = || {
        fixture
            .git(fixture.root(), &["worktree", "list", "--porcelain"])
            .matches("worktree ")
            .count()
    };
    assert_eq!(worktrees(), 2, "git still lists the deleted worktree");

    vcs.remove_worktree(&worktree).unwrap();
    assert_eq!(worktrees(), 1);
    assert_eq!(
        fixture
            .git(fixture.root(), &["branch", "--list", "polywright/*"])
            .trim(),
        branch
    );
}

#[test]
fn a_worktree_that_is_not_a_task_s_cannot_be_removed() {
    let fixture = Fixture::repo();
    let stranger = fixture.root().join("stranger");
    std::fs::create_dir(&stranger).unwrap();
    let err = fixture.vcs().remove_worktree(&stranger).unwrap_err();
    assert_eq!(command_of(&err), "worktree remove");
}

#[test]
fn a_renamed_file_is_reported_under_its_new_path() {
    let fixture = Fixture::repo();
    let vcs = fixture.vcs();
    let task = TaskId::generate();
    let worktree = fixture.worktree(&task);
    let branch = vcs.create_task_worktree(&task, &worktree).unwrap();
    std::fs::rename(worktree.join("a.txt"), worktree.join("renamed.txt")).unwrap();
    assert!(vcs.commit_task(&worktree, "rename").unwrap());
    assert_eq!(
        vcs.changed_files(Some(&branch.base), &branch.name).unwrap(),
        vec![changed("renamed.txt", FileChange::Other)]
    );
}

#[test]
fn apply_refuses_to_overwrite_uncommitted_changes() {
    let fixture = Fixture::repo();
    let (branch, _worktree) = fixture.task_changing_a("theirs\n");
    fixture.write("a.txt", "mine, uncommitted\n");

    let err = fixture.vcs().apply(&branch).unwrap_err();
    assert_eq!(command_of(&err), "merge");
    assert!(err.to_string().ends_with(MERGE_NOT_APPLIED), "{err}");
    assert_eq!(fixture.read("a.txt"), "mine, uncommitted\n");
    assert!(!fixture.merge_in_progress());
}

#[test]
fn apply_backs_out_of_a_conflicting_merge() {
    let fixture = Fixture::repo();
    let (branch, _worktree) = fixture.task_changing_a("theirs\n");
    fixture.write("a.txt", "ours\n");
    fixture.git(fixture.root(), &["commit", "-am", "ours"]);

    let err = fixture.vcs().apply(&branch).unwrap_err();
    assert_eq!(command_of(&err), "merge");
    assert!(err.to_string().contains("a.txt"), "{err}");
    assert!(err.to_string().ends_with(MERGE_NOT_APPLIED), "{err}");
    assert!(!fixture.merge_in_progress());
    assert_eq!(fixture.read("a.txt"), "ours\n");
    assert_eq!(fixture.status(), "");
}

#[test]
fn apply_never_aborts_a_merge_the_user_left_unfinished() {
    let fixture = Fixture::repo();
    let (branch, _worktree) = fixture.task_changing_a("theirs\n");
    fixture.conflicted_merge();
    let conflicted = fixture.read("a.txt");
    let status = fixture.status();

    let err = fixture.vcs().apply(&branch).unwrap_err();
    assert_eq!(command_of(&err), "merge");
    assert_eq!(
        err.to_string(),
        format!(
            "git merge failed: a merge is in progress in the project; finish or abort it, \
             then apply the task.\n{MERGE_NOT_APPLIED}"
        )
    );
    assert!(fixture.merge_in_progress(), "the user's merge is untouched");
    assert_eq!(fixture.read("a.txt"), conflicted);
    assert_eq!(fixture.status(), status);
}

#[test]
fn apply_waits_for_any_unfinished_operation() {
    let fixture = Fixture::repo();
    let (branch, _worktree) = fixture.task_changing_a("theirs\n");
    let vcs = fixture.vcs();
    let git_dir = fixture.root().join(".git");
    let head = fixture.head();
    for (marker, operation) in IN_PROGRESS {
        let path = git_dir.join(marker);
        if marker.contains('-') {
            std::fs::create_dir(&path).unwrap();
        } else {
            std::fs::write(&path, format!("{head}\n")).unwrap();
        }
        let err = vcs.apply(&branch).unwrap_err();
        assert!(
            err.to_string()
                .starts_with(&format!("git merge failed: {operation} is in progress")),
            "{marker}: {err}"
        );
        assert!(path.exists(), "{marker} is left alone");
        assert_eq!(fixture.head(), head, "{marker}: nothing merged");
        if path.is_dir() {
            std::fs::remove_dir(&path).unwrap();
        } else {
            std::fs::remove_file(&path).unwrap();
        }
    }
    vcs.apply(&branch).unwrap();
    assert_eq!(fixture.read("a.txt"), "theirs\n");
}

#[test]
fn apply_refuses_a_detached_head() {
    let fixture = Fixture::repo();
    let (branch, _worktree) = fixture.task_changing_a("theirs\n");
    fixture.git(fixture.root(), &["checkout", "-q", "--detach"]);
    let head = fixture.head();

    let err = fixture.vcs().apply(&branch).unwrap_err();
    assert_eq!(command_of(&err), "merge");
    assert_eq!(
        err.to_string(),
        format!("git merge failed: {NOT_ON_A_BRANCH}.\n{MERGE_NOT_APPLIED}")
    );
    assert_eq!(fixture.head(), head);
    assert_eq!(fixture.read("a.txt"), "one\n");
}

#[test]
fn without_an_identity_polywright_records_the_merge_as_itself() {
    let fixture = Fixture::new();
    fixture.write("a.txt", "one\n");
    fixture.write(".polywright/.gitignore", crate::store::GITIGNORE);
    let vcs = fixture.anonymous();
    vcs.init().unwrap();
    let (branch, _worktree) = fixture.task_changing_a_with(&vcs, "theirs\n");

    vcs.apply(&branch).unwrap();
    assert_eq!(fixture.read("a.txt"), "theirs\n");
    let polywright = format!("{FALLBACK_NAME} <{FALLBACK_EMAIL}>");
    assert_eq!(
        fixture.last_author(fixture.root()),
        format!("{polywright}|{polywright}")
    );
    assert_eq!(
        fixture
            .git(fixture.root(), &["rev-list", "--count", "--merges", "HEAD"])
            .trim(),
        "1"
    );
}

#[test]
fn discard_cleans_up_after_a_worktree_deleted_by_hand() {
    let fixture = Fixture::repo();
    let (branch, worktree) = fixture.task_changing_a("theirs\n");
    std::fs::remove_dir_all(&worktree).unwrap();

    fixture.vcs().discard(&branch, &worktree).unwrap();
    assert_eq!(
        fixture.git(fixture.root(), &["branch", "--list", "polywright/*"]),
        ""
    );
    assert_eq!(
        fixture
            .git(fixture.root(), &["worktree", "list", "--porcelain"])
            .matches("worktree ")
            .count(),
        1
    );
}

#[test]
fn an_unknown_branch_is_a_git_failure() {
    let fixture = Fixture::repo();
    let vcs = fixture.vcs();
    let missing = fixture.root().join("missing");
    for base in [None, Some("HEAD")] {
        assert_eq!(
            command_of(&vcs.changed_files(base, "polywright/none").unwrap_err()),
            "diff"
        );
        assert_eq!(
            command_of(&vcs.diff(base, "polywright/none").unwrap_err()),
            "diff"
        );
    }
    assert_eq!(
        command_of(&vcs.apply("polywright/none").unwrap_err()),
        "merge"
    );
    let err = vcs.discard("polywright/none", &missing).unwrap_err();
    assert_eq!(command_of(&err), "branch -D");
    assert!(
        err.to_string().starts_with("git branch -D failed: "),
        "{err}"
    );
}

#[test]
fn a_task_worktree_cannot_be_created_twice() {
    let fixture = Fixture::repo();
    let vcs = fixture.vcs();
    let task = TaskId::generate();
    let worktree = fixture.worktree(&task);
    vcs.create_task_worktree(&task, &worktree).unwrap();
    let err = vcs.create_task_worktree(&task, &worktree).unwrap_err();
    assert_eq!(command_of(&err), "worktree add");
}

#[test]
fn a_missing_worktree_cannot_be_discarded_while_registered_elsewhere() {
    let fixture = Fixture::repo();
    let (branch, _worktree) = fixture.task_changing_a("theirs\n");
    // A folder that exists but is not the task's worktree.
    let stranger = fixture.root().join("stranger");
    std::fs::create_dir(&stranger).unwrap();
    let err = fixture.vcs().discard(&branch, &stranger).unwrap_err();
    assert_eq!(command_of(&err), "worktree remove");
}

#[test]
fn a_missing_git_is_unavailable() {
    let fixture = Fixture::repo();
    let vcs = fixture.with_identity(GitVcs::with_program(
        fixture.root(),
        OsString::from("polywright-test-no-such-git"),
    ));
    let task = TaskId::generate();
    let worktree = fixture.worktree(&task);
    assert!(!vcs.is_repo());
    assert_eq!(vcs.enclosing_repo(), None);
    let errors = [
        vcs.init().unwrap_err(),
        vcs.create_task_worktree(&task, &worktree).unwrap_err(),
        vcs.commit_task(fixture.root(), "x").map(drop).unwrap_err(),
        vcs.changed_files(None, "polywright/x")
            .map(drop)
            .unwrap_err(),
        vcs.diff(None, "polywright/x").map(drop).unwrap_err(),
        vcs.apply("polywright/x").unwrap_err(),
        vcs.discard("polywright/x", &worktree).unwrap_err(),
        vcs.remove_worktree(&worktree).unwrap_err(),
    ];
    for err in &errors {
        assert_eq!(command_of(err), "<unavailable>");
        let text = err.to_string();
        assert!(
            text.starts_with("could not run git: polywright-test-no-such-git: "),
            "{text}"
        );
    }
}

#[test]
fn a_new_vcs_runs_git_from_path_in_its_root() {
    let fixture = Fixture::new();
    let vcs = GitVcs::new(fixture.root());
    assert_eq!(vcs.root(), fixture.root());
    assert_eq!(vcs.program(), OsStr::new("git"));
}

#[test]
fn name_status_listings_parse_every_kind_of_change() {
    let listing = "A\0new.txt\0M\0edited.txt\0D\0gone.txt\0R087\0old.txt\0moved.txt\0\
                   C100\0src.txt\0copy.txt\0T\0link\0";
    assert_eq!(
        parse_name_status(listing),
        vec![
            changed("new.txt", FileChange::Added),
            changed("edited.txt", FileChange::Modified),
            changed("gone.txt", FileChange::Deleted),
            changed("moved.txt", FileChange::Other),
            changed("copy.txt", FileChange::Other),
            changed("link", FileChange::Other),
        ]
    );
    assert_eq!(parse_name_status(""), vec![]);
    assert_eq!(parse_name_status("M\0"), vec![], "a status with no path");
}

#[test]
fn a_worktree_s_changes_are_listed_and_put_back() {
    let fixture = Fixture::repo();
    let vcs = fixture.vcs();
    let task = TaskId("task_fence".to_string());
    let worktree = fixture.worktree(&task);
    vcs.create_task_worktree(&task, &worktree).unwrap();
    assert_eq!(
        vcs.worktree_changes(&worktree).unwrap(),
        Vec::<String>::new()
    );
    // Nothing to put back is fine.
    vcs.revert_paths(&worktree, &[]).unwrap();

    write(&worktree.join("a.txt"), "edited\n");
    std::fs::remove_file(worktree.join("c.txt")).unwrap();
    write(&worktree.join("docs/architecture.md"), "# Parts\n");
    write(&worktree.join("src/app.js"), "new\n");
    let mut changes = vcs.worktree_changes(&worktree).unwrap();
    changes.sort();
    assert_eq!(
        changes,
        ["a.txt", "c.txt", "docs/architecture.md", "src/app.js"]
    );

    // Tracked files alone, then new files alone.
    let tracked = ["a.txt".to_string(), "c.txt".to_string()];
    vcs.revert_paths(&worktree, &tracked).unwrap();
    assert_eq!(
        std::fs::read_to_string(worktree.join("a.txt")).unwrap(),
        "one\n"
    );
    assert_eq!(
        std::fs::read_to_string(worktree.join("c.txt")).unwrap(),
        "doomed\n"
    );
    vcs.revert_paths(&worktree, &["src/app.js".to_string()])
        .unwrap();
    assert!(!worktree.join("src/app.js").exists());
    assert_eq!(
        vcs.worktree_changes(&worktree).unwrap(),
        ["docs/architecture.md"]
    );

    // A path git cannot put back is git's failure.
    let err = vcs
        .revert_paths(&fixture.root().join("nowhere"), &tracked)
        .unwrap_err();
    assert_eq!(command_of(&err), "ls-tree");
    let missing = fixture.with_identity(GitVcs::with_program(
        fixture.root(),
        OsString::from("polywright-test-no-such-git"),
    ));
    assert_eq!(
        command_of(&missing.worktree_changes(&worktree).unwrap_err()),
        "<unavailable>"
    );
}

#[test]
fn status_listings_give_their_paths() {
    let listing = " M a.txt\0 D gone.txt\0?? new dir/b.txt\0";
    assert_eq!(
        parse_status(listing),
        ["a.txt", "gone.txt", "new dir/b.txt"]
    );
    assert_eq!(parse_status(""), Vec::<String>::new());
    assert_eq!(parse_status("?? \0"), Vec::<String>::new(), "no path");
}

#[test]
fn a_status_with_no_letter_is_another_change() {
    assert_eq!(change_of(""), FileChange::Other);
}

#[test]
fn a_failure_reports_what_git_printed_or_how_it_exited() {
    let output = |stdout: &str, stderr: &str| Output {
        status: ExitStatus::default(),
        stdout: stdout.as_bytes().to_vec(),
        stderr: stderr.as_bytes().to_vec(),
    };
    let err = failed("merge", &output("CONFLICT\n", "error: no\n"), "note");
    assert_eq!(
        err.to_string(),
        "git merge failed: error: no\nCONFLICT\nnote"
    );
    let err = failed("config", &output("", ""), "");
    assert_eq!(command_of(&err), "config");
    assert_eq!(
        err.to_string(),
        format!("git config failed: {}", ExitStatus::default())
    );
}
