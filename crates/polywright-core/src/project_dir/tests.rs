use super::*;
use polywright_testkit::TempProject;

fn names(listing: &Listing) -> Vec<(&str, EntryKind)> {
    listing
        .entries
        .iter()
        .map(|entry| (entry.name.as_str(), entry.kind))
        .collect()
}

#[test]
fn paths_join_and_split_on_slashes() {
    assert_eq!(child("", "src"), "src");
    assert_eq!(child("src", "ui"), "src/ui");
    assert_eq!(parent("src/ui/app.rs"), "src/ui");
    assert_eq!(parent("README.md"), "");
    assert_eq!(name("src/ui/app.rs"), "app.rs");
    assert_eq!(name("README.md"), "README.md");
    assert!(within("src/ui", "src"));
    assert!(within("src", "src"));
    assert!(within("anything", ""));
    assert!(!within("srcs", "src"));
    assert!(!within("lib", "src"));
    assert_eq!(moved("src/ui/app.rs", "src", "lib"), "lib/ui/app.rs");
    assert_eq!(moved("src", "src", "lib"), "lib");
    assert_eq!(moved("srcs/a", "src", "lib"), "srcs/a");
    assert_eq!(moved("docs", "src", "lib"), "docs");
}

#[test]
fn only_the_root_and_plain_relative_paths_are_shown() {
    for good in [
        "",
        "src",
        "src/ui",
        ".git",
        ".git/objects",
        "node_modules/a b",
    ] {
        assert_eq!(refusal(good), None, "{good}");
    }
    for bad in ["/etc", "../x", "a/../b", "./a", "a\\b"] {
        assert_eq!(
            refusal(bad),
            Some(format!("{bad} isn't inside the project."))
        );
    }
}

#[test]
fn names_are_checked_before_they_are_sent() {
    assert_eq!(name_refusal("notes.md"), None);
    assert_eq!(name_refusal(".env"), None);
    assert_eq!(name_refusal("  "), Some("A name can't be empty."));
    assert_eq!(name_refusal("a/b"), Some("A name can't contain / or \\."));
    assert_eq!(name_refusal("a\\b"), Some("A name can't contain / or \\."));
    assert_eq!(
        name_refusal(".."),
        Some("That name is taken by the system.")
    );
    assert_eq!(name_refusal("."), Some("That name is taken by the system."));
}

#[test]
fn a_folder_lists_everything_folders_first_then_by_name() {
    let temp = TempProject::new()
        .with_file("b.txt", "")
        .with_file("A.md", "")
        .with_file(".env", "")
        .with_dir("src")
        .with_dir(".git/objects")
        .with_dir("node_modules/left-pad")
        .with_dir("Build");
    let listing = list(temp.path(), "").unwrap();
    assert_eq!(
        names(&listing),
        [
            (".git", EntryKind::Dir),
            ("Build", EntryKind::Dir),
            ("node_modules", EntryKind::Dir),
            ("src", EntryKind::Dir),
            (".env", EntryKind::File),
            ("A.md", EntryKind::File),
            ("b.txt", EntryKind::File),
        ]
    );
    assert_eq!(listing.total, 7);
    // Inside .git too: the browser shows it, read-only.
    let git = list(temp.path(), ".git").unwrap();
    assert_eq!(names(&git), [("objects", EntryKind::Dir)]);
}

#[test]
fn a_huge_folder_says_how_many_it_has() {
    let temp = TempProject::new();
    for at in 0..=MAX_LISTED {
        std::fs::write(temp.path().join(format!("{at:05}")), "").unwrap();
    }
    let listing = list(temp.path(), "").unwrap();
    assert_eq!(listing.entries.len(), MAX_LISTED);
    assert_eq!(listing.total, MAX_LISTED + 1);
    assert_eq!(listing.entries[0].name, "00000");
}

