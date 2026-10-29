use std::fs;

use polywright_testkit::TempProject;

use super::*;

fn set(paths: &[&str]) -> BTreeSet<String> {
    paths.iter().map(ToString::to_string).collect()
}

#[test]
fn git_and_polywright_s_own_state_are_left_alone() {
    for path in [
        ".git",
        ".git/config",
        "vendor/lib/.git/HEAD",
        ".polywright/conversations/c.jsonl",
        ".polywright/tasks/t.json",
        ".polywright/worktrees/t/a.js",
        ".polywright/local",
        ".polywright/local/docs/notes.md",
    ] {
        let parts: Vec<&str> = path.split('/').collect();
        assert!(excluded(&parts), "{path}");
        assert_eq!(check(path), Err(LandError::Refused(path.to_string())));
    }
    for path in [
        "src/app.js",
        ".polywright/project.toml",
        ".polywright/panels/roadmap.json",
        ".polywright/local/panels/mine.json",
        ".gitignore",
        "a.git",
    ] {
        let parts: Vec<&str> = path.split('/').collect();
        assert!(!excluded(&parts), "{path}");
        assert_eq!(check(path), Ok(()), "{path}");
    }
}

#[test]
fn letter_case_does_not_let_a_task_into_git_or_polywright_s_state() {
    // macOS and Windows ignore letter case: `.GIT/hooks` is `.git/hooks`.
    for path in [
        ".GIT/hooks/x",
        ".Git/config",
        "vendor/.gIt/HEAD",
        ".POLYWRIGHT/tasks/x",
        ".Polywright/Conversations/c.jsonl",
        ".polywright/WORKTREES/t/a.js",
        ".polywright/Local/docs/notes.md",
    ] {
        let parts: Vec<&str> = path.split('/').collect();
        assert!(excluded(&parts), "{path}");
        assert_eq!(check(path), Err(LandError::Refused(path.to_string())));
    }
    assert_eq!(check(".POLYWRIGHT/Local/Panels/mine.json"), Ok(()));
}

#[test]
fn only_regular_files_inside_the_root_are_plain() {
    let temp = TempProject::new()
        .with_file("a.txt", "a\n")
        .with_dir("folder");
    let root = temp.path();
    assert_eq!(plain(root, "a.txt"), Ok(()));
    assert_eq!(plain(root, "new/deep/b.txt"), Ok(()));
    assert_eq!(
        plain(root, "folder"),
        Err(LandError::Refused("folder".to_string()))
    );
    let error = plain(&root.join("gone"), "a.txt").unwrap_err();
    assert!(
        error.to_string().starts_with("couldn't read a.txt: "),
        "{error}"
    );
}

#[cfg(unix)]
#[test]
fn a_symbolic_link_is_never_plain() {
    use std::os::unix::fs::symlink;
    let outside = TempProject::new().with_file("secret.txt", "key\n");
    let temp = TempProject::new()
        .with_file("a.txt", "a\n")
        .with_dir("inner");
    let root = temp.path();
    symlink(outside.path().join("secret.txt"), root.join("link.txt")).unwrap();
    symlink(outside.path(), root.join("escape")).unwrap();
    symlink(root.join("inner"), root.join("within")).unwrap();
    symlink(root.join("nowhere"), root.join("dangling")).unwrap();
    for path in [
        "link.txt",
        "escape/secret.txt",
        "escape/new.txt",
        "dangling/x",
    ] {
        assert_eq!(plain(root, path), Err(LandError::Refused(path.to_string())));
    }
    assert_eq!(plain(root, "within/new.txt"), Ok(()));
}

#[test]
fn a_private_folder_is_made_with_its_parents() {
    let temp = TempProject::new().with_file("file", "not a folder");
    let dir = temp.path().join("landing/app");
    private_dir(&dir).unwrap();
    assert!(dir.is_dir());
    // Twice is fine.
    private_dir(&dir).unwrap();
    let error = private_dir(&temp.path().join("file/below")).unwrap_err();
    assert!(error.to_string().starts_with("couldn't make "), "{error}");
}

