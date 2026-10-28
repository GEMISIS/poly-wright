//! The local tools: confinement, limits and output.

use std::path::Path;

use polywright_backend::tools::{ListDirArgs, ReadFileArgs, SearchFilesArgs};
use polywright_testkit::TempProject;
use serde_json::json;

use super::*;

fn project() -> (TempProject, PathBuf) {
    let temp = TempProject::named("tools")
        .with_file("README.md", "# Tools\nSee src.\n")
        .with_file("src/main.js", "const A = 1;\nconst b = 2;\n// TODO: tidy\n")
        .with_file("src/lib/util.js", "export const todo = 'x';\n")
        .with_file("Zeta.txt", "z\n")
        .with_file("node_modules/dep/index.js", "TODO in a dependency\n")
        .with_file("build/out.js", "TODO in build output\n")
        .with_file(".polywright/worktrees/task_1/a.js", "TODO in a worktree\n")
        .with_file(".polywright/project.toml", "name = 'tools'\n")
        .with_file("docs/build", "a file called build, not a directory\n");
    let root = dunce::canonicalize(temp.path()).unwrap();
    (temp, root)
}

fn read(path: &str) -> ReadFileArgs {
    ReadFileArgs {
        path: path.to_string(),
        start_line: None,
        max_lines: None,
    }
}

fn search(query: &str) -> SearchFilesArgs {
    SearchFilesArgs {
        query: query.to_string(),
        path: None,
        max_results: None,
    }
}

#[test]
fn paths_stay_inside_the_root() {
    let (_temp, root) = project();
    assert_eq!(
        confine(&root, "/etc/passwd").unwrap_err(),
        "/etc/passwd is an absolute path; use a path relative to the project root"
    );
    assert_eq!(
        confine(&root, "src/../../x").unwrap_err(),
        "src/../../x contains \"..\"; use a path inside the project"
    );
    let missing = confine(&root, "nope.txt").unwrap_err();
    assert!(
        missing.starts_with("nope.txt does not exist in the project ("),
        "{missing}"
    );
    assert_eq!(confine(&root, "").unwrap(), (root.clone(), ".".to_string()));
    assert_eq!(
        confine(&root, " ./src/main.js ").unwrap(),
        (root.join("src").join("main.js"), "src/main.js".to_string())
    );
}

#[test]
fn a_path_that_resolves_outside_the_root_is_refused() {
    let (_temp, root) = project();
    // A root that is not where the path resolves: the same check that stops
    // a symlink leading out of the project.
    let elsewhere = root.join("src").join("..").join("docs");
    assert_eq!(
        confine(&elsewhere, "../README.md").unwrap_err(),
        "../README.md contains \"..\"; use a path inside the project"
    );
    let decoy = root.join("src").join("..");
    assert_eq!(
        confine(&decoy, "README.md").unwrap_err(),
        "README.md leads outside the project, which is not allowed"
    );
}

#[cfg(unix)]
#[test]
fn a_symlink_out_of_the_project_is_refused() {
    let (_temp, root) = project();
    let outside = TempProject::new().with_file("secret.txt", "secret\n");
    std::os::unix::fs::symlink(outside.path().join("secret.txt"), root.join("link.txt")).unwrap();
    assert_eq!(
        read_file(&root, &read("link.txt"), &LIMITS).unwrap_err(),
        "link.txt leads outside the project, which is not allowed"
    );
    // Walks never follow it either.
    assert_eq!(
        search_files(&root, &search("secret"), &LIMITS).unwrap(),
        "No matches for \"secret\" in .."
    );
}

