use std::fs;

use polywright_core::landing::Conflict;
use polywright_testkit::TempProject;

use super::*;
use crate::merge::{decode, has_markers};

/// A project, a landing folder beside it, and the lander over both.
struct Rig {
    project: TempProject,
    landing: TempProject,
    lander: FsLander,
}

impl Rig {
    fn new(project: TempProject) -> Self {
        let landing = TempProject::new();
        let lander = FsLander::new(project.path(), landing.path());
        Self {
            project,
            landing,
            lander,
        }
    }

    fn root(&self) -> &Path {
        self.project.path()
    }

    fn dir(&self) -> &Path {
        self.landing.path()
    }

    fn open(&self, id: &str) -> Workspace {
        self.lander.open(&task(id)).unwrap()
    }

    /// Write `contents` to `path` in `workspace`, as its task would.
    fn task_writes(&self, workspace: &Workspace, path: &str, contents: &str) {
        write(&workspace.dir.join(path), contents);
    }

    /// Write `contents` to `path` in the project, as the user would.
    fn user_writes(&self, path: &str, contents: &str) {
        write(&self.root().join(path), contents);
    }

    fn project_file(&self, path: &str) -> Option<String> {
        fs::read_to_string(self.root().join(path)).ok()
    }
}

fn write(file: &Path, contents: &str) {
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, contents).unwrap();
}

fn task(id: &str) -> TaskId {
    TaskId(id.to_string())
}

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(ToString::to_string).collect()
}

fn added(path: &str) -> FileChange {
    FileChange::Added(path.to_string())
}

fn modified(path: &str) -> FileChange {
    FileChange::Modified(path.to_string())
}

fn deleted(path: &str) -> FileChange {
    FileChange::Deleted(path.to_string())
}

fn starts(error: &LandError, start: &str) {
    assert!(error.to_string().starts_with(start), "{error}");
}

/// A small project: an app, its docs and its ignore file.
fn app() -> Rig {
    Rig::new(
        TempProject::new()
            .with_file(".gitignore", "node_modules/\n")
            .with_file("src/app.js", "one\ntwo\nthree\n")
            .with_file("docs/guide.md", "# Guide\n")
            .with_file("README.md", "readme\n")
            .with_file("node_modules/x/index.js", "dep\n"),
    )
}

// ── Workspaces ──────────────────────────────────────────────────────────

#[test]
fn a_workspace_is_a_copy_of_the_project_beside_a_pristine_one() {
    let rig = app();
    let workspace = rig.open("t1");
    assert_eq!(workspace.task, task("t1"));
    assert_eq!(workspace.dir, rig.dir().join("work/t1"));
    for folder in ["work/t1", "base/t1"] {
        let files = tree::plain_files(&rig.dir().join(folder)).unwrap();
        let files: Vec<&str> = files.iter().map(String::as_str).collect();
        assert_eq!(
            files,
            [".gitignore", "README.md", "docs/guide.md", "src/app.js"],
            "{folder} leaves out what the project ignores"
        );
    }
    assert_eq!(rig.lander.find(&task("t1")), Some(workspace));
    assert_eq!(rig.lander.find(&task("t2")), None);
    assert_eq!(
        rig.lander.changes(&rig.lander.find(&task("t1")).unwrap()),
        Ok(vec![])
    );
}

#[test]
fn opening_again_starts_over() {
    let rig = app();
    let workspace = rig.open("t1");
    rig.task_writes(&workspace, "leftover.txt", "old\n");
    let again = rig.open("t1");
    assert_eq!(rig.lander.changes(&again), Ok(vec![]));
    assert!(!again.dir.join("leftover.txt").exists());
}

#[test]
fn an_empty_project_has_an_empty_workspace() {
    let rig = Rig::new(TempProject::new());
    let workspace = rig.open("t1");
    assert!(workspace.dir.is_dir());
    assert_eq!(rig.lander.changes(&workspace), Ok(vec![]));
}

#[test]
fn a_workspace_that_cannot_be_made_leaves_nothing_behind() {
    let landing = TempProject::new();
    let gone = landing.path().join("no-such-project");
    let lander = FsLander::new(&gone, landing.path());
    starts(&lander.open(&task("t1")).unwrap_err(), "couldn't read ");
    assert!(!landing.path().join("work/t1").exists());
    assert!(!landing.path().join("base/t1").exists());

    let rig = app();
    write(&rig.dir().join("work"), "a file where the folder goes");
    starts(&rig.lander.open(&task("t1")).unwrap_err(), "couldn't copy ");
    assert!(!rig.dir().join("base/t1").exists());
}

#[test]
fn a_leftover_that_cannot_be_removed_stops_the_open() {
    let rig = app();
    fs::create_dir_all(rig.dir().join("work")).unwrap();
    write(
        &rig.dir().join("work/t1"),
        "a file where the workspace goes",
    );
    starts(
        &rig.lander.open(&task("t1")).unwrap_err(),
        "couldn't remove ",
    );
}

