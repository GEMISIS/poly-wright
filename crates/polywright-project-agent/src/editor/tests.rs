//! The editor's files, called on the service directly: opening, saving,
//! comparing, the watcher, and the tasks it credits.

use std::path::Path;
use std::sync::atomic::Ordering;

use polywright_core::clock::Timestamp;
use polywright_core::task::{ChangedFile, FileChange, TaskResult};
use polywright_core::{TaskId, TaskStatus};
use polywright_testkit::wait_until;

use super::*;
use crate::tests::support::{Rig, Unit};

fn unit() -> Unit {
    Rig::new(Vec::new()).unit()
}

fn write(root: &Path, path: &str, text: &str) {
    let file = root.join(path);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, text).unwrap();
}

fn text(text: &str) -> FileContent {
    FileContent::Text(text.to_owned())
}

fn opened(path: &str, content: FileContent) -> Event {
    Event::FileOpened {
        path: path.to_owned(),
        content,
    }
}

fn changed(path: &str, content: FileContent, by: Option<&str>) -> Event {
    Event::FileChanged {
        path: path.to_owned(),
        content,
        by: by.map(str::to_owned),
    }
}

fn refused(path: &str, message: String) -> Event {
    Event::Refused {
        subject: Subject::File(path.to_owned()),
        message,
    }
}

/// A look's events.
fn look(unit: &Unit) -> Vec<Event> {
    unit.service.look_at_files();
    unit.events()
}

fn task(title: &str, paths: &[&str], disposition: TaskDisposition) -> TaskRecord {
    TaskRecord {
        id: TaskId("task_1".to_owned()),
        conversation: None,
        specialist: "coder".to_owned(),
        title: title.to_owned(),
        instructions: "Do it".to_owned(),
        constraints: Vec::new(),
        workdir: "/tmp/task".into(),
        branch: None,
        base: None,
        created_at: Timestamp::now(),
        status: TaskStatus::Succeeded,
        run_id: None,
        result: Some(TaskResult {
            changed_files: paths
                .iter()
                .map(|path| ChangedFile {
                    path: (*path).to_owned(),
                    change: FileChange::Modified,
                })
                .collect(),
            ..TaskResult::default()
        }),
        disposition,
        sub_agents: 0,
        auto_approved: Vec::new(),
        landing: None,
        resolves: None,
        ambiguous: false,
        runs_as: None,
        inputs: Default::default(),
        refused: Default::default(),
        never_launched: false,
    }
}

#[test]
fn a_file_opens_as_it_is_read_and_one_that_is_not_there_is_refused() {
    let unit = unit();
    unit.service.open_file("src/app.js".to_owned());
    unit.service.open_file("src/gone.js".to_owned());
    unit.service.open_file(".git/config".to_owned());
    assert_eq!(
        unit.events(),
        [
            opened("src/app.js", text("const accent = 'red';\n")),
            refused("src/gone.js", not_there("src/gone.js")),
            refused(
                ".git/config",
                ".git/config is inside .git, which belongs to version control.".to_owned()
            ),
        ]
    );
}

#[test]
fn a_save_writes_the_file_and_echoes_what_it_saved() {
    let unit = unit();
    let root = unit.rig.project.root.clone();
    write(&root, "win.txt", "one\r\ntwo\r\n");
    unit.service.open_file("win.txt".to_owned());
    unit.service.save_file(
        "win.txt".to_owned(),
        "one\nthree\n".to_owned(),
        "one\ntwo\n",
    );
    let events = unit.events();
    assert_eq!(
        events[1],
        Event::FileSaved {
            path: "win.txt".to_owned(),
            text: "one\nthree\n".to_owned()
        }
    );
    assert_eq!(
        std::fs::read_to_string(root.join("win.txt")).unwrap(),
        "one\r\nthree\r\n",
        "its own line ends"
    );
    assert_eq!(look(&unit), [], "its own save is no news");
}

#[test]
fn a_file_that_is_not_open_saves_with_the_line_ends_it_has() {
    let unit = unit();
    let root = unit.rig.project.root.clone();
    write(&root, "win.txt", "a\r\n");
    unit.service
        .save_file("win.txt".to_owned(), "b\n".to_owned(), "a\n");
    unit.service
        .save_file("made.txt".to_owned(), "new\n".to_owned(), "");
    assert_eq!(unit.events().len(), 2);
    assert_eq!(
        std::fs::read_to_string(root.join("win.txt")).unwrap(),
        "b\r\n"
    );
    assert_eq!(
        std::fs::read_to_string(root.join("made.txt")).unwrap(),
        "new\n"
    );
}

