//! The nav's file browser: folders listed only as they open and watched
//! while they show, files opening in the editor, what changes on disk
//! showing by itself, the filter, the menus, making, renaming and deleting
//! (once confirmed), the keyboard, following the editor, and the divider
//! between the pages and the files, remembered.

use eframe::App as _;
use eframe::egui::{self, Key, Modifiers, OutputCommand, accesskit::Role};
use egui_kittest::kittest::{NodeT, Queryable};
use polywright_core::conversation::FileContext;
use polywright_core::launcher::LauncherCommand;
use polywright_core::project_dir::Listing;
use polywright_core::worker::{BrowseCommand, BrowseEvent};
use polywright_core::{Entry, EntryKind, Event};
use polywright_testkit::{FakeStorage, tracing_guard};

use super::{ROOT, Rig, Setup};
use crate::prefs::PREFS_KEY;
use crate::screens::Screen;
use crate::screens::project::drawer::CLOSE;
use crate::screens::project::files::edit::{
    ASK, COPY_PATH, COPY_RELATIVE, DELETE, DELETE_BUTTON, NEW_FILE, NEW_FOLDER, RENAME,
};
use crate::screens::project::files::{FILTER, LOADING, NEW, NO_MATCH, PROJECT_FILES, TREE};
use crate::screens::project::nav::RESIZE_FILES;
use crate::views::Page;

fn list(dir: &str) -> BrowseCommand {
    BrowseCommand::List(dir.to_owned())
}

fn forget(dir: &str) -> BrowseCommand {
    BrowseCommand::Forget(dir.to_owned())
}

/// `dir` listed with the folders `dirs` and the files `files`.
fn listed(dir: &str, dirs: &[&str], files: &[&str]) -> Event {
    let entry = |name: &&str, kind| Entry {
        name: (*name).to_owned(),
        kind,
    };
    let entries: Vec<Entry> = dirs
        .iter()
        .map(|name| entry(name, EntryKind::Dir))
        .chain(files.iter().map(|name| entry(name, EntryKind::File)))
        .collect();
    let total = entries.len();
    Event::Browse(BrowseEvent::Listed {
        dir: dir.to_owned(),
        listing: Ok(Listing { entries, total }),
    })
}

/// A loaded rig, the drawer closed, its root listed with `src`, `.git`,
/// `README.md` and `notes.txt`.
fn rig() -> Rig {
    let mut rig = Rig::new().loaded();
    rig.click(CLOSE);
    assert_eq!(rig.browse_commands(), [list("")]);
    rig.emit(listed("", &[".git", "src"], &["README.md", "notes.txt"]));
    rig.harness.run();
    rig.commands();
    rig
}

/// The tree row called `label`.
fn row<'a>(rig: &'a Rig, label: &'a str) -> egui_kittest::Node<'a> {
    rig.harness.get_by_role_and_label(Role::TreeItem, label)
}

fn has_row(rig: &Rig, label: &str) -> bool {
    rig.harness
        .query_by_role_and_label(Role::TreeItem, label)
        .is_some()
}

/// Click the tree row `label`.
fn click_row(rig: &mut Rig, label: &str) {
    row(rig, label).click();
    rig.harness.run();
}

/// Open the tree row `label`'s menu.
fn right_click(rig: &mut Rig, label: &str) {
    row(rig, label).click_secondary();
    rig.harness.run();
}

/// The project screen, to change.
fn screen(rig: &mut Rig) -> &mut crate::screens::project::ProjectScreen {
    match &mut rig.harness.state_mut().screen {
        Screen::Project(project) => project,
        Screen::Start(_) => panic!("no project is open"),
    }
}

/// `src` opened and listed with `main.rs` and `ui/`.
fn with_src(rig: &mut Rig) {
    click_row(rig, "src");
    assert_eq!(rig.browse_commands(), [list("src")]);
    rig.emit(listed("src", &["ui"], &["main.rs"]));
    rig.harness.run();
}

/// Press and let go of the pointer at `at`.
fn click_at(rig: &mut Rig, at: egui::Pos2) {
    rig.harness.hover_at(at);
    rig.harness.step();
    rig.harness.drag_at(at);
    rig.harness.step();
    rig.harness.drop_at(at);
    rig.harness.run();
}

/// The selected file or folder.
fn selected(rig: &Rig) -> Option<String> {
    rig.project_screen().ui_state.files.selected.clone()
}

