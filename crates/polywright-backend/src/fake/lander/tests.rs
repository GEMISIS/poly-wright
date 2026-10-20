use polywright_core::landing::Conflict;
use polywright_testkit::TempProject;

use super::*;

fn task(id: &str) -> TaskId {
    TaskId(id.to_string())
}

fn added(path: &str) -> FileChange {
    FileChange::Added(path.to_string())
}

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(ToString::to_string).collect()
}

#[test]
fn a_workspace_is_a_folder_that_starts_with_the_default_changes() {
    let temp = TempProject::new();
    let lander = FakeLander::new(temp.path()).with_changes(vec![added("b.css"), added("a.js")]);
    let workspace = lander.open(&task("t1")).unwrap();
    assert_eq!(workspace.dir, temp.path().join("t1"));
    assert!(workspace.dir.is_dir());
    assert_eq!(lander.find(&task("t1")), Some(workspace.clone()));
    assert_eq!(lander.find(&task("t2")), None);
    assert_eq!(lander.open_workspaces(), [task("t1")]);
    assert_eq!(
        lander.changes(&workspace).unwrap(),
        [added("a.js"), added("b.css")],
        "sorted by path"
    );
    let modified = FileChange::Modified("z.md".to_string());
    let deleted = FileChange::Deleted("old.md".to_string());
    lander.set_changes(&task("t1"), vec![modified.clone(), deleted.clone()]);
    assert_eq!(lander.changes(&workspace).unwrap(), [deleted, modified]);
}

#[test]
fn reverting_takes_paths_off_the_changes() {
    let temp = TempProject::new();
    let lander = FakeLander::new(temp.path()).with_changes(vec![added("a.js"), added("b.css")]);
    let workspace = lander.open(&task("t1")).unwrap();
    lander.revert(&workspace, &strings(&["a.js"])).unwrap();
    assert_eq!(lander.changes(&workspace).unwrap(), [added("b.css")]);
    // A task with no changes recorded reverts to nothing.
    let other = lander.open(&task("t2")).unwrap();
    lander.state().changes.remove(&task("t2"));
    lander.revert(&other, &strings(&["x"])).unwrap();
    assert_eq!(lander.changes(&other).unwrap(), []);
    assert_eq!(
        lander.calls(),
        [
            "open t1",
            "revert t1 a.js",
            "changes t1",
            "open t2",
            "revert t2 x",
            "changes t2"
        ]
    );
}

#[test]
fn landing_lands_what_changed_or_what_was_scripted() {
    let temp = TempProject::new();
    let lander = FakeLander::new(temp.path()).with_changes(vec![added("a.js"), added("b.css")]);
    let workspace = lander.open(&task("t1")).unwrap();
    let partial = lander.land(&workspace, Some(&strings(&["b.css"]))).unwrap();
    assert_eq!(partial.landed, ["b.css"]);
    let rest = lander.land(&workspace, None).unwrap();
    assert_eq!(rest.landed, ["a.js"]);
    assert_eq!(lander.changes(&workspace).unwrap(), []);

    let conflict = Conflict {
        path: "c.md".to_string(),
        base: None,
        ours: Some("ours".to_string()),
        theirs: Some("theirs".to_string()),
        marked: None,
        binary: false,
    };
    lander.script_land(Landing {
        merged: strings(&["m.txt"]),
        conflicts: vec![conflict.clone()],
        ..Landing::default()
    });
    let scripted = lander.land(&workspace, None).unwrap();
    assert_eq!(scripted.conflicts, [conflict]);

    let history = lander.history().unwrap();
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].task, task("t1"));
    let files: Vec<&str> = history[0].files.iter().map(path_of).collect();
    assert_eq!(files, ["b.css", "a.js", "m.txt"]);
    assert!(lander.calls().contains(&"land t1 b.css".to_string()));
}

#[test]
fn landing_nothing_records_nothing() {
    let temp = TempProject::new();
    let lander = FakeLander::new(temp.path());
    let workspace = lander.open(&task("t1")).unwrap();
    lander.state().changes.remove(&task("t1"));
    assert_eq!(lander.land(&workspace, None).unwrap(), Landing::default());
    assert_eq!(lander.history().unwrap(), []);
    assert!(lander.undo(&task("t1")).is_err(), "nothing to undo");
}