#[test]
fn a_save_over_a_newer_version_is_held_back_and_the_newer_version_shown() {
    let unit = unit();
    let root = unit.rig.project.root.clone();
    unit.service.open_file("src/app.js".to_owned());
    write(&root, "src/app.js", "const accent = 'blue';\n");
    unit.service.save_file(
        "src/app.js".to_owned(),
        "mine\n".to_owned(),
        "const accent = 'red';\n",
    );
    let events = unit.events();
    assert_eq!(
        events[1..],
        [
            changed("src/app.js", text("const accent = 'blue';\n"), None),
            refused("src/app.js", changed_since("src/app.js")),
        ]
    );
    assert_eq!(
        std::fs::read_to_string(root.join("src/app.js")).unwrap(),
        "const accent = 'blue';\n"
    );
    std::fs::write(root.join("src/app.js"), [0_u8, 1, 2]).unwrap();
    unit.service
        .save_file("src/app.js".to_owned(), "mine\n".to_owned(), "x");
    assert_eq!(
        unit.events(),
        [
            changed("src/app.js", FileContent::Binary { size: 3 }, None),
            refused("src/app.js", changed_since("src/app.js")),
        ]
    );
}

#[test]
fn a_save_that_cannot_happen_says_why() {
    let unit = unit();
    unit.service
        .save_file("../out.txt".to_owned(), "x".to_owned(), "");
    assert_eq!(
        unit.events(),
        [refused(
            "../out.txt",
            "../out.txt isn't a file inside the project.".to_owned()
        )]
    );
}

#[cfg(unix)]
#[test]
fn a_save_the_disk_refuses_says_why() {
    use std::os::unix::fs::PermissionsExt;
    let unit = unit();
    let root = unit.rig.project.root.clone();
    write(&root, "ro/a.txt", "a");
    let mode = |mode| std::fs::Permissions::from_mode(mode);
    std::fs::set_permissions(root.join("ro"), mode(0o555)).unwrap();
    unit.service
        .save_file("ro/a.txt".to_owned(), "b".to_owned(), "a");
    let events = unit.events();
    std::fs::set_permissions(root.join("ro"), mode(0o755)).unwrap();
    let Event::Refused { message, .. } = &events[0] else {
        panic!("{events:?}");
    };
    assert!(message.starts_with("Couldn't save ro/a.txt: "), "{message}");
}

#[test]
fn a_picture_redrawn_at_the_same_size_is_news() {
    let unit = unit();
    let root = unit.rig.project.root.clone();
    let file = root.join("art/hero.png");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, [0x89, b'P', 0, 1]).unwrap();
    unit.service.open_file("art/hero.png".to_owned());
    unit.events();
    std::fs::write(&file, [0x89, b'P', 0, 2]).unwrap();
    std::fs::File::options()
        .write(true)
        .open(&file)
        .unwrap()
        .set_modified(std::time::SystemTime::UNIX_EPOCH)
        .unwrap();
    let picture = FileContent::Media {
        size: 4,
        media: polywright_core::project_file::MediaKind::Picture,
    };
    let told: Vec<Event> = look(&unit)
        .into_iter()
        .filter(|event| matches!(event, Event::FileChanged { .. }))
        .collect();
    assert_eq!(told, [changed("art/hero.png", picture, None)]);
}

#[test]
fn a_model_change_says_again_whose_part_each_open_media_file_is() {
    let unit = unit();
    let root = unit.rig.project.root.clone();
    let file = root.join("art/hero.png");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, [0x89, b'P', 0, 1]).unwrap();
    unit.service.open_file("art/hero.png".to_owned());
    unit.service.open_file("src/app.js".to_owned());
    wait_until("the first owner", &mut || {
        unit.events()
            .iter()
            .any(|event| matches!(event, Event::FileOwner { .. }))
    });
    unit.service.emit_model();
    let owners: Vec<Event> = unit
        .events()
        .into_iter()
        .filter(|event| matches!(event, Event::FileOwner { .. }))
        .collect();
    let none = Event::FileOwner {
        path: "art/hero.png".to_owned(),
        part: None,
    };
    assert_eq!(owners, [none], "the text file has no owner line");
}

#[test]
fn a_look_tells_the_editor_only_what_changed() {
    let unit = unit();
    let root = unit.rig.project.root.clone();
    unit.service.open_file("src/app.js".to_owned());
    unit.events();
    assert_eq!(look(&unit), [], "nothing changed");
    write(&root, "src/app.js", "const accent = 'green';\n");
    assert_eq!(
        look(&unit),
        [changed(
            "src/app.js",
            text("const accent = 'green';\n"),
            None
        )]
    );
    // Written again with the same text: the stamp moves, the text doesn't.
    write(&root, "src/app.js", "x");
    write(&root, "src/app.js", "const accent = 'green';\n");
    let filetime = std::fs::File::options()
        .write(true)
        .open(root.join("src/app.js"))
        .unwrap();
    filetime
        .set_modified(std::time::SystemTime::UNIX_EPOCH)
        .unwrap();
    assert_eq!(look(&unit), []);
    std::fs::remove_file(root.join("src/app.js")).unwrap();
    std::fs::create_dir(root.join("src/app.js")).unwrap();
    assert_eq!(look(&unit), [], "a folder now: nothing to show");
    std::fs::remove_dir(root.join("src/app.js")).unwrap();
    assert_eq!(
        look(&unit),
        [changed("src/app.js", FileContent::Missing, None)]
    );
    unit.service.close_file("src/app.js");
    write(&root, "src/app.js", "back");
    assert_eq!(look(&unit), [], "closed files aren't watched");
}