#[cfg(unix)]
#[test]
fn a_private_folder_is_for_this_user_alone() {
    use std::os::unix::fs::PermissionsExt;
    let temp = TempProject::new();
    let mode = |dir: &Path| fs::metadata(dir).unwrap().permissions().mode() & 0o777;
    let landing = temp.path().join("landing");
    let dir = landing.join("app");
    private_dir(&dir).unwrap();
    assert_eq!(mode(&landing), 0o700);
    assert_eq!(mode(&dir), 0o700);
    // One made before, open to others, is made private.
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).unwrap();
    private_dir(&dir).unwrap();
    assert_eq!(mode(&dir), 0o700);
}

#[test]
fn only_plain_relative_paths_are_project_files() {
    for path in [
        "",
        "/etc/passwd",
        "../outside",
        "a/../b",
        "./a",
        "a//b",
        "a/",
        "a/.",
    ] {
        assert_eq!(
            check(path),
            Err(LandError::Refused(path.to_string())),
            "{path:?}"
        );
    }
    assert_eq!(check_all(&["a".to_string(), "b/c".to_string()]), Ok(()));
    assert_eq!(
        check_all(&["a".to_string(), ".git/x".to_string()]),
        Err(LandError::Refused(".git/x".to_string()))
    );
}

#[test]
fn a_project_s_files_follow_its_ignore_files_without_git() {
    let temp = TempProject::new()
        .with_file(".gitignore", "node_modules/\n*.log\n")
        .with_file("src/.gitignore", "generated.js\n")
        .with_file("docs/.ignore", "draft.md\n")
        .with_file(".env.example", "KEY=\n")
        .with_file("src/app.js", "app\n")
        .with_file("src/generated.js", "gen\n")
        .with_file("node_modules/x/index.js", "x\n")
        .with_file("debug.log", "log\n")
        .with_file("docs/draft.md", "draft\n")
        .with_file("docs/guide.md", "guide\n")
        .with_file(".git/HEAD", "ref\n")
        .with_file(
            ".polywright/.gitignore",
            "conversations/\ntasks/\nworktrees/\nlocal/\n",
        )
        .with_file(".polywright/project.toml", "name = \"x\"\n")
        .with_file(".polywright/tasks/t.json", "{}\n")
        .with_file(".polywright/conversations/c.jsonl", "\n")
        .with_file(".polywright/worktrees/t/a.js", "\n")
        .with_file(".polywright/local/docs/notes.md", "notes\n")
        .with_file(".polywright/local/panels/mine.json", "{}\n")
        .with_file(".polywright/local/panels/deep/more.json", "{}\n");
    assert_eq!(
        project_files(temp.path()).unwrap(),
        set(&[
            ".env.example",
            ".gitignore",
            ".polywright/.gitignore",
            ".polywright/local/panels/deep/more.json",
            ".polywright/local/panels/mine.json",
            ".polywright/project.toml",
            "docs/.ignore",
            "docs/guide.md",
            "src/.gitignore",
            "src/app.js",
        ])
    );
}

#[test]
fn a_folder_its_tool_tags_as_a_cache_is_left_out() {
    // Live run 12 landed 17 files of Godot's editor cache. A folder a tool
    // tags as its cache (the Cache Directory Tagging Specification, which
    // Cargo's `target/` follows) is never the project's, ignore file or
    // not; a tag without the signature tags nothing.
    let temp = TempProject::new()
        .with_file(
            "target/CACHEDIR.TAG",
            &format!("{CACHE_TAG}\n# made by cargo\n"),
        )
        .with_file("target/debug/app", "bin\n")
        .with_file("notes/CACHEDIR.TAG", "just a note\n")
        .with_file("notes/a.md", "a\n")
        .with_file("src/main.rs", "fn main() {}\n");
    assert_eq!(
        project_files(temp.path()).unwrap(),
        set(&["notes/CACHEDIR.TAG", "notes/a.md", "src/main.rs"])
    );
}

