//! The file browser's side of the service, called on the service directly:
//! listing, watching (by polling and by the OS's notifications), making,
//! renaming and deleting, and what is refused.

use std::path::Path;
use std::time::Instant;

use polywright_core::Command;
use polywright_core::project::{Entry, EntryKind};
use polywright_testkit::wait_until;

use super::*;
use crate::tests::support::{Rig, Unit};

/// A unit whose browser polls every few milliseconds.
fn polling() -> Unit {
    let unit = Rig::new(Vec::new()).unit();
    *lock(&unit.service.browser.poll) = Some(Duration::from_millis(5));
    unit
}

/// A unit whose browser never polls while a test runs, so only the
/// commands it's given list folders.
fn still() -> Unit {
    let unit = Rig::new(Vec::new()).unit();
    *lock(&unit.service.browser.poll) = Some(Duration::from_secs(3600));
    unit
}

fn root(unit: &Unit) -> &Path {
    &unit.service.project.root
}

fn browse(unit: &Unit, command: BrowseCommand) -> Vec<Event> {
    unit.service.browse(command);
    unit.link.drain()
}

fn list(dir: &str) -> BrowseCommand {
    BrowseCommand::List(dir.to_owned())
}

fn names(event: &Event) -> Vec<String> {
    match event {
        Event::Browse(BrowseEvent::Listed {
            listing: Ok(listing),
            ..
        }) => listing
            .entries
            .iter()
            .map(|entry| entry.name.clone())
            .collect(),
        other => panic!("not a listing: {other:?}"),
    }
}

/// The browser's events until one lists `dir` with `name` in it.
fn until_listed(unit: &Unit, dir: &str, name: &str) -> Vec<Event> {
    until_listed_while(unit, dir, name, &mut || {})
}

/// Like [`until_listed`], running `step` between checks.
fn until_listed_while(unit: &Unit, dir: &str, name: &str, step: &mut dyn FnMut()) -> Vec<Event> {
    let mut seen = Vec::new();
    wait_until("the folder to be listed again", &mut || {
        step();
        seen.extend(unit.link.drain());
        seen.iter().any(|event| {
            matches!(event, Event::Browse(BrowseEvent::Listed { dir: at, .. }) if at == dir)
                && names(event).iter().any(|have| have == name)
        })
    });
    seen
}

fn write(root: &Path, path: &str) {
    let file = root.join(path);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, "").unwrap();
}

#[test]
fn a_folder_is_listed_with_everything_in_it() {
    let unit = polling();
    write(root(&unit), "tools/main.rs");
    write(root(&unit), ".git/HEAD");
    let events = browse(&unit, list(""));
    let [event] = events.as_slice() else {
        panic!("{events:?}");
    };
    let names = names(event);
    for name in [".git", "tools"] {
        assert!(names.contains(&name.to_owned()), "{names:?}");
    }
    let events = browse(&unit, list("tools"));
    assert_eq!(
        events,
        [Event::Browse(BrowseEvent::Listed {
            dir: "tools".to_owned(),
            listing: Ok(Listing {
                entries: vec![Entry {
                    name: "main.rs".to_owned(),
                    kind: EntryKind::File,
                }],
                total: 1,
            }),
        })]
    );
}

#[test]
fn a_folder_that_cannot_be_listed_says_why_and_is_not_watched() {
    let unit = polling();
    assert_eq!(
        browse(&unit, list("../up")),
        [Event::Browse(BrowseEvent::Listed {
            dir: "../up".to_owned(),
            listing: Err("../up isn't inside the project.".to_owned()),
        })]
    );
    assert!(unit.service.browser.shared.all().is_empty());
    assert!(matches!(
        *lock(&unit.service.browser.watching),
        Watching::Idle
    ));
}

#[test]
fn an_open_folder_is_listed_again_when_it_changes_on_disk() {
    let unit = polling();
    browse(&unit, list(""));
    write(root(&unit), "appeared.txt");
    until_listed(&unit, "", "appeared.txt");
    // Nothing new is no news.
    std::thread::sleep(Duration::from_millis(40));
    assert_eq!(unit.link.drain(), []);
}