#[test]
fn a_change_a_task_landed_is_credited_to_it() {
    let unit = unit();
    let root = unit.rig.project.root.clone();
    unit.service.open_file("src/app.js".to_owned());
    unit.service.emit(Event::TaskUpdated(Box::new(task(
        "Pending",
        &["src/app.js"],
        TaskDisposition::Pending,
    ))));
    unit.service.emit(Event::ProjectStateReady);
    unit.events();
    write(&root, "src/app.js", "pending\n");
    assert_eq!(
        look(&unit),
        [changed("src/app.js", text("pending\n"), None)],
        "a task whose changes wait isn't credited"
    );
    unit.service.emit(Event::TaskUpdated(Box::new(task(
        "Add auth",
        &["src/app.js"],
        TaskDisposition::Applied,
    ))));
    unit.events();
    write(&root, "src/app.js", "landed\n");
    assert_eq!(
        look(&unit),
        [changed("src/app.js", text("landed\n"), Some("Add auth"))]
    );
    // A landing credits the files that landed, as the lander says.
    let mut landed = task("Fix auth", &["src/other.js"], TaskDisposition::Landed);
    landed.landing = Some(polywright_core::task::TaskLanding {
        files: vec!["src/app.js".to_owned()],
        ..polywright_core::task::TaskLanding::default()
    });
    unit.service.emit(Event::TaskUpdated(Box::new(landed)));
    unit.events();
    write(&root, "src/app.js", "fixed\n");
    assert_eq!(
        look(&unit),
        [changed("src/app.js", text("fixed\n"), Some("Fix auth"))]
    );
}

#[test]
fn only_a_task_whose_changes_reached_the_project_landed() {
    for reached in [
        TaskDisposition::Landed,
        TaskDisposition::Resolving,
        TaskDisposition::NeedsYou,
        TaskDisposition::Applied,
    ] {
        assert!(landed(&task("A", &[], reached)), "{reached:?}");
    }
    for not in [
        TaskDisposition::Pending,
        TaskDisposition::Discarded,
        TaskDisposition::Undone,
    ] {
        assert!(!landed(&task("A", &[], not)), "{not:?}");
    }
    // A failed task the user landed anyway did reach it.
    let anyway = TaskRecord {
        status: TaskStatus::Failed {
            message: "tests fail".to_owned(),
        },
        ..task("A", &[], TaskDisposition::Landed)
    };
    assert!(landed(&anyway));
}

#[test]
fn a_comparison_is_a_unified_diff_from_mine_to_theirs() {
    let unit = unit();
    unit.service
        .compare_file("a.txt".to_owned(), "one\ntwo\n", "one\nthree\n");
    let events = unit.events();
    let [Event::FileCompared { path, diff }] = events.as_slice() else {
        panic!("{events:?}");
    };
    assert_eq!(path, "a.txt");
    assert!(diff.starts_with("diff --git a/a.txt b/a.txt\n"), "{diff}");
    assert!(diff.contains("-two\n+three\n"), "{diff}");
}

#[test]
fn the_watcher_looks_until_polywright_closes() {
    let unit = unit();
    let root = unit.rig.project.root.clone();
    unit.service.editor.poll_ms.store(5, Ordering::SeqCst);
    unit.service.open_file("src/app.js".to_owned());
    unit.service.open_file("index.html".to_owned());
    let mut seen = Vec::new();
    write(&root, "src/app.js", "watched\n");
    wait_until("the watcher to see the change", &mut || {
        seen.extend(unit.link.drain());
        seen.contains(&changed("src/app.js", text("watched\n"), None))
    });
    unit.service.closing.store(true, Ordering::SeqCst);
    // Wait for the watcher itself to end, not for a while.
    wait_until("the watcher to stop", &mut || {
        lock(&unit.service.editor.watcher)
            .as_ref()
            .is_some_and(tokio::task::JoinHandle::is_finished)
    });
    unit.link.drain();
    write(&root, "src/app.js", "after closing\n");
    assert_eq!(unit.link.drain(), [], "the watcher stopped");
}

#[test]
fn the_agent_reads_which_part_of_which_file_a_message_is_about() {
    assert_eq!(with_file("Why?", None), "Why?");
    let whole = FileContext::whole("README.md");
    assert_eq!(
        with_file("Summarize it", Some(&whole)),
        "About `README.md` (open in the editor; [file_refs] → ### [README.md]):\n\nSummarize it"
    );
    let one = FileContext::selected("src/a.rs", (4, 4), "let a = 1;\n");
    assert_eq!(
        with_file("Why?", Some(&one)),
        "About `src/a.rs`, line 4 (selected in the editor; the selection is in [file_refs] → \
         ### [src/a.rs:4-4]):\n\nWhy?"
    );
    let fenced = FileContext::selected("README.md", (2, 5), "```sh\nls\n```");
    assert_eq!(
        with_file("Fix it", Some(&fenced)),
        "About `README.md`, lines 2-5 (selected in the editor; the selection is in \
         [file_refs] → ### [README.md:2-5]):\n\nFix it"
    );
}