#[test]
fn read_file_numbers_lines_and_pages() {
    let (_temp, root) = project();
    assert_eq!(
        read_file(&root, &read("src/main.js"), &LIMITS).unwrap(),
        "     1\tconst A = 1;\n     2\tconst b = 2;\n     3\t// TODO: tidy\n"
    );
    let page = ReadFileArgs {
        path: "src/main.js".to_string(),
        start_line: Some(2),
        max_lines: Some(1),
    };
    assert_eq!(
        read_file(&root, &page, &LIMITS).unwrap(),
        "     2\tconst b = 2;\n[lines 2-2 of 3; continue with start_line 3]\n"
    );
    let zero = ReadFileArgs {
        path: "src/main.js".to_string(),
        start_line: Some(0),
        max_lines: Some(0),
    };
    assert_eq!(
        read_file(&root, &zero, &LIMITS).unwrap(),
        "     1\tconst A = 1;\n[lines 1-1 of 3; continue with start_line 2]\n"
    );
    let past = ReadFileArgs {
        path: "src/main.js".to_string(),
        start_line: Some(9),
        max_lines: None,
    };
    assert_eq!(
        read_file(&root, &past, &LIMITS).unwrap(),
        "src/main.js has 3 lines; start_line 9 is past the end."
    );
}

#[test]
fn read_file_refuses_what_is_not_text() {
    let temp = TempProject::new()
        .with_file("zeros.bin", "a\0b")
        .with_dir("folder");
    std::fs::write(temp.path().join("latin1.txt"), [0x63, 0x61, 0x66, 0xe9]).unwrap();
    let root = dunce::canonicalize(temp.path()).unwrap();
    assert_eq!(
        read_file(&root, &read("zeros.bin"), &LIMITS).unwrap_err(),
        "zeros.bin is not a UTF-8 text file"
    );
    assert_eq!(
        read_file(&root, &read("latin1.txt"), &LIMITS).unwrap_err(),
        "latin1.txt is not a UTF-8 text file"
    );
    let folder = read_file(&root, &read("folder"), &LIMITS).unwrap_err();
    assert!(folder.starts_with("Could not read folder ("), "{folder}");
    assert!(
        folder.ends_with("); use list_dir for a directory"),
        "{folder}"
    );
    assert!(read_file(&root, &read("../x"), &LIMITS).is_err());
}

#[test]
fn read_file_holds_to_its_limits() {
    let long = "x".repeat(30);
    let temp = TempProject::new()
        .with_file("long.txt", &format!("{long}\nshort\nthird\n"))
        .with_file("big.txt", &"y".repeat(64));
    let root = dunce::canonicalize(temp.path()).unwrap();
    let limits = Limits {
        read_file_bytes: 50,
        line_chars: 10,
        read_output_bytes: 40,
        ..LIMITS
    };
    assert_eq!(
        read_file(&root, &read("big.txt"), &limits).unwrap_err(),
        "big.txt is too large to read (64 bytes); use search_files to find the part you need"
    );
    assert_eq!(
        read_file(&root, &read("long.txt"), &limits).unwrap(),
        "     1\txxxxxxxxxx [...]\n     2\tshort\n[lines 1-2 of 3; continue with start_line 3]\n"
    );
}

#[test]
fn list_dir_shows_directories_first_without_skipped_ones() {
    let (_temp, root) = project();
    let all = ListDirArgs {
        path: String::new(),
    };
    assert_eq!(
        list_dir(&root, &all, &LIMITS).unwrap(),
        "docs/\nsrc/\nREADME.md\nZeta.txt"
    );
    let docs = ListDirArgs {
        path: "docs".to_string(),
    };
    assert_eq!(list_dir(&root, &docs, &LIMITS).unwrap(), "build");
    let limits = Limits {
        list_entries: 2,
        ..LIMITS
    };
    assert_eq!(
        list_dir(&root, &all, &limits).unwrap(),
        "docs/\nsrc/\n[2 more entries not shown]"
    );
}