#[test]
fn panel_folders_are_walked_whatever_the_ignore_files_say() {
    let temp = TempProject::new()
        .with_file(".gitignore", "build/\n*.js\n")
        .with_file("build/out.o", "o\n")
        .with_file("src/main.js", "\n")
        .with_file(".polywright/panels/build.json", "{}\n")
        .with_file(
            ".polywright/panels/build/transforms/exit-to-status.js",
            "\n",
        )
        .with_file(".polywright/panels/build/.git/HEAD", "ref\n")
        .with_file(".polywright/local/panels/build/a.js", "\n");
    assert_eq!(
        project_files(temp.path()).unwrap(),
        set(&[
            ".gitignore",
            ".polywright/local/panels/build/a.js",
            ".polywright/panels/build.json",
            ".polywright/panels/build/transforms/exit-to-status.js",
        ])
    );
}

#[cfg(unix)]
#[test]
fn symbolic_links_are_left_out() {
    let temp = TempProject::new()
        .with_file("real.txt", "real\n")
        .with_file(".polywright/local/panels/p.json", "{}\n");
    std::os::unix::fs::symlink(temp.path().join("real.txt"), temp.path().join("link.txt")).unwrap();
    std::os::unix::fs::symlink(
        temp.path().join("real.txt"),
        temp.path().join(".polywright/local/panels/link.json"),
    )
    .unwrap();
    assert_eq!(
        project_files(temp.path()).unwrap(),
        set(&[".polywright/local/panels/p.json", "real.txt"])
    );
}

#[test]
fn a_project_that_is_not_there_cannot_be_walked() {
    let temp = TempProject::new();
    let gone = temp.path().join("gone");
    let error = project_files(&gone).unwrap_err();
    assert!(error.to_string().starts_with("couldn't read "), "{error}");
}

#[test]
fn local_panels_that_are_a_file_cannot_be_walked() {
    let temp = TempProject::new().with_file(".polywright/local/panels", "not a folder");
    let error = project_files(temp.path()).unwrap_err();
    assert!(error.to_string().starts_with("couldn't read "), "{error}");
}

#[test]
fn a_plain_walk_takes_every_file() {
    let temp = TempProject::new()
        .with_file(".gitignore", "*\n")
        .with_file("a/b/c.txt", "c\n")
        .with_file("d.txt", "d\n")
        .with_dir("empty");
    assert_eq!(
        plain_files(temp.path()).unwrap(),
        set(&[".gitignore", "a/b/c.txt", "d.txt"])
    );
    assert_eq!(plain_files(&temp.path().join("none")).unwrap(), set(&[]));
}

#[test]
fn reading_says_when_there_is_no_file() {
    let temp = TempProject::new()
        .with_file("a.txt", "a\n")
        .with_dir("folder");
    let root = temp.path();
    assert_eq!(
        read(&root.join("a.txt"), "a.txt"),
        Ok(Some(b"a\n".to_vec()))
    );
    assert_eq!(read(&root.join("none.txt"), "none.txt"), Ok(None));
    assert_eq!(read(&root.join("a.txt/inside"), "a.txt/inside"), Ok(None));
    let error = read(&root.join("folder"), "folder").unwrap_err();
    assert!(
        error.to_string().starts_with("couldn't read folder: "),
        "{error}"
    );
}

#[test]
fn permissions_come_from_a_file_that_is_there() {
    let temp = TempProject::new().with_file("a.txt", "a\n");
    assert!(permissions(&temp.path().join("a.txt")).is_some());
    assert!(permissions(&temp.path().join("none")).is_none());
}

#[test]
fn copying_replaces_what_is_there_and_makes_folders() {
    let temp = TempProject::new()
        .with_file("from.txt", "new\n")
        .with_file("to/old.txt", "old\n");
    let root = temp.path();
    copy(
        &root.join("from.txt"),
        &root.join("to/old.txt"),
        "to/old.txt",
    )
    .unwrap();
    assert_eq!(
        fs::read_to_string(root.join("to/old.txt")).unwrap(),
        "new\n"
    );
    copy(&root.join("from.txt"), &root.join("deep/er/x.txt"), "x").unwrap();
    assert_eq!(
        fs::read_to_string(root.join("deep/er/x.txt")).unwrap(),
        "new\n"
    );
}