/// What the last frame copied.
fn copied(rig: &Rig) -> Vec<String> {
    rig.harness
        .output()
        .platform_output
        .commands
        .iter()
        .filter_map(|command| match command {
            OutputCommand::CopyText(text) => Some(text.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn the_root_is_listed_at_once_and_a_folder_only_when_it_opens() {
    let _trace = tracing_guard();
    let mut rig = Rig::new().loaded();
    rig.click(CLOSE);
    assert!(rig.has_label(PROJECT_FILES));
    assert!(rig.has_label(LOADING));
    assert_eq!(rig.browse_commands(), [list("")]);
    rig.emit(listed(
        "",
        &[".git", "node_modules", "src"],
        &[".env", "README.md"],
    ));
    rig.harness.run();
    for name in [".git", "node_modules", "src", ".env", "README.md"] {
        assert!(has_row(&rig, name), "{name}");
    }
    assert!(
        rig.browse_commands().is_empty(),
        "nothing else is listed yet"
    );
    click_row(&mut rig, "src");
    assert_eq!(rig.browse_commands(), [list("src")]);
    assert!(rig.has_label(LOADING));
    rig.emit(listed("src", &[], &["main.rs"]));
    rig.harness.run();
    assert!(has_row(&rig, "main.rs"));
    assert!(!rig.has_label(LOADING));
    // Closing it stops the watch; the listing is kept for next time.
    click_row(&mut rig, "src");
    assert_eq!(rig.browse_commands(), [forget("src")]);
    assert!(!has_row(&rig, "main.rs"));
    click_row(&mut rig, "src");
    assert_eq!(rig.browse_commands(), [list("src")]);
    assert!(has_row(&rig, "main.rs"), "shown while listed again");
    assert!(rig.commands().is_empty());
}

#[test]
fn what_changes_on_disk_shows_by_itself() {
    let _trace = tracing_guard();
    let mut rig = rig();
    assert!(!has_row(&rig, "new.txt"));
    rig.emit(listed("", &["src"], &["new.txt", "README.md"]));
    rig.harness.run();
    assert!(has_row(&rig, "new.txt"));
    assert!(!has_row(&rig, "notes.txt"));
}

#[test]
fn a_click_opens_a_file_in_the_editor_and_the_selection_follows_it() {
    let _trace = tracing_guard();
    let mut rig = rig();
    click_row(&mut rig, "README.md");
    assert_eq!(
        rig.project_screen().ui_state.page,
        Page::File("README.md".to_owned())
    );
    assert_eq!(selected(&rig).as_deref(), Some("README.md"));
    // A file opened from elsewhere is selected, its folders opened.
    screen(&mut rig).ui_state.open_file("src/ui/app.rs");
    rig.harness.run();
    assert_eq!(rig.browse_commands(), [list("src")]);
    rig.emit(listed("src", &["ui"], &["main.rs"]));
    rig.harness.run();
    assert_eq!(rig.browse_commands(), [list("src/ui")]);
    rig.emit(listed("src/ui", &[], &["app.rs"]));
    rig.harness.run();
    assert_eq!(selected(&rig).as_deref(), Some("src/ui/app.rs"));
}

#[test]
fn a_folder_that_cant_be_listed_says_why_and_is_tried_again_when_reopened() {
    let _trace = tracing_guard();
    let mut rig = rig();
    click_row(&mut rig, "src");
    rig.browse_commands();
    rig.emit(Event::Browse(BrowseEvent::Listed {
        dir: "src".to_owned(),
        listing: Err("src leads outside the project.".to_owned()),
    }));
    rig.harness.run();
    assert!(rig.has_label("src leads outside the project."));
    assert!(
        rig.browse_commands().is_empty(),
        "not asked again and again"
    );
    click_row(&mut rig, "src");
    click_row(&mut rig, "src");
    assert_eq!(rig.browse_commands(), [list("src")]);
}

#[test]
fn a_huge_folder_says_how_many_more_it_has() {
    let _trace = tracing_guard();
    let mut rig = rig();
    rig.emit(Event::Browse(BrowseEvent::Listed {
        dir: String::new(),
        listing: Ok(Listing {
            entries: vec![Entry {
                name: "a.txt".to_owned(),
                kind: EntryKind::File,
            }],
            total: 5_001,
        }),
    }));
    rig.harness.run();
    assert!(rig.has_label("5000 more not shown"));
}

#[test]
fn the_filter_shows_the_matches_with_their_folders() {
    let _trace = tracing_guard();
    let mut rig = rig();
    with_src(&mut rig);
    click_row(&mut rig, "src");
    rig.click(FILTER);
    rig.harness.run();
    rig.type_into(Role::TextInput, FILTER, "MAIN");
    rig.harness.run();
    assert!(has_row(&rig, "src"), "the folder it is in");
    assert!(has_row(&rig, "main.rs"));
    assert!(!has_row(&rig, "README.md"));
    assert!(!has_row(&rig, "ui"));
    rig.type_into(Role::TextInput, FILTER, "zzz");
    assert!(rig.has_label(NO_MATCH));
    rig.harness.key_press(Key::Escape);
    rig.harness.run();
    assert!(!rig.has_label(NO_MATCH));
    assert!(has_row(&rig, "README.md"));
    assert!(!has_row(&rig, "main.rs"), "src is closed again");
    // The toggle hides it too.
    rig.click(FILTER);
    rig.type_into(Role::TextInput, FILTER, "notes");
    assert!(!has_row(&rig, "README.md"));
    rig.click(FILTER);
    rig.harness.run();
    assert!(has_row(&rig, "README.md"));
}

#[test]
fn a_files_menu_copies_reveals_and_asks_the_agent() {
    let _trace = tracing_guard();
    let mut rig = rig();
    right_click(&mut rig, "README.md");
    for item in [
        NEW_FILE,
        NEW_FOLDER,
        "Show in Files",
        COPY_PATH,
        COPY_RELATIVE,
        ASK,
        RENAME,
        DELETE,
    ] {
        assert!(rig.has_label(item), "{item}");
    }
    rig.control(COPY_PATH).click();
    rig.harness.step();
    assert_eq!(copied(&rig), [format!("{ROOT}/README.md")]);
    right_click(&mut rig, "README.md");
    rig.control(COPY_RELATIVE).click();
    rig.harness.step();
    assert_eq!(copied(&rig), ["README.md"]);
    rig.launched_all();
    right_click(&mut rig, "README.md");
    rig.click("Show in Files");
    rig.harness.run();
    assert_eq!(
        rig.launched_all(),
        [LauncherCommand::Reveal(
            std::path::PathBuf::from(ROOT).join("README.md")
        )]
    );
    right_click(&mut rig, "README.md");
    rig.click(ASK);
    let state = &rig.project_screen().ui_state;
    assert_eq!(state.attached, Some(FileContext::whole("README.md")));
    assert!(state.drawer_open);
}

#[test]
fn a_folders_menu_has_no_ask_and_nothing_changes_inside_git() {
    let _trace = tracing_guard();
    let mut rig = rig();
    right_click(&mut rig, "src");
    assert!(!rig.has_label(ASK));
    rig.harness.key_press(Key::Escape);
    rig.harness.run();
    right_click(&mut rig, ".git");
    assert!(rig.control(RENAME).accesskit_node().is_disabled());
    assert!(rig.control(DELETE).accesskit_node().is_disabled());
    assert!(rig.control(NEW_FILE).accesskit_node().is_disabled());
}

#[test]
fn a_new_file_is_named_in_place_made_and_opened() {
    let _trace = tracing_guard();
    let mut rig = rig();
    with_src(&mut rig);
    right_click(&mut rig, "main.rs");
    rig.click(NEW_FILE);
    rig.harness.run();
    rig.type_into(Role::TextInput, "New file name", "lib.rs");
    rig.harness.key_press(Key::Enter);
    rig.harness.run();
    assert_eq!(
        rig.browse_commands(),
        [BrowseCommand::Create {
            path: "src/lib.rs".to_owned(),
            folder: false,
        }]
    );
    rig.emit(Event::Browse(BrowseEvent::Created {
        path: "src/lib.rs".to_owned(),
        folder: false,
    }));
    rig.emit(listed("src", &["ui"], &["lib.rs", "main.rs"]));
    rig.harness.run();
    assert_eq!(
        rig.project_screen().ui_state.page,
        Page::File("src/lib.rs".to_owned())
    );
    assert_eq!(selected(&rig).as_deref(), Some("src/lib.rs"));
}

#[test]
fn a_new_folder_comes_from_the_header_and_escape_gives_it_up() {
    let _trace = tracing_guard();
    let mut rig = rig();
    rig.click(NEW);
    rig.click(NEW_FOLDER);
    rig.harness.run();
    rig.type_into(Role::TextInput, "New folder name", "docs");
    rig.harness.key_press(Key::Escape);
    rig.harness.run();
    assert!(rig.browse_commands().is_empty());
    assert!(rig.harness.query_by_label("New folder name").is_none());
    // From the rows' background too, at the top.
    rig.harness
        .get_by_role_and_label(Role::Tree, TREE)
        .click_secondary();
    rig.harness.run();
    rig.click(NEW_FOLDER);
    rig.harness.run();
    rig.type_into(Role::TextInput, "New folder name", "docs");
    rig.harness.key_press(Key::Enter);
    rig.harness.run();
    assert_eq!(
        rig.browse_commands(),
        [BrowseCommand::Create {
            path: "docs".to_owned(),
            folder: true,
        }]
    );
    rig.emit(Event::Browse(BrowseEvent::Created {
        path: "docs".to_owned(),
        folder: true,
    }));
    rig.harness.run();
    assert_eq!(
        rig.project_screen().ui_state.files.selected.as_deref(),
        Some("docs")
    );
}

#[test]
fn a_bad_name_is_said_and_nothing_is_sent() {
    let _trace = tracing_guard();
    let mut rig = rig();
    rig.click(NEW);
    rig.click(NEW_FILE);
    rig.harness.run();
    rig.type_into(Role::TextInput, "New file name", "a/b");
    rig.harness.key_press(Key::Enter);
    rig.harness.run();
    assert!(rig.browse_commands().is_empty());
    assert!(rig.has_label("A name can't contain / or \\."));
}

#[test]
fn a_rename_happens_in_place_and_the_selection_and_editor_follow() {
    let _trace = tracing_guard();
    let mut rig = rig();
    click_row(&mut rig, "README.md");
    right_click(&mut rig, "README.md");
    rig.click(RENAME);
    rig.harness.run();
    let field = rig
        .harness
        .get_by_role_and_label(Role::TextInput, "Rename README.md");
    assert_eq!(field.value().as_deref(), Some("README.md"));
    rig.harness.key_press_modifiers(Modifiers::COMMAND, Key::A);
    rig.type_into(Role::TextInput, "Rename README.md", "NOTES.md");
    rig.harness.key_press(Key::Enter);
    rig.harness.run();
    assert_eq!(
        rig.browse_commands(),
        [BrowseCommand::Rename {
            from: "README.md".to_owned(),
            to: "NOTES.md".to_owned(),
        }]
    );
    rig.emit(Event::Browse(BrowseEvent::Renamed {
        from: "README.md".to_owned(),
        to: "NOTES.md".to_owned(),
    }));
    rig.emit(listed("", &[".git", "src"], &["NOTES.md", "notes.txt"]));
    rig.harness.run();
    let state = &rig.project_screen().ui_state;
    assert_eq!(state.page, Page::File("NOTES.md".to_owned()));
    assert_eq!(state.files.selected.as_deref(), Some("NOTES.md"));
}

#[test]
fn renaming_a_folder_carries_what_was_open_in_it() {
    let _trace = tracing_guard();
    let mut rig = rig();
    click_row(&mut rig, ".git");
    assert_eq!(rig.browse_commands(), [list(".git")]);
    with_src(&mut rig);
    click_row(&mut rig, "ui");
    rig.browse_commands();
    rig.emit(listed("src/ui", &[], &["app.rs"]));
    rig.harness.run();
    click_row(&mut rig, "app.rs");
    rig.emit(Event::Browse(BrowseEvent::Renamed {
        from: "src".to_owned(),
        to: "lib".to_owned(),
    }));
    rig.harness.run();
    let state = &rig.project_screen().ui_state;
    assert!(state.files.open.contains("lib/ui"));
    assert!(
        state.files.open.contains(".git"),
        "what was open elsewhere stays"
    );
    assert_eq!(state.files.selected.as_deref(), Some("lib/ui/app.rs"));
    assert_eq!(state.page, Page::File("lib/ui/app.rs".to_owned()));
    // Renaming something else leaves the selection and the editor be.
    rig.emit(Event::Browse(BrowseEvent::Renamed {
        from: "notes.txt".to_owned(),
        to: "n.txt".to_owned(),
    }));
    rig.harness.run();
    let state = &rig.project_screen().ui_state;
    assert_eq!(state.files.selected.as_deref(), Some("lib/ui/app.rs"));
    assert_eq!(state.page, Page::File("lib/ui/app.rs".to_owned()));
}

#[test]
fn an_unchanged_name_or_escape_sends_nothing() {
    let _trace = tracing_guard();
    let mut rig = rig();
    right_click(&mut rig, "notes.txt");
    rig.click(RENAME);
    rig.harness.run();
    rig.harness.key_press(Key::Enter);
    rig.harness.run();
    assert!(rig.browse_commands().is_empty());
    right_click(&mut rig, "notes.txt");
    rig.click(RENAME);
    rig.type_into(Role::TextInput, "Rename notes.txt", "x");
    rig.harness.key_press(Key::Escape);
    rig.harness.run();
    assert!(rig.browse_commands().is_empty());
}

#[test]
fn a_deletion_waits_for_its_confirmation() {
    let _trace = tracing_guard();
    let mut rig = rig();
    click_row(&mut rig, ".git");
    assert_eq!(rig.browse_commands(), [list(".git")]);
    right_click(&mut rig, "notes.txt");
    rig.click(DELETE);
    rig.harness.run();
    assert!(rig.has_label("Delete \u{201c}notes.txt\u{201d}?"));
    rig.click("Cancel");
    rig.harness.run();
    assert!(!rig.has_label("Delete \u{201c}notes.txt\u{201d}?"));
    assert!(rig.browse_commands().is_empty());
    right_click(&mut rig, "src");
    rig.click(DELETE);
    rig.harness.run();
    assert!(rig.has_label_containing("everything in it"));
    rig.click(DELETE_BUTTON);
    rig.harness.run();
    assert_eq!(
        rig.browse_commands(),
        [BrowseCommand::Delete("src".to_owned())]
    );
    rig.emit(Event::Browse(BrowseEvent::Deleted("src".to_owned())));
    rig.emit(listed("", &[".git"], &["README.md", "notes.txt"]));
    rig.harness.run();
    assert!(!has_row(&rig, "src"));
    let files = &rig.project_screen().ui_state.files;
    assert_eq!(files.selected, None);
    assert!(files.open.contains(".git"), "what was open elsewhere stays");
}

#[test]
fn a_refused_change_is_said() {
    let _trace = tracing_guard();
    let mut rig = rig();
    rig.emit(Event::Browse(BrowseEvent::Refused {
        path: "notes.txt".to_owned(),
        message: "There's already something called a.txt there.".to_owned(),
    }));
    rig.harness.run();
    assert!(rig.has_label("There's already something called a.txt there."));
}

#[test]
fn the_keyboard_moves_opens_renames_and_deletes() {
    let _trace = tracing_guard();
    let mut rig = rig();
    click_row(&mut rig, ".git");
    assert_eq!(rig.browse_commands(), [list(".git")]);
    rig.browse_commands();
    // .git opened: close it again from the keyboard.
    rig.harness.key_press(Key::ArrowLeft);
    rig.harness.run();
    assert_eq!(rig.browse_commands(), [forget(".git")]);
    rig.harness.key_press(Key::ArrowDown);
    rig.harness.run();
    assert_eq!(selected(&rig).as_deref(), Some("src"));
    rig.harness.key_press(Key::ArrowRight);
    rig.harness.run();
    assert_eq!(rig.browse_commands(), [list("src")]);
    rig.emit(listed("src", &[], &["main.rs"]));
    rig.harness.run();
    rig.harness.key_press(Key::ArrowRight);
    rig.harness.run();
    assert_eq!(selected(&rig).as_deref(), Some("src/main.rs"));
    rig.harness.key_press(Key::ArrowLeft);
    rig.harness.run();
    assert_eq!(selected(&rig).as_deref(), Some("src"));
    rig.harness.key_press(Key::End);
    rig.harness.run();
    assert_eq!(selected(&rig).as_deref(), Some("notes.txt"));
    rig.harness.key_press(Key::ArrowUp);
    rig.harness.run();
    assert_eq!(selected(&rig).as_deref(), Some("README.md"));
    rig.harness.key_press(Key::Enter);
    rig.harness.run();
    assert_eq!(
        rig.project_screen().ui_state.page,
        Page::File("README.md".to_owned())
    );
    rig.harness.key_press(Key::Home);
    rig.harness.run();
    assert_eq!(selected(&rig).as_deref(), Some(".git"));
    rig.harness.key_press(Key::ArrowDown);
    rig.harness.key_press(Key::ArrowDown);
    rig.harness.key_press(Key::ArrowDown);
    rig.harness.run();
    assert_eq!(selected(&rig).as_deref(), Some("README.md"));
    rig.harness.key_press(Key::F2);
    rig.harness.run();
    assert!(rig.harness.query_by_label("Rename README.md").is_some());
    rig.harness.key_press(Key::Escape);
    rig.harness.run();
    row(&rig, "README.md").click();
    rig.harness.run();
    rig.harness.key_press(Key::Delete);
    rig.harness.run();
    assert!(rig.has_label("Delete \u{201c}README.md\u{201d}?"));
}

#[test]
fn in_a_short_window_the_files_leave_every_page_in_view() {
    let _trace = tracing_guard();
    let mut rig = Setup {
        size: egui::vec2(960.0, 620.0),
        ..Setup::default()
    }
    .build()
    .loaded();
    for _ in 0..4 {
        rig.harness.step();
    }
    let agents = rig
        .harness
        .query_all_by_label("Agents")
        .map(|node| node.rect())
        .find(|rect| rect.left() < 240.0)
        .expect("the Agents row");
    let files = rig.control(PROJECT_FILES).rect();
    assert!(agents.bottom() <= files.top(), "{agents:?} over {files:?}");
}

#[test]
fn files_keep_their_share_their_least_and_leave_the_pages_what_they_need() {
    use crate::prefs::FilesPrefs;
    use crate::screens::project::nav::files_height;
    let start = FilesPrefs::default();
    // Room for both: the files' share.
    let share = files_height(1000.0, start, 200.0);
    assert!((share - 1000.0 * start.share).abs() < 0.01, "{share}");
    // The pages need more: the files give it up, down to their least.
    let given = files_height(600.0, start, 400.0);
    assert!(given < 600.0 * start.share, "{given}");
    assert!(files_height(300.0, start, 400.0) > 0.0);
    // A share the user dragged to stands.
    let dragged = FilesPrefs {
        share: 0.6,
        ..start
    };
    assert!((files_height(1000.0, dragged, 900.0) - 600.0).abs() < 0.01);
    // Folded: just the header.
    let folded = FilesPrefs {
        folded: true,
        ..start
    };
    assert!(files_height(1000.0, folded, 0.0) < 40.0);
}

#[test]
fn the_divider_shares_the_nav_and_folding_and_its_place_are_remembered() {
    let _trace = tracing_guard();
    let mut rig = Setup {
        storage: Some(FakeStorage::default()),
        ..Setup::default()
    }
    .build()
    .loaded();
    let before = rig.app().prefs.files.share;
    let divider = rig.control(RESIZE_FILES).rect();
    rig.harness.hover_at(divider.center());
    rig.harness.step();
    rig.harness.drag_at(divider.center());
    rig.harness.step();
    for step in 1..=4 {
        let at = divider.center() - egui::vec2(0.0, 30.0 * step as f32);
        rig.harness.hover_at(at);
        rig.harness.step();
    }
    rig.harness
        .drop_at(divider.center() - egui::vec2(0.0, 120.0));
    rig.harness.run();
    let after = rig.app().prefs.files.share;
    assert!(after > before + 0.1, "{before} -> {after}");
    rig.click(PROJECT_FILES);
    rig.harness.run();
    assert!(rig.app().prefs.files.folded);
    assert!(rig.harness.query_by_label(RESIZE_FILES).is_none());
    assert!(!rig.has_label(LOADING), "folded down to its header");
    let mut saved = FakeStorage::default();
    rig.harness.state_mut().save(&mut saved);
    assert!(saved.values.contains_key(PREFS_KEY));
    let reloaded = crate::prefs::Prefs::load(Some(&saved));
    assert!(reloaded.files.folded);
    assert!((reloaded.files.share - after).abs() < 1e-3);
    rig.click(PROJECT_FILES);
    rig.harness.run();
    assert!(!rig.app().prefs.files.folded);
}

#[test]
fn the_keyboard_does_nothing_where_there_is_nothing_to_do() {
    let _trace = tracing_guard();
    let mut rig = rig();
    // The rows' background takes the keyboard; nothing is selected yet.
    let tree = rig.harness.get_by_role_and_label(Role::Tree, TREE).rect();
    click_at(&mut rig, tree.center_bottom() - egui::vec2(0.0, 8.0));
    rig.harness.run();
    rig.harness.key_press(Key::Enter);
    rig.harness.run();
    assert_eq!(selected(&rig), None);
    assert!(rig.commands().is_empty());
    // An open folder with nothing in it has nowhere to step into.
    click_row(&mut rig, "src");
    rig.browse_commands();
    rig.emit(listed("src", &[], &[]));
    rig.harness.run();
    rig.harness.key_press(Key::ArrowRight);
    rig.harness.run();
    assert_eq!(selected(&rig).as_deref(), Some("src"));
    // A closed folder at the top has nowhere to step out to.
    rig.harness.key_press(Key::ArrowLeft);
    rig.harness.key_press(Key::ArrowLeft);
    rig.harness.run();
    assert_eq!(selected(&rig).as_deref(), Some("src"));
    // A file has nothing to open in place.
    rig.harness.key_press(Key::ArrowDown);
    rig.harness.key_press(Key::ArrowRight);
    rig.harness.run();
    assert_eq!(selected(&rig).as_deref(), Some("README.md"));
    // Nothing changes inside .git, from the keyboard either.
    rig.harness.key_press(Key::Home);
    rig.harness.key_press(Key::F2);
    rig.harness.key_press(Key::Delete);
    rig.harness.run();
    assert!(rig.harness.query_by_label("Rename .git").is_none());
    assert!(!rig.has_label("Delete \u{201c}.git\u{201d}?"));
    // Command-Backspace asks to delete, as the Finder's Move to Trash does.
    rig.harness.key_press(Key::End);
    rig.harness
        .key_press_modifiers(Modifiers::COMMAND, Key::Backspace);
    rig.harness.run();
    assert!(rig.has_label("Delete \u{201c}notes.txt\u{201d}?"));
    // With every row filtered away, the keys find nothing.
    rig.harness.key_press(Key::Escape);
    rig.click(FILTER);
    rig.type_into(Role::TextInput, FILTER, "zzz");
    click_at(&mut rig, tree.center_bottom() - egui::vec2(0.0, 8.0));
    rig.harness.run();
    rig.harness.key_press(Key::ArrowDown);
    rig.harness.run();
    assert_eq!(selected(&rig).as_deref(), Some("notes.txt"));
}

#[test]
fn new_files_go_where_the_selection_is() {
    let _trace = tracing_guard();
    let mut rig = rig();
    with_src(&mut rig);
    // A folder selected: in it.
    rig.click(NEW);
    rig.click(NEW_FILE);
    rig.type_into(Role::TextInput, "New file name", "a.rs");
    rig.harness.key_press(Key::Enter);
    rig.harness.run();
    assert_eq!(
        rig.browse_commands(),
        [BrowseCommand::Create {
            path: "src/a.rs".to_owned(),
            folder: false,
        }]
    );
    // A file selected: beside it.
    click_row(&mut rig, "notes.txt");
    rig.click(NEW);
    rig.click(NEW_FILE);
    rig.type_into(Role::TextInput, "New file name", "b.md");
    rig.harness.key_press(Key::Enter);
    rig.harness.run();
    assert_eq!(
        rig.browse_commands(),
        [BrowseCommand::Create {
            path: "b.md".to_owned(),
            folder: false,
        }]
    );
    // No name, no file.
    rig.click(NEW);
    rig.click(NEW_FILE);
    rig.harness.key_press(Key::Enter);
    rig.harness.run();
    assert!(rig.browse_commands().is_empty());
}

#[test]
fn the_project_shows_in_the_file_manager_from_the_rows_background() {
    let _trace = tracing_guard();
    let mut rig = rig();
    rig.launched_all();
    rig.harness
        .get_by_role_and_label(Role::Tree, TREE)
        .click_secondary();
    rig.harness.run();
    rig.click("Show in Files");
    rig.harness.run();
    assert_eq!(
        rig.launched_all(),
        [LauncherCommand::Reveal(std::path::PathBuf::from(ROOT))]
    );
}

#[test]
fn a_long_name_shows_whole_in_its_tooltip() {
    let _trace = tracing_guard();
    let mut rig = rig();
    let long = "a-very-long-file-name-that-the-sidebar-cannot-fit-in-one-row.md";
    rig.emit(listed("", &[], &[long]));
    rig.harness.run();
    row(&rig, long).hover();
    rig.harness.run();
    assert!(rig.label_count(long) >= 2, "the row and its tooltip");
}