#[test]
fn git_and_polywright_state_are_never_read_or_walked() {
    let (_temp, root) = project();
    for path in [
        ".polywright",
        ".polywright/project.toml",
        "./.polywright/worktrees",
    ] {
        let shown = path.trim_start_matches("./");
        let refused = format!(
            "{shown} is inside .polywright/, which the Project Agent does not read. For its \
             panels: {PANEL_TOOLS}"
        );
        let list = ListDirArgs {
            path: path.to_string(),
        };
        assert_eq!(list_dir(&root, &list, &LIMITS).unwrap_err(), refused);
        assert_eq!(read_file(&root, &read(path), &LIMITS).unwrap_err(), refused);
    }
    let inside = SearchFilesArgs {
        query: "name".to_string(),
        path: Some(".polywright".to_string()),
        max_results: None,
    };
    assert_eq!(
        search_files(&root, &inside, &LIMITS).unwrap_err(),
        format!(
            ".polywright is inside .polywright/, which the Project Agent does not read. For its \
             panels: {PANEL_TOOLS}"
        )
    );
    // Its panels, committed or local, send it to its panel tools.
    for path in [
        ".polywright/panels",
        ".polywright/panels/board.yaml",
        ".polywright/local/panels",
        ".polywright/local/notes",
    ] {
        std::fs::create_dir_all(root.join(path)).unwrap();
        let list = ListDirArgs {
            path: path.to_string(),
        };
        let refused = list_dir(&root, &list, &LIMITS).unwrap_err();
        let panels = path.contains("panels");
        assert_eq!(
            refused.starts_with(&format!("{path} holds the project's panels. ")),
            panels,
            "{refused}"
        );
        assert!(refused.ends_with(PANEL_TOOLS), "{refused}");
    }
    // In any letter case, and at any depth.
    let temp = TempProject::new()
        .with_file(".GIT/config", "[core]\n")
        .with_file("vendor/lib/.git", "gitdir: ../../.GIT/modules/lib\n")
        .with_file("vendor/lib/a.js", "gitdir\n");
    let root = dunce::canonicalize(temp.path()).unwrap();
    assert_eq!(
        read_file(&root, &read(".GIT/config"), &LIMITS).unwrap_err(),
        ".GIT/config is inside .git/, which the Project Agent does not read"
    );
    assert_eq!(
        read_file(&root, &read("vendor/lib/.git"), &LIMITS).unwrap_err(),
        "vendor/lib/.git is inside .git/, which the Project Agent does not read"
    );
    let all = ListDirArgs {
        path: String::new(),
    };
    assert_eq!(list_dir(&root, &all, &LIMITS).unwrap(), "vendor/");
    assert_eq!(
        search_files(&root, &search("gitdir"), &LIMITS).unwrap(),
        "vendor/lib/a.js:1: gitdir"
    );
    assert_eq!(tree(&root, &LIMITS), "vendor/\n  lib/");
}

#[test]
fn list_dir_explains_what_it_cannot_list() {
    let temp = TempProject::new().with_dir("empty").with_file("a.txt", "a");
    let root = dunce::canonicalize(temp.path()).unwrap();
    let file = ListDirArgs {
        path: "a.txt".to_string(),
    };
    assert_eq!(
        list_dir(&root, &file, &LIMITS).unwrap_err(),
        "a.txt is not a directory; use read_file for a file"
    );
    let empty = ListDirArgs {
        path: "empty".to_string(),
    };
    assert_eq!(list_dir(&root, &empty, &LIMITS).unwrap(), "empty is empty.");
    let outside = ListDirArgs {
        path: "/".to_string(),
    };
    assert!(list_dir(&root, &outside, &LIMITS).is_err());
}

#[test]
fn search_finds_lines_ignoring_case_and_skipping_noise() {
    let (_temp, root) = project();
    assert_eq!(
        search_files(&root, &search("todo"), &LIMITS).unwrap(),
        "src/lib/util.js:1: export const todo = 'x';\nsrc/main.js:3: // TODO: tidy"
    );
    let scoped = SearchFilesArgs {
        query: "CONST".to_string(),
        path: Some("src/lib".to_string()),
        max_results: None,
    };
    assert_eq!(
        search_files(&root, &scoped, &LIMITS).unwrap(),
        "src/lib/util.js:1: export const todo = 'x';"
    );
    assert_eq!(
        search_files(&root, &search("absent"), &LIMITS).unwrap(),
        "No matches for \"absent\" in .."
    );
}