#[test]
fn a_folder_that_is_not_there_or_not_a_folder_is_said_so() {
    let temp = TempProject::new().with_file("a.txt", "");
    assert_eq!(
        list(temp.path(), "gone"),
        Err("gone isn't there any more.".to_owned())
    );
    let error = list(temp.path(), "a.txt").unwrap_err();
    assert!(error.starts_with("Couldn't read a.txt: "), "{error}");
    assert_eq!(
        list(temp.path(), "../x"),
        Err("../x isn't inside the project.".to_owned())
    );
    let error = list(&temp.path().join("nope"), "").unwrap_err();
    assert!(error.starts_with("The project can't be read: "), "{error}");
}

#[cfg(unix)]
#[test]
fn links_show_as_what_they_lead_to_and_never_lead_out() {
    let outside = TempProject::new().with_file("secret.txt", "s");
    let temp = TempProject::new()
        .with_dir("real")
        .with_file("real/inside.txt", "");
    let link = |to: &std::path::Path, name: &str| {
        std::os::unix::fs::symlink(to, temp.path().join(name)).unwrap();
    };
    link(&temp.path().join("real"), "alias");
    link(&temp.path().join("real/inside.txt"), "note");
    link(&temp.path().join("nowhere"), "broken");
    link(outside.path(), "out");
    let listing = list(temp.path(), "").unwrap();
    assert_eq!(
        names(&listing),
        [
            ("alias", EntryKind::Dir),
            ("out", EntryKind::Dir),
            ("real", EntryKind::Dir),
            ("broken", EntryKind::Other),
            ("note", EntryKind::File),
        ]
    );
    assert_eq!(
        names(&list(temp.path(), "alias").unwrap()),
        [("inside.txt", EntryKind::File)]
    );
    assert_eq!(
        list(temp.path(), "out"),
        Err("out leads outside the project.".to_owned())
    );
    // Nothing is made, renamed or deleted through a link that leads out.
    assert_eq!(
        create(temp.path(), "out/x.txt", false),
        Err("out leads outside the project.".to_owned())
    );
    assert_eq!(
        delete(temp.path(), "out/secret.txt"),
        Err("out leads outside the project.".to_owned())
    );
    assert!(outside.path().join("secret.txt").exists());
    // Deleting a link deletes the link, never where it leads.
    delete(temp.path(), "out").unwrap();
    delete(temp.path(), "alias").unwrap();
    assert!(outside.path().join("secret.txt").exists());
    assert!(temp.path().join("real/inside.txt").exists());
    // A link into .git is .git.
    let temp = TempProject::new().with_dir(".git/hooks");
    std::os::unix::fs::symlink(temp.path().join(".git"), temp.path().join("repo")).unwrap();
    assert_eq!(
        create(temp.path(), "repo/x", false),
        Err("repo/x is inside .git, which belongs to version control.".to_owned())
    );
}

#[test]
fn files_and_folders_are_made_once() {
    let temp = TempProject::new().with_dir("src");
    create(temp.path(), "src/new.rs", false).unwrap();
    create(temp.path(), "src/ui", true).unwrap();
    assert!(temp.path().join("src/new.rs").is_file());
    assert!(temp.path().join("src/ui").is_dir());
    let taken = "There's already something called new.rs there.".to_owned();
    assert_eq!(create(temp.path(), "src/new.rs", false), Err(taken.clone()));
    assert_eq!(create(temp.path(), "src/new.rs", true), Err(taken));
    let error = create(temp.path(), "gone/a.txt", false).unwrap_err();
    assert_eq!(error, "gone isn't there any more.");
    let error = create(temp.path(), "src/new.rs/x", false).unwrap_err();
    assert!(error.starts_with("Couldn't make src/new.rs/x: "), "{error}");
}