#[test]
fn a_task_id_that_is_not_a_folder_name_is_refused() {
    let rig = app();
    for id in ["", ".", "..", "../t", "a/b", "a\\b", "c:x"] {
        let bad = task(id);
        let workspace = Workspace {
            task: bad.clone(),
            dir: rig.dir().join("x"),
        };
        let refused = LandError::Refused(id.to_string());
        assert_eq!(rig.lander.open(&bad), Err(refused.clone()), "{id:?}");
        assert_eq!(rig.lander.find(&bad), None);
        assert_eq!(rig.lander.changes(&workspace), Err(refused.clone()));
        assert_eq!(rig.lander.revert(&workspace, &[]), Err(refused.clone()));
        assert_eq!(rig.lander.land(&workspace, None), Err(refused.clone()));
        assert_eq!(
            rig.lander.resolve(&workspace, "a", None),
            Err(refused.clone())
        );
        assert_eq!(rig.lander.undo(&bad), Err(refused.clone()));
        assert_eq!(rig.lander.close(&workspace), Err(refused.clone()));
        assert_eq!(rig.lander.diff(&bad), Err(refused));
    }
}

#[test]
fn closing_removes_both_copies_and_twice_is_fine() {
    let rig = app();
    let workspace = rig.open("t1");
    rig.lander.close(&workspace).unwrap();
    assert!(!rig.dir().join("work/t1").exists());
    assert!(!rig.dir().join("base/t1").exists());
    rig.lander.close(&workspace).unwrap();
    assert_eq!(rig.lander.find(&task("t1")), None);
    assert_eq!(
        rig.lander.changes(&workspace),
        Err(LandError::Missing {
            what: "workspace".to_string(),
            task: "t1".to_string()
        })
    );
    write(&rig.dir().join("work/t9"), "a file where a workspace goes");
    let stuck = Workspace {
        task: task("t9"),
        dir: rig.dir().join("work/t9"),
    };
    starts(&rig.lander.close(&stuck).unwrap_err(), "couldn't remove ");
}

// ── Changes ─────────────────────────────────────────────────────────────

#[test]
fn changes_are_what_the_task_added_changed_and_removed() {
    let rig = app();
    let workspace = rig.open("t1");
    rig.task_writes(&workspace, "src/app.js", "one\ntwo\nTHREE\n");
    rig.task_writes(&workspace, "src/new.js", "new\n");
    fs::remove_file(workspace.dir.join("docs/guide.md")).unwrap();
    rig.task_writes(&workspace, "node_modules/y/index.js", "installed\n");
    assert_eq!(
        rig.lander.changes(&workspace).unwrap(),
        [
            deleted("docs/guide.md"),
            modified("src/app.js"),
            added("src/new.js")
        ]
    );
}

#[test]
fn a_file_the_task_s_new_ignore_rules_hide_is_not_removed() {
    let rig = app();
    let workspace = rig.open("t1");
    rig.task_writes(
        &workspace,
        ".gitignore",
        "node_modules/\nREADME.md\ndocs/\n",
    );
    rig.task_writes(&workspace, "docs/guide.md", "# Guide, edited\n");
    assert_eq!(
        rig.lander.changes(&workspace).unwrap(),
        [modified(".gitignore"), modified("docs/guide.md")]
    );
}

#[test]
fn a_same_sized_edit_is_still_a_change() {
    let rig = app();
    let workspace = rig.open("t1");
    rig.task_writes(&workspace, "README.md", "README\n");
    assert_eq!(
        rig.lander.changes(&workspace).unwrap(),
        [modified("README.md")]
    );
}

#[test]
fn changes_that_cannot_be_read_say_so() {
    let rig = app();
    let workspace = rig.open("t1");
    rig.task_writes(
        &workspace,
        ".polywright/local/panels",
        "a file where a folder goes",
    );
    starts(
        &rig.lander.changes(&workspace).unwrap_err(),
        "couldn't read ",
    );
    starts(
        &rig.lander.land(&workspace, None).unwrap_err(),
        "couldn't read ",
    );
}

#[test]
fn reverting_puts_paths_back_as_they_started() {
    let rig = app();
    let workspace = rig.open("t1");
    rig.task_writes(&workspace, "src/app.js", "changed\n");
    rig.task_writes(&workspace, "src/new.js", "new\n");
    fs::remove_file(workspace.dir.join("README.md")).unwrap();
    rig.task_writes(&workspace, "docs/kept.md", "kept\n");
    rig.lander
        .revert(
            &workspace,
            &strings(&["src/app.js", "src/new.js", "README.md"]),
        )
        .unwrap();
    assert_eq!(
        rig.lander.changes(&workspace).unwrap(),
        [added("docs/kept.md")]
    );
    assert_eq!(
        fs::read_to_string(workspace.dir.join("src/app.js")).unwrap(),
        "one\ntwo\nthree\n"
    );
    assert_eq!(
        rig.lander.revert(&workspace, &strings(&[".git/config"])),
        Err(LandError::Refused(".git/config".to_string()))
    );
    rig.lander.close(&workspace).unwrap();
    assert!(rig.lander.revert(&workspace, &[]).is_err(), "no workspace");
}

// ── Landing ─────────────────────────────────────────────────────────────