#[test]
fn search_explains_bad_requests() {
    let (_temp, root) = project();
    assert_eq!(
        search_files(&root, &search("  "), &LIMITS).unwrap_err(),
        "search_files needs a non-empty query"
    );
    let file = SearchFilesArgs {
        query: "x".to_string(),
        path: Some("README.md".to_string()),
        max_results: None,
    };
    assert_eq!(
        search_files(&root, &file, &LIMITS).unwrap_err(),
        "README.md is not a directory; search_files searches a directory"
    );
    let outside = SearchFilesArgs {
        query: "x".to_string(),
        path: Some("..".to_string()),
        max_results: None,
    };
    assert!(search_files(&root, &outside, &LIMITS).is_err());
}

#[test]
fn search_holds_to_its_limits() {
    let temp = TempProject::new()
        .with_file("a/1.txt", "hit one\nhit two\nhit three\n")
        .with_file("a/2.txt", "hit four\n")
        .with_file("b.txt", &format!("hit {}\n", "z".repeat(20)))
        .with_file("big.txt", &format!("hit {}\n", "q".repeat(100)))
        .with_file("zeros.txt", "hit\0\n");
    std::fs::write(temp.path().join("bad.txt"), [0x68, 0x69, 0x74, 0xff]).unwrap();
    let root = dunce::canonicalize(temp.path()).unwrap();
    let limits = Limits {
        search_file_bytes: 50,
        match_chars: 8,
        ..LIMITS
    };
    let capped = SearchFilesArgs {
        query: "hit".to_string(),
        path: None,
        max_results: Some(2),
    };
    assert_eq!(
        search_files(&root, &capped, &limits).unwrap(),
        "a/1.txt:1: hit one\na/1.txt:2: hit two\n[stopped at 2 matches; narrow the search or raise max_results]"
    );
    assert_eq!(
        search_files(&root, &search("hit"), &limits).unwrap(),
        "a/1.txt:1: hit one\na/1.txt:2: hit two\na/1.txt:3: hit thre [...]\na/2.txt:1: hit four\nb.txt:1: hit zzzz [...]"
    );
    let few_files = Limits {
        search_files: 1,
        ..limits
    };
    assert_eq!(
        search_files(&root, &search("hit"), &few_files).unwrap(),
        "a/1.txt:1: hit one\na/1.txt:2: hit two\na/1.txt:3: hit thre [...]\n[stopped after reading 1 files; search a subdirectory to see more]"
    );
}

#[test]
fn the_tree_is_two_levels_deep_and_capped() {
    let (_temp, root) = project();
    assert_eq!(
        tree(&root, &LIMITS),
        "docs/\n  build\nsrc/\n  lib/\n  main.js\nREADME.md\nZeta.txt"
    );
    let limits = Limits {
        tree_entries: 3,
        ..LIMITS
    };
    assert_eq!(
        tree(&root, &limits),
        "docs/\n  build\nsrc/\n[more entries not shown]"
    );
    let empty = TempProject::new();
    assert_eq!(tree(empty.path(), &LIMITS), "(the folder is empty)");
}

#[test]
fn arguments_parse_or_say_what_is_wrong() {
    let schema = json!({"required": ["path"]});
    let args: ReadFileArgs = parse("read_file", &json!({"path": "a"}), &schema).unwrap();
    assert_eq!(args, read("a"));
    let error = parse::<ReadFileArgs>("read_file", &json!({"start_line": 2}), &schema).unwrap_err();
    assert_eq!(
        error,
        "Invalid arguments for read_file: missing field `path`. Call read_file again with \
         arguments that match its schema: {\"required\":[\"path\"]}"
    );
}

#[test]
fn children_paths_are_relative_with_slashes() {
    assert_eq!(child_path(".", "a"), "a");
    assert_eq!(child_path("a", "b"), "a/b");
    assert_eq!(display(Path::new("./a/./b")), "a/b");
    assert_eq!(display(Path::new(".")), ".");
    assert_eq!(cut("héllo", 2), "hé [...]");
    assert_eq!(cut("hé", 2), "hé");
}