#[test]
fn the_os_watches_each_open_folder() {
    let unit = Rig::new(Vec::new()).unit();
    write(root(&unit), "src/lib.rs");
    browse(&unit, list(""));
    browse(&unit, list("src"));
    assert!(matches!(
        *lock(&unit.service.browser.watching),
        Watching::Notify(_)
    ));
    // A folder that can't be watched is still listed.
    unit.service.browser.watch("gone");
    browse(&unit, BrowseCommand::Forget(String::new()));
    browse(&unit, BrowseCommand::Forget("src".to_owned()));
    assert!(unit.service.browser.shared.all().is_empty());
    unit.service.browser.stop();
    assert!(matches!(
        *lock(&unit.service.browser.watching),
        Watching::Idle
    ));
}

/// What a watcher reports when `paths` (relative to the project) changed.
fn changed(unit: &Unit, paths: &[&str]) -> notify::Result<notify::Event> {
    let real = &unit.service.browser.shared.real;
    let event = notify::Event::new(notify::EventKind::Any);
    Ok(paths
        .iter()
        .fold(event, |event, path| event.add_path(real.join(path))))
}

#[test]
fn what_the_os_reports_settles_then_its_folders_are_listed_again() {
    let unit = still();
    write(root(&unit), "src/lib.rs");
    browse(&unit, list("src"));
    let mut kept = None;
    let shared = Arc::clone(&unit.service.browser.shared);
    settled(shared, |report| {
        kept = Some(report);
        Ok(())
    })
    .unwrap();
    let mut report = kept.expect("the watcher was made");
    write(root(&unit), "src/new.rs");
    let started = Instant::now();
    report(changed(&unit, &["src/new.rs"]));
    until_listed(&unit, "src", "new.rs");
    assert!(started.elapsed() >= SETTLE, "it settled first");
    // An error the OS reports names nothing to list again.
    report(Err(notify::Error::generic("lost track")));
    std::thread::sleep(SETTLE * 2);
    assert_eq!(unit.link.drain(), []);
    // A folder that went is sent with why, and no longer watched.
    std::fs::remove_dir_all(root(&unit).join("src")).unwrap();
    report(changed(&unit, &["src"]));
    let mut seen = Vec::new();
    wait_until("the folder's removal", &mut || {
        seen.extend(unit.link.drain());
        seen.iter().any(|event| {
            matches!(
                event,
                Event::Browse(BrowseEvent::Listed { dir, listing: Err(_) }) if dir == "src"
            )
        })
    });
    assert!(unit.service.browser.shared.all().is_empty());
    // The settling thread ends with the report.
    drop(report);
}

#[test]
fn where_the_os_gives_no_notifications_the_browser_polls() {
    let unit = Rig::new(Vec::new()).unit();
    *lock(&unit.service.browser.starter) = |_| Err(notify::Error::generic("no notifications here"));
    browse(&unit, list(""));
    assert!(matches!(
        *lock(&unit.service.browser.watching),
        Watching::Polling
    ));
    let started = Instant::now();
    write(root(&unit), "slow.txt");
    until_listed(&unit, "", "slow.txt");
    assert!(started.elapsed() >= Duration::from_millis(100));
    unit.service.browser.stop();
}

#[test]
fn notifications_outside_the_project_are_ignored() {
    let unit = polling();
    let shared = &unit.service.browser.shared;
    notified(shared, &["/elsewhere/x".into()]);
    assert_eq!(unit.link.drain(), []);
    assert_eq!(
        relative(Path::new("/a"), Path::new("/a")),
        Some(String::new())
    );
    assert_eq!(
        relative(Path::new("/a"), Path::new("/a/b/c")),
        Some("b/c".to_owned())
    );
    assert_eq!(relative(Path::new("/a"), Path::new("/b")), None);
}

#[test]
fn a_forgotten_folder_is_no_longer_watched() {
    let unit = polling();
    write(root(&unit), "docs/a.md");
    browse(&unit, list("docs"));
    browse(&unit, BrowseCommand::Forget("docs".to_owned()));
    assert!(unit.service.browser.shared.all().is_empty());
    write(root(&unit), "docs/b.md");
    std::thread::sleep(Duration::from_millis(40));
    assert_eq!(unit.link.drain(), []);
}