#[test]
fn copying_fails_in_plain_words() {
    let temp = TempProject::new()
        .with_file("from.txt", "new\n")
        .with_file("blocker", "a file where a folder goes")
        .with_file("busy/inside.txt", "a folder where a file goes");
    let root = temp.path();
    let errors = [
        copy(&root.join("from.txt"), &root.join("busy"), "busy").unwrap_err(),
        copy(&root.join("from.txt"), &root.join("blocker/x.txt"), "x").unwrap_err(),
        copy(&root.join("missing.txt"), &root.join("y.txt"), "y").unwrap_err(),
    ];
    assert!(errors[0].to_string().starts_with("couldn't remove busy: "));
    assert!(errors[1].to_string().starts_with("couldn't copy x: "));
    assert!(errors[2].to_string().starts_with("couldn't copy y: "));
}

#[test]
fn removing_what_is_not_there_is_fine() {
    let temp = TempProject::new()
        .with_file("a.txt", "a\n")
        .with_file("folder/b.txt", "b\n")
        .with_file("file", "f");
    let root = temp.path();
    remove(&root.join("a.txt"), "a.txt").unwrap();
    assert!(!root.join("a.txt").exists());
    remove(&root.join("a.txt"), "a.txt").unwrap();
    let error = remove(&root.join("folder"), "folder").unwrap_err();
    assert!(error.to_string().starts_with("couldn't remove folder: "));

    remove_tree(&root.join("folder")).unwrap();
    assert!(!root.join("folder").exists());
    remove_tree(&root.join("folder")).unwrap();
    let error = remove_tree(&root.join("file")).unwrap_err();
    assert!(error.to_string().starts_with("couldn't remove "), "{error}");
}

#[test]
fn pruning_removes_empty_folders_up_to_the_root() {
    let temp = TempProject::new()
        .with_dir("a/b/c")
        .with_file("a/keep.txt", "k\n")
        .with_dir("x/y");
    let root = temp.path();
    prune(root, &root.join("a/b/c/gone.txt"));
    assert!(!root.join("a/b").exists());
    assert!(root.join("a").exists(), "a still holds a file");
    prune(root, &root.join("x/y/gone.txt"));
    assert!(!root.join("x").exists());
    assert!(root.exists(), "never the root itself");
    prune(root, &root.join("top.txt"));
    assert!(root.exists());
}

#[test]
fn writing_is_all_at_once_and_makes_folders() {
    let temp = TempProject::new().with_file("a.txt", "old\n");
    let root = temp.path();
    write(&root.join("a.txt"), b"new\n", None, "a.txt").unwrap();
    assert_eq!(fs::read_to_string(root.join("a.txt")).unwrap(), "new\n");
    write(&root.join("n/e/w.txt"), b"w\n", None, "n/e/w.txt").unwrap();
    assert_eq!(fs::read_to_string(root.join("n/e/w.txt")).unwrap(), "w\n");
    let leftovers: Vec<_> = fs::read_dir(root)
        .unwrap()
        .flatten()
        .filter(|entry| entry.file_name().to_string_lossy().contains("polywright-"))
        .collect();
    assert!(leftovers.is_empty(), "no temporary file is left behind");
}

#[cfg(unix)]
#[test]
fn writing_keeps_the_permissions_it_is_given() {
    use std::os::unix::fs::PermissionsExt;
    let temp = TempProject::new();
    let file = temp.path().join("run.sh");
    write(
        &file,
        b"#!/bin/sh\n",
        Some(Permissions::from_mode(0o755)),
        "run.sh",
    )
    .unwrap();
    let mode = fs::metadata(&file).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o755);
}