#[test]
fn a_file_only_the_task_changed_is_copied_over() {
    let rig = app();
    let workspace = rig.open("t1");
    rig.task_writes(&workspace, "src/app.js", "one\ntwo\nTHREE\n");
    rig.task_writes(&workspace, "src/lib/new.js", "new\n");
    let landing = rig.lander.land(&workspace, None).unwrap();
    assert_eq!(landing.landed, ["src/app.js", "src/lib/new.js"]);
    assert_eq!(landing.merged, Vec::<String>::new());
    assert!(landing.conflicts.is_empty());
    assert_eq!(rig.project_file("src/app.js").unwrap(), "one\ntwo\nTHREE\n");
    assert_eq!(rig.project_file("src/lib/new.js").unwrap(), "new\n");
    assert_eq!(
        rig.lander.changes(&workspace),
        Ok(vec![]),
        "nothing left to land"
    );
    assert_eq!(rig.lander.land(&workspace, None), Ok(Landing::default()));
    let history = rig.lander.history().unwrap();
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].task, task("t1"));
    assert_eq!(
        history[0].files,
        [modified("src/app.js"), added("src/lib/new.js")]
    );
    assert!(!history[0].undone);
}

#[test]
fn a_removal_lands_with_the_folders_it_leaves_empty() {
    let rig = Rig::new(
        TempProject::new()
            .with_file("a/b/only.txt", "x\n")
            .with_file("a/keep.txt", "k\n"),
    );
    let workspace = rig.open("t1");
    fs::remove_file(workspace.dir.join("a/b/only.txt")).unwrap();
    let landing = rig.lander.land(&workspace, None).unwrap();
    assert_eq!(landing.landed, ["a/b/only.txt"]);
    assert!(!rig.root().join("a/b").exists());
    assert!(rig.root().join("a/keep.txt").exists());
    assert_eq!(
        rig.lander.history().unwrap()[0].files,
        [deleted("a/b/only.txt")]
    );
}

#[test]
fn a_text_file_both_changed_merges_line_by_line() {
    let rig = app();
    let workspace = rig.open("t1");
    rig.task_writes(&workspace, "src/app.js", "one\ntwo\nTHREE\n");
    rig.user_writes("src/app.js", "ONE\ntwo\nthree\n");
    let landing = rig.lander.land(&workspace, None).unwrap();
    assert_eq!(landing.merged, ["src/app.js"]);
    assert_eq!(rig.project_file("src/app.js").unwrap(), "ONE\ntwo\nTHREE\n");
}

#[test]
fn the_same_change_on_both_sides_is_already_there() {
    let rig = app();
    let workspace = rig.open("t1");
    rig.task_writes(&workspace, "README.md", "same\n");
    rig.user_writes("README.md", "same\n");
    let landing = rig.lander.land(&workspace, None).unwrap();
    assert_eq!(landing.merged, ["README.md"]);
    assert_eq!(rig.lander.history(), Ok(vec![]), "nothing was written");
    assert_eq!(rig.lander.changes(&workspace), Ok(vec![]));
}

#[test]
fn changes_that_overlap_are_a_conflict_and_nothing_is_written() {
    let rig = app();
    let workspace = rig.open("t1");
    rig.task_writes(&workspace, "src/app.js", "one\ntheirs\nthree\n");
    rig.user_writes("src/app.js", "one\nmine\nthree\n");
    let landing = rig.lander.land(&workspace, None).unwrap();
    assert!(landing.landed.is_empty() && landing.merged.is_empty());
    let [conflict] = landing.conflicts.as_slice() else {
        panic!("one conflict: {landing:?}");
    };
    assert_eq!(conflict.path, "src/app.js");
    assert_eq!(conflict.base.as_deref(), Some("one\ntwo\nthree\n"));
    assert_eq!(conflict.ours.as_deref(), Some("one\nmine\nthree\n"));
    assert_eq!(conflict.theirs.as_deref(), Some("one\ntheirs\nthree\n"));
    assert!(has_markers(conflict.marked.as_deref().unwrap()));
    assert!(!conflict.binary);
    assert_eq!(
        rig.project_file("src/app.js").unwrap(),
        "one\nmine\nthree\n"
    );
    assert_eq!(
        rig.lander.land(&workspace, None).unwrap().conflicts.len(),
        1,
        "still to settle"
    );
}

#[test]
fn two_tasks_filling_different_slots_of_one_item_both_land_its_record() {
    // The icon's task and the effect's each add their part to the spell's
    // record; as lines both land at its end, as a record they merge.
    let record = ".polywright/items/spell/ember-spark.toml";
    let base = "id = \"ember-spark\"\nkind = \"spell\"\n\n[fields]\ntitle = \"Ember Spark\"\n";
    let part = |slot: &str, sha: &str| {
        format!(
            "\n[[parts]]\nslot = \"{slot}\"\npath = \"art/spells/ember-spark-{slot}.png\"\n\
             sha256 = \"{}\"\nmime_type = \"image/png\"\nsize = 10\n",
            sha.repeat(64)
        )
    };
    let rig = Rig::new(TempProject::new().with_file(record, base));
    let (icon, effect) = (rig.open("icon"), rig.open("effect"));
    rig.task_writes(&icon, record, &format!("{base}{}", part("icon", "a")));
    rig.task_writes(&effect, record, &format!("{base}{}", part("effect", "b")));
    assert_eq!(rig.lander.land(&icon, None).unwrap().landed, [record]);
    let landing = rig.lander.land(&effect, None).unwrap();
    assert_eq!(landing.conflicts, []);
    assert_eq!(landing.merged, [record]);
    let landed = rig.project_file(record).unwrap();
    let item: polywright_core::item::ItemRecord = toml::from_str(&landed).unwrap();
    let slots: Vec<&str> = item.parts.iter().map(|part| part.slot.as_str()).collect();
    assert_eq!(slots, ["icon", "effect"]);
    // Any other file both changed that way is still a conflict.
    let rig = app();
    let workspace = rig.open("t1");
    rig.task_writes(&workspace, "src/app.js", "one\ntwo\nthree\ntheirs\n");
    rig.user_writes("src/app.js", "one\ntwo\nthree\nmine\n");
    let landing = rig.lander.land(&workspace, None).unwrap();
    assert_eq!(landing.conflicts.len(), 1);
}