#[test]
fn resolving_records_the_file_with_the_landing() {
    let temp = TempProject::new();
    let lander = FakeLander::new(temp.path());
    let workspace = lander.open(&task("t1")).unwrap();
    let landing = lander.resolve(&workspace, "a.js", Some(b"merged")).unwrap();
    assert_eq!(landing.merged, ["a.js"]);
    lander.resolve(&workspace, "gone.js", None).unwrap();
    assert_eq!(
        lander.resolved(),
        [
            (task("t1"), "a.js".to_string(), Some(b"merged".to_vec())),
            (task("t1"), "gone.js".to_string(), None),
        ]
    );
    assert_eq!(lander.history().unwrap()[0].files.len(), 2);
}

#[test]
fn undo_marks_the_landing_undone_unless_it_conflicts() {
    let temp = TempProject::new();
    let lander = FakeLander::new(temp.path()).with_changes(vec![added("a.js")]);
    let workspace = lander.open(&task("t1")).unwrap();
    lander.land(&workspace, None).unwrap();
    lander.script_undo(Landing {
        conflicts: vec![Conflict {
            path: "a.js".to_string(),
            base: None,
            ours: None,
            theirs: None,
            marked: None,
            binary: true,
        }],
        ..Landing::default()
    });
    assert_eq!(lander.undo(&task("t1")).unwrap().conflicts.len(), 1);
    assert!(!lander.history().unwrap()[0].undone);
    assert_eq!(lander.undo(&task("t1")).unwrap().landed, ["a.js"]);
    assert!(lander.history().unwrap()[0].undone);
    let err = lander.undo(&task("t1")).unwrap_err();
    assert_eq!(err.to_string(), "no landing for task t1");
}

#[test]
fn closing_removes_the_workspace() {
    let temp = TempProject::new();
    let lander = FakeLander::new(temp.path());
    let workspace = lander.open(&task("t1")).unwrap();
    assert_eq!(lander.diff(&task("t1")).unwrap(), "diff --git a/t1 b/t1\n");
    lander.close(&workspace).unwrap();
    assert!(!workspace.dir.exists());
    assert_eq!(lander.find(&task("t1")), None);
    assert!(lander.diff(&task("t1")).is_err(), "nothing to show");
    assert_eq!(
        lander.changes(&workspace).unwrap_err().to_string(),
        "no workspace for task t1"
    );
    assert!(lander.revert(&workspace, &[]).is_err());
    assert!(lander.land(&workspace, None).is_err());
}

#[test]
fn a_landed_task_still_has_a_diff_after_its_workspace_closes() {
    let temp = TempProject::new();
    let lander = FakeLander::new(temp.path()).with_changes(vec![added("a.js")]);
    let workspace = lander.open(&task("t1")).unwrap();
    lander.land(&workspace, None).unwrap();
    lander.close(&workspace).unwrap();
    assert!(lander.diff(&task("t1")).is_ok());
}

#[test]
fn every_operation_can_be_made_to_fail() {
    let temp = TempProject::new();
    let lander = FakeLander::new(temp.path());
    let workspace = lander.open(&task("t1")).unwrap();
    for op in [
        "open", "changes", "revert", "land", "resolve", "undo", "close", "history", "diff",
    ] {
        lander.fail(op);
    }
    let errors = [
        lander.open(&task("t2")).unwrap_err(),
        lander.changes(&workspace).unwrap_err(),
        lander.revert(&workspace, &[]).unwrap_err(),
        lander.land(&workspace, None).unwrap_err(),
        lander.resolve(&workspace, "a", None).unwrap_err(),
        lander.undo(&task("t1")).unwrap_err(),
        lander.close(&workspace).unwrap_err(),
        lander.history().unwrap_err(),
        lander.diff(&task("t1")).unwrap_err(),
    ];
    for error in errors {
        assert!(error.to_string().ends_with("a test failure"), "{error}");
    }
    lander.clear("open");
    assert!(lander.open(&task("t2")).is_ok());
}

#[test]
fn a_workspace_that_cannot_be_made_is_an_io_error() {
    let temp = TempProject::new().with_file("file", "");
    let lander = FakeLander::new(&temp.path().join("file"));
    let error = lander.open(&task("t1")).unwrap_err();
    assert!(error.to_string().starts_with("couldn't copy "), "{error}");
}
