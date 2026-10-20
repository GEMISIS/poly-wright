//! Real git in temporary folders. Every command gets its environment from the
//! command itself, never the test process: no system or user configuration
//! (`GIT_CONFIG_NOSYSTEM`, `GIT_CONFIG_GLOBAL`), no discovery of a repository
//! above the folder (`GIT_CEILING_DIRECTORIES`), and a fixed identity unless a
//! test is about the identity.

use std::process::ExitStatus;

use super::*;
use crate::TaskId;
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

    /// A repository holding `a.txt`, `c.txt` and the state directory's
    /// ignore file, committed by [`Vcs::init`].
    fn repo() -> Self {
        let fixture = Self::new();
        fixture.write("a.txt", "one\n");
        fixture.write("c.txt", "doomed\n");
        fixture.write(".polywright/.gitignore", crate::store::GITIGNORE);
        fixture.vcs().init().unwrap();
        fixture
    }

    /// A round 4 task: a worktree under `.polywright/worktrees/` on a
    /// `polywright/<task>` branch, whose one commit changes `a.txt` to
    /// `contents`, adds `b.txt` and removes `c.txt`. Returns the branch,
    /// the commit it started from, and the worktree.
    fn round_four_task(&self, contents: &str) -> (String, String, PathBuf) {
        let task = TaskId::generate();
        let worktree = self.root().join(".polywright/worktrees").join(&task.0);
        let branch = format!("polywright/{}", task.0);
        let base = self.head();
        let at = worktree.to_string_lossy().into_owned();
        self.git(
            self.root(),
            &["worktree", "add", "-q", "-b", &branch, &at, &base],
        );
        write(&worktree.join("a.txt"), contents);
        write(&worktree.join("b.txt"), "new\n");
        std::fs::remove_file(worktree.join("c.txt")).unwrap();
        self.git(&worktree, &["add", "-A"]);
        self.git(&worktree, &["commit", "-qm", "polywright: change a"]);
        (branch, base, worktree)
    }

    /// The commit HEAD points at.
    fn head(&self) -> String {
        self.git(self.root(), &["rev-parse", "HEAD"])
            .trim()
            .to_string()
    }

    fn last_author(&self, dir: &Path) -> String {
        self.git(dir, &["log", "-1", "--format=%an <%ae>|%cn <%ce>"])
            .trim()
            .to_string()
    }

    fn commits(&self) -> usize {
        self.git(self.root(), &["rev-list", "--count", "HEAD"])
            .trim()
            .parse()
            .unwrap()
    }

    fn status(&self) -> String {
        self.git(self.root(), &["status", "--porcelain"])
    }

    fn worktrees(&self) -> usize {
        self.git(self.root(), &["worktree", "list", "--porcelain"])
            .matches("worktree ")
            .count()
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

fn paths(paths: &[&str]) -> Vec<String> {
    paths.iter().map(ToString::to_string).collect()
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
    assert!(!vcs.is_repo());
    assert_eq!(vcs.enclosing_repo(), None);
    let errors = [
        vcs.commit_paths(&paths(&["a.txt"]), "x").unwrap_err(),
        vcs.changed_files(None, "polywright/x").unwrap_err(),
        vcs.show("HEAD", "a.txt").unwrap_err(),
        vcs.remove_worktree(&fixture.root().join("wt")).unwrap_err(),
    ];
    for err in &errors {
        assert_eq!(command_of(err), "<not a repository>");
        assert_eq!(err.to_string(), "this project is not a git repository");
    }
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
    std::fs::write(nested.join("index.html"), "<p>hi</p>\n").unwrap();
    let vcs = fixture.isolated(GitVcs::new(&nested));
    assert!(!vcs.is_repo());
    let parent = vcs.enclosing_repo().unwrap();
    assert!(same_dir(&parent, fixture.root()), "{}", parent.display());

    // Nothing is ever committed to the parent repository.
    let err = vcs
        .commit_paths(&paths(&["index.html"]), "PolyWright: x")
        .unwrap_err();
    assert_eq!(command_of(&err), "<not a repository>");
    assert_eq!(fixture.commits(), 1);

    // Once the folder is its own repository, it no longer reports the parent.
    fixture.with_identity(vcs).init().unwrap();
    let vcs = fixture.isolated(GitVcs::new(&nested));
    assert!(vcs.is_repo());
    assert_eq!(vcs.enclosing_repo(), None);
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
    assert_eq!(fixture.commits(), 1);
    assert_eq!(fixture.status(), "?? b.txt\n");
}

#[test]
fn without_an_identity_polywright_commits_as_itself() {
    let fixture = Fixture::new();
    fixture.write("a.txt", "one\n");
    let vcs = fixture.anonymous();
    vcs.init().unwrap();
    fixture.write("a.txt", "two\n");
    assert!(
        vcs.commit_paths(&paths(&["a.txt"]), "PolyWright: two")
            .unwrap()
    );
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
    fixture.write("a.txt", "two\n");
    assert!(
        vcs.commit_paths(&paths(&["a.txt"]), "PolyWright: two")
            .unwrap()
    );
    let owner = "Repo Owner <owner@example.com>";
    assert_eq!(
        fixture.last_author(fixture.root()),
        format!("{owner}|{owner}")
    );
}

#[test]
fn a_landed_task_is_committed_alone_on_the_current_branch() {
    let fixture = Fixture::repo();
    let vcs = fixture.vcs();
    fixture.write("gone.txt", "soon gone\n");
    fixture.git(fixture.root(), &["add", "gone.txt"]);
    fixture.git(fixture.root(), &["commit", "-qm", "gone.txt"]);
    // The user has work of their own staged, and some not staged.
    fixture.write("staged.txt", "the user's\n");
    fixture.git(fixture.root(), &["add", "staged.txt"]);
    fixture.write("c.txt", "the user's edit\n");
    // What the task landed: an edit, a new file, a removal.
    fixture.write("a.txt", "one\ntwo\n");
    fixture.write("docs/new.md", "# New\n");
    std::fs::remove_file(fixture.root().join("gone.txt")).unwrap();

    let landed = paths(&["a.txt", "docs/new.md", "gone.txt"]);
    assert!(vcs.commit_paths(&landed, "PolyWright: Add notes").unwrap());
    assert_eq!(
        fixture
            .git(fixture.root(), &["log", "-1", "--format=%s"])
            .trim(),
        "PolyWright: Add notes"
    );
    assert_eq!(
        fixture.git(
            fixture.root(),
            &["show", "--name-status", "--format=", "HEAD"]
        ),
        "M\ta.txt\nA\tdocs/new.md\nD\tgone.txt\n"
    );
    // The user's own work is where they left it.
    assert_eq!(fixture.status(), " M c.txt\nA  staged.txt\n");

    // Nothing left to commit.
    assert!(!vcs.commit_paths(&landed[..1], "PolyWright: again").unwrap());
}

#[test]
fn ignored_files_are_never_committed() {
    let fixture = Fixture::repo();
    let vcs = fixture.vcs();
    fixture.write(".polywright/local/panels/mine.json", "{}\n");
    fixture.write("a.txt", "edited\n");
    let landed = paths(&[".polywright/local/panels/mine.json", "a.txt"]);
    assert!(vcs.commit_paths(&landed, "PolyWright: Panel").unwrap());
    assert_eq!(
        fixture.git(
            fixture.root(),
            &["show", "--name-only", "--format=", "HEAD"]
        ),
        "a.txt\n"
    );
    // Only ignored files: nothing to commit.
    assert!(!vcs.commit_paths(&landed[..1], "PolyWright: Panel").unwrap());
    assert!(!vcs.commit_paths(&[], "PolyWright: Nothing").unwrap());
}

#[test]
fn committing_skips_hooks_and_signing() {
    let fixture = Fixture::repo();
    let vcs = fixture.vcs();
    fixture.write(".git/hooks/pre-commit", "#!/bin/sh\nexit 1\n");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let hook = fixture.root().join(".git/hooks/pre-commit");
        std::fs::set_permissions(hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    fixture.git(fixture.root(), &["config", "commit.gpgsign", "true"]);
    fixture.write("a.txt", "signed? no\n");
    assert!(
        vcs.commit_paths(&paths(&["a.txt"]), "PolyWright: x")
            .unwrap()
    );
    assert_eq!(fixture.commits(), 2);
}

#[test]
fn a_path_git_cannot_take_is_its_failure() {
    let fixture = Fixture::repo();
    let vcs = fixture.vcs();
    let err = vcs
        .commit_paths(&paths(&["../outside.txt"]), "x")
        .unwrap_err();
    assert_eq!(command_of(&err), "check-ignore");
    let err = vcs.commit_paths(&paths(&["missing.txt"]), "x").unwrap_err();
    assert_eq!(command_of(&err), "add");
    fixture.write("a.txt", "edited\n");
    // A message git refuses: an empty one.
    let err = vcs.commit_paths(&paths(&["a.txt"]), "").unwrap_err();
    assert_eq!(command_of(&err), "commit");
}

#[test]
fn a_round_four_task_s_files_are_read_from_its_branch() {
    let fixture = Fixture::repo();
    let vcs = fixture.vcs();
    let (branch, base, _worktree) = fixture.round_four_task("theirs\n");
    let changes = vec![
        changed("a.txt", FileChange::Modified),
        changed("b.txt", FileChange::Added),
        changed("c.txt", FileChange::Deleted),
    ];
    assert_eq!(vcs.changed_files(None, &branch).unwrap(), changes);
    assert_eq!(vcs.changed_files(Some(&base), &branch).unwrap(), changes);
    assert_eq!(
        vcs.show(&branch, "a.txt").unwrap(),
        Some(b"theirs\n".to_vec())
    );
    assert_eq!(vcs.show(&base, "a.txt").unwrap(), Some(b"one\n".to_vec()));
    assert_eq!(vcs.show(&base, "b.txt").unwrap(), None);
    assert_eq!(vcs.show(&branch, "c.txt").unwrap(), None);
    // A folder is not a file it can read.
    fixture.write("src/app.js", "app\n");
    fixture.git(fixture.root(), &["add", "src"]);
    fixture.git(fixture.root(), &["commit", "-qm", "src"]);
    assert_eq!(
        command_of(&vcs.show("HEAD", "src").unwrap_err()),
        "cat-file"
    );
    assert_eq!(
        command_of(&vcs.show("no-such-rev", "a.txt").unwrap_err()),
        "ls-tree"
    );
}

#[test]
fn a_renamed_file_is_a_removal_and_an_addition() {
    let fixture = Fixture::repo();
    let vcs = fixture.vcs();
    let (branch, base, worktree) = fixture.round_four_task("theirs\n");
    std::fs::rename(worktree.join("b.txt"), worktree.join("renamed.txt")).unwrap();
    fixture.git(&worktree, &["add", "-A"]);
    fixture.git(&worktree, &["commit", "-qm", "rename"]);
    assert_eq!(
        vcs.changed_files(Some(&base), &branch).unwrap(),
        vec![
            changed("a.txt", FileChange::Modified),
            changed("c.txt", FileChange::Deleted),
            changed("renamed.txt", FileChange::Added),
        ]
    );
}

#[test]
fn a_round_four_worktree_is_removed_and_its_branch_kept() {
    let fixture = Fixture::repo();
    let vcs = fixture.vcs();
    let (branch, _base, worktree) = fixture.round_four_task("theirs\n");
    assert_eq!(fixture.worktrees(), 2);
    vcs.remove_worktree(&worktree).unwrap();
    assert!(!worktree.exists());
    assert_eq!(fixture.worktrees(), 1);
    assert_eq!(
        fixture
            .git(fixture.root(), &["branch", "--list", "polywright/*"])
            .trim(),
        branch
    );
}

#[test]
fn removing_a_worktree_deleted_by_hand_prunes_git_s_record_of_it() {
    let fixture = Fixture::repo();
    let vcs = fixture.vcs();
    let (_branch, _base, worktree) = fixture.round_four_task("theirs\n");
    std::fs::remove_dir_all(&worktree).unwrap();
    assert_eq!(
        fixture.worktrees(),
        2,
        "git still lists the deleted worktree"
    );
    vcs.remove_worktree(&worktree).unwrap();
    assert_eq!(fixture.worktrees(), 1);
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
fn an_unknown_branch_is_a_git_failure() {
    let fixture = Fixture::repo();
    let vcs = fixture.vcs();
    for base in [None, Some("HEAD")] {
        let err = vcs.changed_files(base, "polywright/none").unwrap_err();
        assert_eq!(command_of(&err), "diff");
        assert!(err.to_string().starts_with("git diff failed: "), "{err}");
    }
}

#[test]
fn a_missing_git_is_unavailable() {
    let fixture = Fixture::repo();
    let vcs = fixture.with_identity(GitVcs::with_program(
        fixture.root(),
        OsString::from("polywright-test-no-such-git"),
    ));
    assert!(!vcs.is_repo());
    assert_eq!(vcs.enclosing_repo(), None);
    let errors = [
        vcs.init().unwrap_err(),
        vcs.commit_paths(&paths(&["a.txt"]), "x")
            .map(drop)
            .unwrap_err(),
        vcs.changed_files(None, "polywright/x")
            .map(drop)
            .unwrap_err(),
        vcs.show("HEAD", "a.txt").map(drop).unwrap_err(),
        vcs.remove_worktree(fixture.root()).unwrap_err(),
    ];
    for err in &errors {
        assert_eq!(command_of(err), "<unavailable>");
        let text = err.to_string();
        assert!(
            text.starts_with("could not run git: polywright-test-no-such-git: "),
            "{text}"
        );
    }
    // Asking git which paths it ignores needs git too.
    let program = fixture.isolated(GitVcs::with_program(
        fixture.root(),
        OsString::from("polywright-test-no-such-git"),
    ));
    assert_eq!(
        command_of(&program.ignored(&paths(&["a.txt"])).unwrap_err()),
        "<unavailable>"
    );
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
    let err = failed("commit", &output("nothing\n", "error: no\n"));
    assert_eq!(err.to_string(), "git commit failed: error: no\nnothing");
    let err = failed("config", &output("", ""));
    assert_eq!(command_of(&err), "config");
    assert_eq!(
        err.to_string(),
        format!("git config failed: {}", ExitStatus::default())
    );
}