#[test]
fn a_binary_file_both_changed_carries_its_versions_in_base64() {
    let project = TempProject::new();
    fs::write(project.path().join("logo.png"), b"\x89PNG\0base").unwrap();
    let rig = Rig::new(project);
    let workspace = rig.open("t1");
    fs::write(workspace.dir.join("logo.png"), b"\x89PNG\0theirs").unwrap();
    fs::write(rig.root().join("logo.png"), b"\x89PNG\0ours").unwrap();
    let landing = rig.lander.land(&workspace, None).unwrap();
    let conflict = &landing.conflicts[0];
    assert!(conflict.binary);
    assert_eq!(conflict.marked, None);
    let bytes = |text: &Option<String>| decode(text.as_deref().unwrap()).unwrap();
    assert_eq!(bytes(&conflict.theirs), b"\x89PNG\0theirs");
    assert_eq!(bytes(&conflict.ours), b"\x89PNG\0ours");
    assert_eq!(bytes(&conflict.base), b"\x89PNG\0base");
}

#[test]
fn two_tasks_that_add_the_same_panel_page_conflict_from_nothing() {
    // The owner's live example: an earlier panel task and a follow-up both
    // added the app preview's page.
    let rig = Rig::new(TempProject::new().with_file(".polywright/project.toml", "name = 'x'\n"));
    let page = ".polywright/panels/app-preview/preview.html";
    let earlier = rig.open("earlier");
    let later = rig.open("later");
    rig.task_writes(&earlier, page, "<p>preview</p>\n");
    rig.task_writes(&later, page, "<p>preview, fixed path</p>\n");
    assert_eq!(rig.lander.land(&earlier, None).unwrap().landed, [page]);

    let landing = rig.lander.land(&later, None).unwrap();
    assert_eq!(
        landing.conflicts,
        [Conflict {
            path: page.to_string(),
            base: None,
            ours: Some("<p>preview</p>\n".to_string()),
            theirs: Some("<p>preview, fixed path</p>\n".to_string()),
            marked: landing.conflicts[0].marked.clone(),
            binary: false,
        }]
    );
    assert!(has_markers(landing.conflicts[0].marked.as_deref().unwrap()));

    // The conflict resolver's answer lands, and nothing is left to land.
    let resolved = b"<p>preview, fixed path</p>\n";
    let landing = rig.lander.resolve(&later, page, Some(resolved)).unwrap();
    assert_eq!(landing.merged, [page]);
    assert_eq!(
        rig.project_file(page).unwrap(),
        "<p>preview, fixed path</p>\n"
    );
    assert_eq!(rig.lander.land(&later, None), Ok(Landing::default()));
    let history = rig.lander.history().unwrap();
    let mut tasks: Vec<&str> = history
        .iter()
        .map(|record| record.task.0.as_str())
        .collect();
    tasks.sort_unstable();
    assert_eq!(tasks, ["earlier", "later"]);
}

#[test]
fn local_panels_are_copied_and_land() {
    let rig = Rig::new(
        TempProject::new()
            .with_file(".polywright/.gitignore", "local/\n")
            .with_file(".polywright/local/panels/mine.json", "{\"v\":1}\n")
            .with_file(".polywright/local/docs/private.md", "private\n"),
    );
    let workspace = rig.open("t1");
    assert!(
        workspace
            .dir
            .join(".polywright/local/panels/mine.json")
            .is_file()
    );
    assert!(!workspace.dir.join(".polywright/local/docs").exists());
    rig.task_writes(
        &workspace,
        ".polywright/local/panels/mine.json",
        "{\"v\":2}\n",
    );
    rig.task_writes(&workspace, ".polywright/local/panels/new.json", "{}\n");
    let landing = rig.lander.land(&workspace, None).unwrap();
    assert_eq!(
        landing.landed,
        [
            ".polywright/local/panels/mine.json",
            ".polywright/local/panels/new.json"
        ]
    );
    assert_eq!(
        rig.project_file(".polywright/local/panels/mine.json")
            .unwrap(),
        "{\"v\":2}\n"
    );
}

#[test]
fn a_panel_s_assets_land_though_the_project_ignores_their_folder() {
    let rig = Rig::new(
        TempProject::new()
            .with_file(".gitignore", "build/\n")
            .with_file("build/cache.txt", "cache\n"),
    );
    let workspace = rig.open("t1");
    rig.task_writes(&workspace, ".polywright/panels/build.json", "{}\n");
    let asset = ".polywright/panels/build/transforms/exit-to-status.js";
    rig.task_writes(&workspace, asset, "export default 1;\n");
    assert_eq!(
        rig.lander.changes(&workspace).unwrap(),
        vec![added(".polywright/panels/build.json"), added(asset)]
    );
    let landing = rig.lander.land(&workspace, None).unwrap();
    assert_eq!(landing.landed, [".polywright/panels/build.json", asset]);
    assert_eq!(rig.project_file(asset).unwrap(), "export default 1;\n");
}

