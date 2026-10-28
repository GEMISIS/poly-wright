use polywright_testkit::TempProject;

use super::*;

fn conflict(path: &str) -> Conflict {
    Conflict {
        path: path.to_string(),
        base: Some("base\n".to_string()),
        ours: Some("ours\n".to_string()),
        theirs: Some("theirs\n".to_string()),
        marked: Some("<<<<<<< ours\n".to_string()),
        binary: false,
    }
}

#[test]
fn rounds_that_cannot_be_counted_are_all_used() {
    let unit = crate::tests::support::Rig::new(Vec::new()).unit();
    let task = TaskId("task_1".to_owned());
    assert_eq!(unit.service.rounds(&task), 0);
    unit.rig.store.fail.set("load_tasks");
    assert_eq!(unit.service.rounds(&task), MAX_ROUNDS);
}

#[test]
fn the_answer_is_read_alone_or_in_a_fenced_block() {
    let json = r#"{"files": [{"path": "a.js", "outcome": "merged", "why": "both"}]}"#;
    for summary in [
        json.to_string(),
        format!("```json\n{json}\n```"),
        format!("```\n{json}\n```"),
    ] {
        let answer = parse_answer(&summary).unwrap();
        assert_eq!(answer.files[0].outcome, Resolution::Merged, "{summary}");
    }
    assert_eq!(parse_answer("I merged it."), None);
    assert_eq!(parse_answer("```json\nnot json\n```"), None);
}

#[test]
fn the_conflicts_input_gives_every_version_of_every_file() {
    let mut removed = conflict("gone.md");
    removed.ours = None;
    removed.theirs = None;
    removed.base = None;
    removed.marked = None;
    let binary = Conflict {
        binary: true,
        marked: None,
        ..conflict("logo.png")
    };
    let input = conflicts_input(&[conflict("a.js"), removed, binary]);
    assert!(
        input.starts_with("--- conflict: a.js ---\nkind: file_landing\ntext: "),
        "{input}"
    );
    assert!(input.contains("[base: before either changed it]\nbase\n"));
    assert!(input.contains("[ours: the project's version now]\nours\n"));
    assert!(input.contains("[theirs: the task's version]\ntheirs\n"));
    assert!(input.contains("[marked: the line merge with conflict markers]\n<<<<<<< ours\n"));
    assert!(input.contains("(no such file: both sides added it)"));
    assert!(input.contains("(the project removed it)"));
    assert!(input.contains("(the task removed it)"));
    assert!(input.contains("(none: a whole version must win)"));
    assert!(input.contains("--- conflict: logo.png ---\nkind: file_landing\nbinary: "));
    assert!(input.contains("(binary)"));
}

#[test]
fn a_long_version_is_cut_on_a_character() {
    assert_eq!(shown("short"), "short");
    let long = format!("{}é{}", "a".repeat(MAX_SHOWN - 1), "b".repeat(10));
    let cut = shown(&long);
    assert!(cut.ends_with("\n(cut here: read the rest from the file)"));
    let head = cut
        .strip_suffix("\n(cut here: read the rest from the file)")
        .unwrap();
    assert_eq!(head.len(), MAX_SHOWN - 1, "not inside the é");
}

#[test]
fn the_marked_files_go_in_the_resolver_s_workspace() {
    let temp = TempProject::new().with_file("blocked", "");
    let workspace = Workspace {
        task: TaskId("r".to_string()),
        dir: temp.path().to_path_buf(),
    };
    let _trace = polywright_testkit::tracing_guard();
    let resolving = Resolving {
        task: TaskId("t".to_string()),
        files: vec![
            ("src/a.js".to_string(), b"<<<<<<<\n".to_vec()),
            // A file under a file cannot be written: it is skipped.
            ("blocked/b.js".to_string(), b"x".to_vec()),
        ],
    };
    resolving.seed(&workspace);
    assert_eq!(
        std::fs::read(temp.path().join("src/a.js")).unwrap(),
        b"<<<<<<<\n"
    );
    assert!(!temp.path().join("blocked/b.js").exists());
}