#[test]
fn files_and_folders_are_made_and_their_folder_listed_again() {
    let unit = still();
    browse(&unit, list(""));
    let create = |path: &str, folder| BrowseCommand::Create {
        path: path.to_owned(),
        folder,
    };
    let events = browse(&unit, create("notes.md", false));
    assert_eq!(
        events[0],
        Event::Browse(BrowseEvent::Created {
            path: "notes.md".to_owned(),
            folder: false,
        })
    );
    assert!(names(&events[1]).contains(&"notes.md".to_owned()));
    let events = browse(&unit, create("drafts", true));
    assert!(root(&unit).join("drafts").is_dir());
    assert_eq!(events.len(), 2, "{events:?}");
    assert_eq!(
        browse(&unit, create(".git/hooks", true)),
        [Event::Browse(BrowseEvent::Refused {
            path: ".git/hooks".to_owned(),
            message: ".git/hooks is inside .git, which belongs to version control.".to_owned(),
        })]
    );
}

#[test]
fn a_folder_listed_again_with_the_same_entries_is_not_sent_again() {
    let unit = still();
    browse(&unit, list(""));
    let shared = Arc::clone(&unit.service.browser.shared);
    shared.refresh(vec![String::new()]);
    assert_eq!(unit.link.drain(), []);
    assert_eq!(shared.all(), [String::new()]);
    // Changed, the same call sends it.
    write(root(&unit), "new.md");
    shared.refresh(vec![String::new()]);
    let events = unit.link.drain();
    assert_eq!(events.len(), 1, "{events:?}");
    assert!(matches!(&events[0], Event::Browse(BrowseEvent::Listed { dir, .. }) if dir.is_empty()));
    assert!(names(&events[0]).contains(&"new.md".to_owned()));
}

#[test]
fn a_rename_lists_both_folders_and_forgets_what_moved() {
    let unit = still();
    write(root(&unit), "src/ui/app.rs");
    write(root(&unit), "lib/x.rs");
    browse(&unit, list(""));
    browse(&unit, list("src"));
    browse(&unit, list("src/ui"));
    browse(&unit, list("lib"));
    let rename = |from: &str, to: &str| BrowseCommand::Rename {
        from: from.to_owned(),
        to: to.to_owned(),
    };
    let events = browse(&unit, rename("src/ui", "lib/ui"));
    assert_eq!(
        events[0],
        Event::Browse(BrowseEvent::Renamed {
            from: "src/ui".to_owned(),
            to: "lib/ui".to_owned(),
        })
    );
    assert_eq!(events.len(), 3, "{events:?}");
    assert_eq!(unit.service.browser.shared.all(), ["", "lib", "src"]);
    let events = browse(&unit, rename("lib/x.rs", "lib/ui"));
    assert_eq!(
        events,
        [Event::Browse(BrowseEvent::Refused {
            path: "lib/x.rs".to_owned(),
            message: "There's already something called ui there.".to_owned(),
        })]
    );
}

#[test]
fn a_deletion_forgets_what_went_with_it() {
    let unit = still();
    write(root(&unit), "build/out/a.o");
    browse(&unit, list(""));
    browse(&unit, list("build"));
    browse(&unit, list("build/out"));
    let events = browse(&unit, BrowseCommand::Delete("build".to_owned()));
    assert_eq!(
        events[0],
        Event::Browse(BrowseEvent::Deleted("build".to_owned()))
    );
    assert!(!names(&events[1]).contains(&"build".to_owned()));
    assert_eq!(unit.service.browser.shared.all(), [""]);
    let events = browse(&unit, BrowseCommand::Delete("build".to_owned()));
    assert_eq!(
        events,
        [Event::Browse(BrowseEvent::Refused {
            path: "build".to_owned(),
            message: "build isn't there any more.".to_owned(),
        })]
    );
}

#[test]
fn closing_the_service_stops_the_browser() {
    let unit = polling();
    browse(&unit, list(""));
    unit.service.close();
    assert!(!unit.service.browser.shared.live.load(Ordering::SeqCst));
    write(root(&unit), "late.txt");
    std::thread::sleep(Duration::from_millis(40));
    let late = unit
        .link
        .drain()
        .into_iter()
        .any(|event| matches!(event, Event::Browse(BrowseEvent::Listed { .. })));
    assert!(!late);
}

#[test]
fn the_service_routes_the_browsers_commands() {
    let unit = polling();
    unit.service.handle(Command::Browse(list("")));
    assert_eq!(unit.events().len(), 1);
}