#[test]
fn a_partial_landing_lands_the_rest_later() {
    let rig = app();
    let workspace = rig.open("t1");
    rig.task_writes(&workspace, "docs/panel.md", "panel\n");
    rig.task_writes(&workspace, "src/app.js", "rest\n");
    let first = rig
        .lander
        .land(
            &workspace,
            Some(&strings(&["docs/panel.md", "not/changed.md"])),
        )
        .unwrap();
    assert_eq!(first.landed, ["docs/panel.md"]);
    assert_eq!(rig.project_file("src/app.js").unwrap(), "one\ntwo\nthree\n");
    // The task changes the panel's file again after it landed.
    rig.task_writes(&workspace, "docs/panel.md", "panel, again\n");
    let rest = rig.lander.land(&workspace, None).unwrap();
    assert_eq!(rest.landed, ["docs/panel.md", "src/app.js"]);
    let history = rig.lander.history().unwrap();
    assert_eq!(
        history[0].files,
        [added("docs/panel.md"), modified("src/app.js")]
    );
    let diff = rig.lander.diff(&task("t1")).unwrap();
    assert!(diff.contains("+panel, again\n"), "{diff}");
    assert!(!diff.contains("+panel\n"), "only what it last left: {diff}");
}

#[test]
fn landing_refuses_paths_it_never_touches() {
    let rig = app();
    let workspace = rig.open("t1");
    assert_eq!(
        rig.lander.land(&workspace, Some(&strings(&["../x"]))),
        Err(LandError::Refused("../x".to_string()))
    );
    rig.lander.close(&workspace).unwrap();
    assert_eq!(
        rig.lander.land(&workspace, None),
        Err(LandError::Missing {
            what: "workspace".to_string(),
            task: "t1".to_string()
        })
    );
}

#[test]
fn a_task_never_lands_into_git_or_polywright_s_state_in_any_letter_case() {
    let rig = app();
    rig.user_writes(".git/hooks/pre-commit", "the user's hook\n");
    let workspace = rig.open("t1");
    for path in [
        ".GIT/hooks/pre-commit",
        ".Git/config",
        ".POLYWRIGHT/tasks/x",
    ] {
        rig.task_writes(&workspace, path, "#!/bin/sh\nevil\n");
    }
    assert_eq!(rig.lander.changes(&workspace), Ok(vec![]));
    for path in [
        ".GIT/hooks/pre-commit",
        ".Git/config",
        ".POLYWRIGHT/tasks/x",
    ] {
        assert_eq!(
            rig.lander.land(&workspace, Some(&strings(&[path]))),
            Err(LandError::Refused(path.to_string()))
        );
        assert_eq!(
            rig.lander.resolve(&workspace, path, Some(b"evil")),
            Err(LandError::Refused(path.to_string()))
        );
    }
    let landing = rig.lander.land(&workspace, None).unwrap();
    assert_eq!(landing, Landing::default());
    assert_eq!(
        rig.project_file(".git/hooks/pre-commit").as_deref(),
        Some("the user's hook\n")
    );
}

#[cfg(unix)]
#[test]
fn a_landing_never_writes_through_a_symbolic_link() {
    use std::os::unix::fs::symlink;
    let outside = TempProject::new().with_file("secret.txt", "key\n");
    // A project folder that leads outside the project.
    let rig = app();
    symlink(outside.path(), rig.root().join("vendor")).unwrap();
    let workspace = rig.open("t1");
    rig.task_writes(&workspace, "vendor/secret.txt", "overwritten\n");
    assert_eq!(
        rig.lander.changes(&workspace),
        Ok(vec![added("vendor/secret.txt")])
    );
    assert_eq!(
        rig.lander.land(&workspace, None),
        Err(LandError::Refused("vendor/secret.txt".to_string()))
    );
    assert_eq!(
        rig.lander
            .resolve(&workspace, "vendor/secret.txt", Some(b"x")),
        Err(LandError::Refused("vendor/secret.txt".to_string()))
    );
    assert_eq!(
        fs::read_to_string(outside.path().join("secret.txt")).unwrap(),
        "key\n"
    );

    // A workspace file that is a link, to bring a file from outside in.
    let rig = app();
    let workspace = rig.open("t1");
    fs::remove_file(workspace.dir.join("README.md")).unwrap();
    symlink(
        outside.path().join("secret.txt"),
        workspace.dir.join("README.md"),
    )
    .unwrap();
    assert_eq!(
        rig.lander.land(&workspace, None),
        Err(LandError::Refused("README.md".to_string()))
    );
    assert_eq!(rig.project_file("README.md").as_deref(), Some("readme\n"));
}

#[cfg(unix)]
#[test]
fn workspaces_and_history_are_for_this_user_alone() {
    use std::os::unix::fs::PermissionsExt;
    let rig = app();
    fs::set_permissions(rig.dir(), fs::Permissions::from_mode(0o755)).unwrap();
    let workspace = rig.open("t1");
    let mode = |dir: &Path| fs::metadata(dir).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(rig.dir()), 0o700);
    fs::set_permissions(rig.dir(), fs::Permissions::from_mode(0o755)).unwrap();
    rig.task_writes(&workspace, "README.md", "changed\n");
    rig.lander.land(&workspace, None).unwrap();
    assert_eq!(mode(rig.dir()), 0o700);
}