#[test]
fn writing_fails_in_plain_words_and_leaves_nothing_behind() {
    let temp = TempProject::new()
        .with_file("blocker", "a file where a folder goes")
        .with_file("busy/inside.txt", "a folder where a file goes");
    let root = temp.path();
    let error = write(&root.join("blocker/x.txt"), b"x", None, "blocker/x.txt").unwrap_err();
    assert!(
        error
            .to_string()
            .starts_with("couldn't write blocker/x.txt: ")
    );
    let error = write(&root.join("busy"), b"x", None, "busy").unwrap_err();
    assert!(error.to_string().starts_with("couldn't write busy: "));
    let names: BTreeSet<String> = fs::read_dir(root)
        .unwrap()
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, set(&["blocker", "busy"]));
}

#[test]
fn putting_nothing_removes_the_file_and_its_empty_folders() {
    let temp = TempProject::new().with_file("a/b/c.txt", "c\n");
    let root = temp.path();
    put(
        root,
        &root.join("a/b/c.txt"),
        Some(b"d\n"),
        None,
        "a/b/c.txt",
    )
    .unwrap();
    assert_eq!(fs::read_to_string(root.join("a/b/c.txt")).unwrap(), "d\n");
    put(root, &root.join("a/b/c.txt"), None, None, "a/b/c.txt").unwrap();
    assert!(!root.join("a").exists());
}

/// A project with every rule landing walks by: ignore files at two
/// depths, a whitelist, a tagged cache, PolyWright's own state and its
/// panels, and git's folder.
fn ruled() -> TempProject {
    TempProject::new()
        .with_file(".gitignore", "/.godot/\n*.log\nbuild/\n!keep.log\n[\n")
        .with_file("src/.gitignore", "generated.js\n")
        .with_file("src/.ignore", "!generated.js\nlocal.js\n")
        .with_file("docs/.ignore", "draft.md\n")
        .with_file(".godot/imported/tiles.png-1a2b.ctex", "c\n")
        .with_file("art/tiles.png", "p\n")
        .with_file("art/.godot/kept.txt", "k\n")
        .with_file("src/app.js", "app\n")
        .with_file("src/generated.js", "gen\n")
        .with_file("src/local.js", "l\n")
        .with_file("debug.log", "log\n")
        .with_file("keep.log", "log\n")
        .with_file("build/keep.log", "log\n")
        .with_file("docs/draft.md", "draft\n")
        .with_file("target/CACHEDIR.TAG", &format!("{CACHE_TAG}\n"))
        .with_file("target/debug/app", "bin\n")
        .with_file(".git/HEAD", "ref\n")
        .with_file(".polywright/tasks/t.json", "{}\n")
        .with_file(".polywright/panels/build/a.log", "\n")
}

#[test]
fn a_path_is_skipped_exactly_when_the_walk_leaves_it_out() {
    // The gap review asks of files that may not be there what landing
    // walks by for files that are: the two never disagree.
    let temp = ruled();
    let root = temp.path();
    let walked = project_files(root).unwrap();
    let every = plain_files(root).unwrap();
    for path in &every {
        assert_eq!(skips(root, path), !walked.contains(path), "{path}");
    }
    assert!(
        walked.contains("src/generated.js"),
        "its .ignore whitelists it"
    );
    assert!(walked.contains("keep.log"));
    assert!(!walked.contains("build/keep.log"), "its folder is left out");
}

#[test]
fn a_path_that_is_not_there_is_skipped_by_the_same_rules() {
    // Live run 14: a Godot `.import` file names its imported copy under
    // `res://.godot/imported/`, which the project's `.gitignore` leaves
    // out and which is never landed.
    let temp = TempProject::new()
        .with_file(".gitignore", "/.godot/\n")
        .with_file("target/CACHEDIR.TAG", &format!("{CACHE_TAG}\n"));
    let root = temp.path();
    for skipped in [
        ".godot/imported/pond-meadow-tiles.png-38e3.ctex",
        ".godot/imported/level-1-music.mp3-12ab.mp3str",
        "target/release/app",
        ".git/config",
        ".polywright/tasks/t.json",
    ] {
        assert!(skips(root, skipped), "{skipped}");
    }
    for kept in [
        "art/tilesets/gone.png",
        "levels/.godot/x.png",
        ".polywright/panels/a.json",
        "",
    ] {
        assert!(!skips(root, kept), "{kept}");
    }
}