#[test]
fn nothing_changes_inside_git_or_outside_the_project() {
    let temp = TempProject::new().with_file(".git/config", "");
    let refused = |path: &str| format!("{path} is inside .git, which belongs to version control.");
    assert_eq!(create(temp.path(), ".git/x", false), Err(refused(".git/x")));
    assert_eq!(
        delete(temp.path(), ".git/config"),
        Err(refused(".git/config"))
    );
    assert_eq!(delete(temp.path(), ".git"), Err(refused(".git")));
    assert_eq!(rename(temp.path(), ".git", "git"), Err(refused(".git")));
    assert_eq!(
        delete(temp.path(), ""),
        Err("No file was named.".to_owned())
    );
    assert_eq!(
        rename(temp.path(), "a", "../a"),
        Err("../a isn't a file inside the project.".to_owned())
    );
    assert!(temp.path().join(".git/config").exists());
}

#[test]
fn renames_move_and_never_overwrite() {
    let temp = TempProject::new()
        .with_file("a.txt", "a")
        .with_file("b.txt", "b")
        .with_dir("docs");
    rename(temp.path(), "a.txt", "docs/a.md").unwrap();
    assert_eq!(
        std::fs::read_to_string(temp.path().join("docs/a.md")).unwrap(),
        "a"
    );
    assert_eq!(
        rename(temp.path(), "docs/a.md", "b.txt"),
        Err("There's already something called b.txt there.".to_owned())
    );
    assert_eq!(
        std::fs::read_to_string(temp.path().join("b.txt")).unwrap(),
        "b"
    );
    // A change of letter case alone is a rename, wherever case is ignored.
    rename(temp.path(), "b.txt", "B.txt").unwrap();
    let listing = list(temp.path(), "").unwrap();
    assert!(listing.entries.iter().any(|entry| entry.name == "B.txt"));
    let error = rename(temp.path(), "gone.txt", "here.txt").unwrap_err();
    assert!(error.starts_with("Couldn't rename gone.txt: "), "{error}");
}

#[test]
fn deleting_removes_a_file_or_a_whole_folder() {
    let temp = TempProject::new()
        .with_file("a.txt", "")
        .with_file("build/out/x.o", "");
    delete(temp.path(), "a.txt").unwrap();
    delete(temp.path(), "build").unwrap();
    assert!(!temp.path().join("a.txt").exists());
    assert!(!temp.path().join("build").exists());
    assert_eq!(
        delete(temp.path(), "a.txt"),
        Err("a.txt isn't there any more.".to_owned())
    );
}

#[cfg(unix)]
#[test]
fn a_removal_the_system_refuses_says_why() {
    use std::os::unix::fs::PermissionsExt;
    let temp = TempProject::new().with_file("locked/a.txt", "");
    let locked = temp.path().join("locked");
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o555)).unwrap();
    let error = delete(temp.path(), "locked/a.txt").unwrap_err();
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(
        error.starts_with("Couldn't delete locked/a.txt: "),
        "{error}"
    );
}

#[cfg(unix)]
#[test]
fn a_folder_that_cannot_be_read_is_said_so() {
    use std::os::unix::fs::PermissionsExt;
    let temp = TempProject::new().with_dir("private");
    let private = temp.path().join("private");
    std::fs::set_permissions(&private, std::fs::Permissions::from_mode(0o000)).unwrap();
    let error = list(temp.path(), "private").unwrap_err();
    std::fs::set_permissions(&private, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(error.starts_with("Couldn't read private: "), "{error}");
}

#[test]
fn each_browse_command_names_its_path() {
    use crate::worker::BrowseCommand;
    let path = |command: BrowseCommand| command.path().to_owned();
    assert_eq!(path(BrowseCommand::List("src".to_owned())), "src");
    assert_eq!(path(BrowseCommand::Forget("src".to_owned())), "src");
    assert_eq!(path(BrowseCommand::Delete("a".to_owned())), "a");
    let create = BrowseCommand::Create {
        path: "b".to_owned(),
        folder: true,
    };
    assert_eq!(path(create), "b");
    let rename = BrowseCommand::Rename {
        from: "c".to_owned(),
        to: "d".to_owned(),
    };
    assert_eq!(path(rename), "c");
}