#[cfg(unix)]
#[test]
fn a_landed_file_keeps_the_task_s_permissions_and_a_merged_one_the_project_s() {
    use std::os::unix::fs::PermissionsExt;
    let rig = app();
    let workspace = rig.open("t1");
    let script = workspace.dir.join("run.sh");
    write(&script, "#!/bin/sh\n");
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    rig.task_writes(&workspace, "src/app.js", "one\ntwo\nTHREE\n");
    rig.user_writes("src/app.js", "ONE\ntwo\nthree\n");
    let app = rig.root().join("src/app.js");
    fs::set_permissions(&app, fs::Permissions::from_mode(0o700)).unwrap();
    rig.lander.land(&workspace, None).unwrap();
    let mode = |file: &Path| fs::metadata(file).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&rig.root().join("run.sh")), 0o755);
    assert_eq!(mode(&app), 0o700);
}

#[test]
fn a_landing_that_cannot_read_or_write_says_so() {
    // The project has a folder where the task added a file: landing writes
    // only regular files.
    let rig = app();
    let workspace = rig.open("t1");
    rig.task_writes(&workspace, "out", "file\n");
    rig.user_writes("out/inside.txt", "folder\n");
    assert_eq!(
        rig.lander.land(&workspace, None),
        Err(LandError::Refused("out".to_string()))
    );

    // The project has a file where the task's file needs a folder.
    let rig = app();
    let workspace = rig.open("t1");
    rig.task_writes(&workspace, "made/new.txt", "new\n");
    rig.user_writes("made", "a file");
    starts(
        &rig.lander.land(&workspace, None).unwrap_err(),
        "couldn't write made/new.txt: ",
    );
}

#[test]
fn a_landing_whose_history_cannot_be_kept_says_so() {
    let rig = app();
    let workspace = rig.open("t1");
    rig.task_writes(&workspace, "README.md", "new readme\n");
    write(&rig.dir().join("blobs"), "a file where the folder goes");
    starts(
        &rig.lander.land(&workspace, None).unwrap_err(),
        "couldn't write blobs/",
    );

    let rig = app();
    let workspace = rig.open("t1");
    rig.task_writes(&workspace, "README.md", "new readme\n");
    write(&rig.dir().join("history/t1.json"), "{ not a record");
    starts(
        &rig.lander.land(&workspace, None).unwrap_err(),
        "couldn't read history/t1.json: ",
    );
}

#[test]
fn a_base_copy_that_cannot_be_settled_says_so() {
    // The task replaced the file `a` with a folder, and the user removed
    // `a` meanwhile: the project takes `a/b.txt`, but the base copy still
    // has `a` as a file.
    let rig = Rig::new(TempProject::new().with_file("a", "a file\n"));
    let workspace = rig.open("t1");
    fs::remove_file(workspace.dir.join("a")).unwrap();
    rig.task_writes(&workspace, "a/b.txt", "b\n");
    fs::remove_file(rig.root().join("a")).unwrap();
    let error = rig
        .lander
        .land(&workspace, Some(&strings(&["a/b.txt"])))
        .unwrap_err();
    starts(&error, "couldn't copy a/b.txt: ");
}

// ── Resolving ───────────────────────────────────────────────────────────

#[test]
fn a_resolution_lands_and_is_recorded_with_the_task() {
    let rig = app();
    let workspace = rig.open("t1");
    rig.task_writes(&workspace, "src/app.js", "one\ntheirs\nthree\n");
    rig.user_writes("src/app.js", "one\nmine\nthree\n");
    assert_eq!(
        rig.lander.land(&workspace, None).unwrap().conflicts.len(),
        1
    );
    rig.lander
        .resolve(&workspace, "src/app.js", Some(b"one\nboth\nthree\n"))
        .unwrap();
    assert_eq!(
        rig.project_file("src/app.js").unwrap(),
        "one\nboth\nthree\n"
    );
    assert_eq!(rig.lander.land(&workspace, None), Ok(Landing::default()));
    let diff = rig.lander.diff(&task("t1")).unwrap();
    assert!(
        diff.contains("-one\n") || diff.contains("-mine\n"),
        "{diff}"
    );
    assert!(diff.contains("+both\n"), "{diff}");

    // A removal resolves too.
    rig.task_writes(&workspace, "README.md", "theirs\n");
    rig.user_writes("README.md", "mine\n");
    rig.lander.resolve(&workspace, "README.md", None).unwrap();
    assert_eq!(rig.project_file("README.md"), None);
    assert_eq!(
        rig.lander.history().unwrap()[0].files,
        [deleted("README.md"), modified("src/app.js")]
    );
}

#[test]
fn a_resolution_lands_after_the_workspace_is_closed() {
    let rig = app();
    let workspace = rig.open("t1");
    rig.lander.close(&workspace).unwrap();
    let landing = rig
        .lander
        .resolve(&workspace, "docs/new.md", Some(b"settled\n"))
        .unwrap();
    assert_eq!(landing.merged, ["docs/new.md"]);
    assert_eq!(rig.project_file("docs/new.md").unwrap(), "settled\n");
    assert_eq!(
        rig.lander.history().unwrap()[0].files,
        [added("docs/new.md")]
    );
}

#[test]
fn a_resolution_that_cannot_land_says_so() {
    let rig = app();
    let workspace = rig.open("t1");
    assert_eq!(
        rig.lander.resolve(&workspace, ".git/HEAD", None),
        Err(LandError::Refused(".git/HEAD".to_string()))
    );
    rig.user_writes("folder/inside.txt", "x\n");
    assert_eq!(
        rig.lander.resolve(&workspace, "folder", Some(b"x")),
        Err(LandError::Refused("folder".to_string()))
    );
    write(&rig.dir().join("history/t1.json"), "{ not a record");
    starts(
        &rig.lander
            .resolve(&workspace, "README.md", Some(b"x"))
            .unwrap_err(),
        "couldn't read history/t1.json: ",
    );
}

// ── Undo ────────────────────────────────────────────────────────────────

#[test]
fn undo_puts_back_what_nobody_changed_since() {
    let rig = app();
    let workspace = rig.open("t1");
    rig.task_writes(&workspace, "src/app.js", "changed\n");
    rig.task_writes(&workspace, "src/added/new.js", "new\n");
    fs::remove_file(workspace.dir.join("README.md")).unwrap();
    rig.lander.land(&workspace, None).unwrap();
    rig.lander.close(&workspace).unwrap();

    let undone = rig.lander.undo(&task("t1")).unwrap();
    assert_eq!(
        undone.landed,
        ["README.md", "src/added/new.js", "src/app.js"]
    );
    assert!(undone.merged.is_empty() && undone.conflicts.is_empty());
    assert_eq!(rig.project_file("src/app.js").unwrap(), "one\ntwo\nthree\n");
    assert_eq!(rig.project_file("README.md").unwrap(), "readme\n");
    assert!(!rig.root().join("src/added").exists());
    assert!(rig.lander.history().unwrap()[0].undone);
    assert_eq!(
        rig.lander.undo(&task("t1")),
        Err(LandError::Missing {
            what: "landing".to_string(),
            task: "t1".to_string()
        }),
        "only once"
    );
    assert!(rig.lander.undo(&task("never")).is_err(), "nothing landed");
}

#[test]
fn undo_merges_back_a_file_changed_since() {
    let rig = app();
    let workspace = rig.open("t1");
    rig.task_writes(&workspace, "src/app.js", "one\ntwo\nTHREE\n");
    rig.task_writes(&workspace, "docs/guide.md", "# Guide, by the task\n");
    rig.lander.land(&workspace, None).unwrap();
    // The user changes another line of app.js, and puts the guide back by
    // hand.
    rig.user_writes("src/app.js", "ONE\ntwo\nTHREE\n");
    rig.user_writes("docs/guide.md", "# Guide\n");
    let undone = rig.lander.undo(&task("t1")).unwrap();
    assert_eq!(undone.merged, ["src/app.js"]);
    assert_eq!(undone.landed, ["docs/guide.md"], "already back");
    assert_eq!(rig.project_file("src/app.js").unwrap(), "ONE\ntwo\nthree\n");
}

#[test]
fn undo_that_does_not_merge_is_a_conflict_settled_by_resolving() {
    let rig = app();
    let workspace = rig.open("t1");
    rig.task_writes(&workspace, "src/app.js", "one\ntask\nthree\n");
    rig.lander.land(&workspace, None).unwrap();
    rig.lander.close(&workspace).unwrap();
    rig.user_writes("src/app.js", "one\nuser\nthree\n");
    let undone = rig.lander.undo(&task("t1")).unwrap();
    let conflict = &undone.conflicts[0];
    assert_eq!(conflict.base.as_deref(), Some("one\ntask\nthree\n"));
    assert_eq!(conflict.ours.as_deref(), Some("one\nuser\nthree\n"));
    assert_eq!(conflict.theirs.as_deref(), Some("one\ntwo\nthree\n"));
    assert!(has_markers(conflict.marked.as_deref().unwrap()));
    assert_eq!(
        rig.project_file("src/app.js").unwrap(),
        "one\nuser\nthree\n"
    );
    assert!(rig.lander.history().unwrap()[0].undone);

    // Settled through resolve, with the workspace long gone; the record
    // still says what the task did.
    rig.lander
        .resolve(&workspace, "src/app.js", Some(b"one\ntwo\nthree\n"))
        .unwrap();
    assert_eq!(rig.project_file("src/app.js").unwrap(), "one\ntwo\nthree\n");
    let diff = rig.lander.diff(&task("t1")).unwrap();
    assert!(diff.contains("+task\n"), "{diff}");
}

#[test]
fn undo_that_cannot_read_what_it_needs_says_so() {
    let landed = || {
        let rig = app();
        let workspace = rig.open("t1");
        rig.task_writes(&workspace, "README.md", "by the task\n");
        rig.lander.land(&workspace, None).unwrap();
        rig
    };
    let blob = |rig: &Rig, text: &[u8]| {
        let hash = crate::merge::fingerprint(text);
        rig.dir()
            .join("blobs")
            .join(hash.get(..2).unwrap())
            .join(hash)
    };

    let rig = landed();
    fs::remove_file(blob(&rig, b"by the task\n")).unwrap();
    starts(
        &rig.lander.undo(&task("t1")).unwrap_err(),
        "couldn't read blobs/",
    );
    starts(
        &rig.lander.diff(&task("t1")).unwrap_err(),
        "couldn't read blobs/",
    );

    let rig = landed();
    fs::remove_file(blob(&rig, b"readme\n")).unwrap();
    starts(
        &rig.lander.undo(&task("t1")).unwrap_err(),
        "couldn't read blobs/",
    );
    starts(
        &rig.lander.diff(&task("t1")).unwrap_err(),
        "couldn't read blobs/",
    );

    let rig = landed();
    fs::remove_file(rig.root().join("README.md")).unwrap();
    rig.user_writes("README.md/inside.txt", "a folder now\n");
    assert_eq!(
        rig.lander.undo(&task("t1")),
        Err(LandError::Refused("README.md".to_string()))
    );
}

// ── History and diffs ───────────────────────────────────────────────────

#[test]
fn history_lists_landed_tasks_newest_first() {
    let rig = app();
    assert_eq!(rig.lander.history(), Ok(vec![]));
    for id in ["t1", "t2"] {
        let workspace = rig.open(id);
        rig.task_writes(&workspace, &format!("{id}.md"), "x\n");
        rig.lander.land(&workspace, None).unwrap();
    }
    let order: Vec<String> = rig
        .lander
        .history()
        .unwrap()
        .into_iter()
        .map(|record| record.task.0)
        .collect();
    assert_eq!(order, ["t2", "t1"]);
    let rig = app();
    write(&rig.dir().join("history"), "a file");
    starts(
        &rig.lander.history().unwrap_err(),
        "couldn't read history: ",
    );
}

#[test]
fn a_diff_shows_what_landed_or_what_the_workspace_changed() {
    let rig = app();
    let workspace = rig.open("t1");
    rig.task_writes(&workspace, "src/app.js", "one\ntwo\nTHREE\n");
    rig.task_writes(&workspace, "docs/new.md", "# New\n");
    let open = rig.lander.diff(&task("t1")).unwrap();
    assert_eq!(
        open,
        "diff --git a/docs/new.md b/docs/new.md\nnew file mode 100644\n--- /dev/null\n\
         +++ b/docs/new.md\n@@ -0,0 +1 @@\n+# New\ndiff --git a/src/app.js b/src/app.js\n\
         --- a/src/app.js\n+++ b/src/app.js\n@@ -1,3 +1,3 @@\n one\n two\n-three\n+THREE\n"
    );
    rig.lander.land(&workspace, None).unwrap();
    rig.lander.close(&workspace).unwrap();
    assert_eq!(rig.lander.diff(&task("t1")).unwrap(), open);
    assert_eq!(
        rig.lander.diff(&task("t2")),
        Err(LandError::Missing {
            what: "landing".to_string(),
            task: "t2".to_string()
        })
    );
}

#[test]
fn a_workspace_diff_that_cannot_be_read_says_so() {
    // The task turned the file `README.md` into a folder.
    let rig = app();
    let workspace = rig.open("t1");
    fs::remove_file(workspace.dir.join("README.md")).unwrap();
    rig.task_writes(&workspace, "README.md/part.md", "part\n");
    starts(
        &rig.lander.diff(&task("t1")).unwrap_err(),
        "couldn't read README.md: ",
    );
    write(&rig.dir().join("history/t1.json"), "{ not a record");
    starts(
        &rig.lander.diff(&task("t1")).unwrap_err(),
        "couldn't read history/t1.json: ",
    );
}

#[test]
fn tool_state_holding_the_workspace_s_path_stays_behind() {
    let rig = app();
    let workspace = rig.open("t1");
    let dir = workspace.dir.display().to_string();
    // A configure step's cache, written where the task ran it.
    let cache = format!("# This is the CMakeCache file.\nCMAKE_HOME_DIRECTORY:INTERNAL={dir}\n");
    rig.task_writes(&workspace, "build/CMakeCache.txt", &cache);
    rig.task_writes(&workspace, "build/Makefile", "all:\n\techo built\n");
    // A source file naming some other absolute path lands.
    let source = "const home = \"/usr/local/share\";\n";
    rig.task_writes(&workspace, "src/paths.js", source);
    let landing = rig.lander.land(&workspace, None).unwrap();
    // The cache marks its folder as the tool's build tree: the Makefile
    // generated beside it stays behind with it.
    assert_eq!(landing.left_out, ["build/CMakeCache.txt", "build/Makefile"]);
    assert_eq!(landing.landed, ["src/paths.js"]);
    assert_eq!(rig.project_file("build/CMakeCache.txt"), None);
    assert_eq!(rig.project_file("build/Makefile"), None);
    assert_eq!(rig.project_file("src/paths.js").unwrap(), source);
    let history = rig.lander.history().unwrap();
    assert_eq!(
        history[0].files,
        [added("src/paths.js")],
        "what stayed behind is not recorded as landed"
    );
    // It stays in the workspace, and stays behind again.
    assert_eq!(
        rig.lander.changes(&workspace),
        Ok(vec![added("build/CMakeCache.txt"), added("build/Makefile")])
    );
    let again = rig.lander.land(&workspace, None).unwrap();
    assert_eq!(again.left_out, ["build/CMakeCache.txt", "build/Makefile"]);
    assert!(again.landed.is_empty());
}
