//! The editor in the shell: opening a file from wherever it is named,
//! editing and saving it, a newer version on disk, files shown read-only,
//! the menus, find, the Markdown preview, and asking the Project Agent
//! about a file or a part of it.

use eframe::egui::{self, OutputCommand, ViewportCommand};
use egui::accesskit::Role;
use egui::text::{CCursor, CCursorRange};
use egui_kittest::kittest::{NodeT, Queryable};
use polywright_core::conversation::{FileContext, MessageContent, Role as Who};
use polywright_core::launcher::LauncherCommand;
use polywright_core::project_file::FileContent;
use polywright_core::task::{ChangedFile, FileChange, TaskResult};
use polywright_core::{Command, Event, Subject};
use polywright_testkit::tracing_guard;

use super::{ROOT, Rig, startup_commands, summary};
use crate::screens::Screen;
use crate::tests::fixtures::{conv, land_record, landed_task, message, ready_report, text};
use crate::views::Page;
use crate::views::editor::menu::{CHANGE, CHAT, DISCARD};
use crate::views::editor::notes::{BACK, CLOSE, COMPARE, KEEP_MINE, USE_NEWER, banner_title};
use crate::views::editor::{CHANGE_PROMPT, EDITED, SAVED, SAVING, UNSAVED, field_id, updated_by};

const PATH: &str = "src/App.tsx";

const FIELD: &str = "App.tsx contents";

const CODE: &str = "import { a } from \"./a\";\nexport function App() {\n  return <main>plan</main>;\n}\n// plan the plans\n";

/// The Project Agent's reply, linking two project files and a web page.
const REPLY: &str =
    "See [App.tsx](src/App.tsx), [the doc](./docs/sync.md) and [egui](https://egui.rs).";

/// A loaded rig whose conversation holds the reply linking files.
fn with_reply() -> Rig {
    let mut rig = Rig::new().loaded();
    for reply in [REPLY, "[notes.md](notes.md) has the rest."] {
        rig.emit(Event::MessageAdded {
            conversation: conv(),
            message: text(Who::Agent, reply),
        });
    }
    rig.harness.run();
    rig
}

/// A rig showing `PATH` as read with `content`, the drawer closed.
fn opened(content: FileContent) -> Rig {
    let mut rig = with_reply();
    rig.click("App.tsx");
    rig.harness.run();
    assert_eq!(rig.commands(), [Command::OpenFile(PATH.to_owned())]);
    rig.emit(Event::FileOpened {
        path: PATH.to_owned(),
        content,
    });
    rig.click(crate::screens::project::drawer::CLOSE);
    rig.harness.run();
    rig
}

fn code() -> Rig {
    opened(FileContent::Text(CODE.to_owned()))
}

/// The open file's state in the shell.
fn file(rig: &Rig) -> crate::model::files::OpenFile {
    rig.project_screen()
        .model
        .files
        .get(PATH)
        .expect("open")
        .clone()
}

/// The project screen, to change.
fn screen(rig: &mut Rig) -> &mut crate::screens::project::ProjectScreen {
    match &mut rig.harness.state_mut().screen {
        Screen::Project(project) => project,
        Screen::Start(_) => panic!("no project is open"),
    }
}

/// Select characters `from` to `to` of the open file, with the keyboard in
/// its field.
fn select(rig: &mut Rig, from: usize, to: usize) {
    rig.harness
        .get_by_role_and_label(Role::MultilineTextInput, FIELD)
        .focus();
    rig.harness.run();
    let id = field_id(PATH);
    let mut state = egui::TextEdit::load_state(&rig.harness.ctx, id).unwrap_or_default();
    state.cursor.set_char_range(Some(CCursorRange::two(
        CCursor::new(from),
        CCursor::new(to),
    )));
    state.store(&rig.harness.ctx, id);
    rig.harness.run();
}

/// Open the menu over the text.
fn right_click(rig: &mut Rig) {
    rig.harness
        .get_by_role_and_label(Role::MultilineTextInput, FIELD)
        .click_secondary();
    rig.harness.run();
}

/// Run frames for `secs` seconds of the rig's time.
fn wait(rig: &mut Rig, secs: f32) {
    for _ in 0..(secs / 0.25).ceil() as usize {
        rig.harness.step();
    }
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
fn a_link_in_the_conversation_opens_the_file_in_the_editor() {
    let _trace = tracing_guard();
    let mut rig = with_reply();
    rig.click("App.tsx");
    rig.harness.run();
    assert_eq!(
        rig.project_screen().ui_state.page,
        Page::File(PATH.to_owned())
    );
    assert_eq!(rig.commands(), [Command::OpenFile(PATH.to_owned())]);
    assert!(!rig.has_label(FIELD), "still reading it");
    rig.emit(Event::FileOpened {
        path: PATH.to_owned(),
        content: FileContent::Text(CODE.to_owned()),
    });
    rig.harness.run();
    assert!(rig.has_label(FIELD));
    assert!(rig.has_label(PATH), "the header names its path");
    assert!(rig.has_label("OPEN FILES"));
    assert_eq!(rig.nav_value("App.tsx"), "");
    assert!(rig.has_label("Question about App.tsx"));
    rig.click("the doc");
    rig.harness.run();
    assert_eq!(
        rig.project_screen().ui_state.page,
        Page::File("docs/sync.md".to_owned())
    );
    assert_eq!(
        rig.commands(),
        [
            Command::CloseFile(PATH.to_owned()),
            Command::OpenFile("docs/sync.md".to_owned()),
        ],
        "the file left without edits closes"
    );
}

#[test]
fn edits_are_marked_and_saved_with_the_keyboard_the_button_or_the_menu() {
    let _trace = tracing_guard();
    let mut rig = code();
    rig.type_into(Role::MultilineTextInput, FIELD, "// draft\n");
    assert!(file(&rig).dirty());
    assert!(rig.has_label(EDITED));
    assert_eq!(rig.nav_value("App.tsx"), UNSAVED);
    rig.harness
        .key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::S);
    rig.harness.run();
    let saved_text = file(&rig).text;
    assert_eq!(
        rig.commands(),
        [Command::SaveFile {
            path: PATH.to_owned(),
            text: saved_text.clone(),
            base: CODE.to_owned(),
        }]
    );
    assert!(rig.has_label(SAVING));
    rig.harness
        .key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::S);
    rig.harness.run();
    assert_eq!(rig.commands(), [], "a save on its way is not sent twice");
    rig.emit(Event::FileSaved {
        path: PATH.to_owned(),
        text: saved_text,
    });
    rig.harness.step();
    rig.harness.step();
    assert!(rig.has_label(SAVED));
    wait(&mut rig, 3.0);
    assert!(!rig.has_label(SAVED), "it fades");
    rig.harness
        .key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::S);
    rig.harness.run();
    assert_eq!(rig.commands(), [], "nothing unsaved");

    rig.type_into(Role::MultilineTextInput, FIELD, "x");
    rig.click("Save App.tsx");
    assert!(matches!(
        rig.commands().as_slice(),
        [Command::SaveFile { .. }]
    ));
    rig.emit(Event::Refused {
        subject: Subject::File(PATH.to_owned()),
        message: "The disk is full.".to_owned(),
    });
    rig.harness.run();
    assert!(rig.has_label("The disk is full."));
    rig.click("App.tsx actions");
    rig.click("Save");
    assert!(matches!(
        rig.commands().as_slice(),
        [Command::SaveFile { .. }]
    ));
}

#[test]
fn a_file_with_edits_stays_in_the_nav_until_saved_or_discarded() {
    let _trace = tracing_guard();
    let mut rig = code();
    rig.type_into(Role::MultilineTextInput, FIELD, "x");
    rig.show("Project start");
    assert_eq!(rig.commands(), [], "kept open");
    assert_eq!(rig.nav_value("App.tsx"), UNSAVED);
    rig.show("App.tsx");
    assert_eq!(
        rig.project_screen().ui_state.page,
        Page::File(PATH.to_owned())
    );
    rig.show("Project start");
    rig.harness
        .query_all_by_label("App.tsx")
        .find(|node| node.accesskit_node().role() == Role::Tab)
        .unwrap()
        .click_secondary();
    rig.harness.run();
    rig.click("Save");
    assert!(matches!(
        rig.commands().as_slice(),
        [Command::SaveFile { .. }]
    ));
    rig.harness
        .query_all_by_label("App.tsx")
        .find(|node| node.accesskit_node().role() == Role::Tab)
        .unwrap()
        .click_secondary();
    rig.harness.run();
    rig.click(DISCARD);
    rig.harness.run();
    assert_eq!(rig.commands(), [], "a save is still on its way");
    rig.emit(Event::Refused {
        subject: Subject::File(PATH.to_owned()),
        message: "no".to_owned(),
    });
    rig.harness.run();
    assert_eq!(rig.commands(), [Command::CloseFile(PATH.to_owned())]);
    assert!(!rig.has_label("OPEN FILES"));
}

#[test]
fn a_change_on_disk_reloads_quietly_and_names_the_task_for_a_moment() {
    let _trace = tracing_guard();
    let mut rig = code();
    rig.emit(Event::FileChanged {
        path: PATH.to_owned(),
        content: FileContent::Text("// new\n".to_owned()),
        by: Some("Add auth".to_owned()),
    });
    rig.harness.step();
    rig.harness.step();
    assert_eq!(file(&rig).text, "// new\n");
    assert!(rig.has_label(&updated_by("Add auth")));
    wait(&mut rig, 9.0);
    assert!(!rig.has_label(&updated_by("Add auth")));
}

#[test]
fn a_newer_version_over_edits_can_be_compared_kept_or_taken() {
    let _trace = tracing_guard();
    let mut rig = code();
    rig.type_into(Role::MultilineTextInput, FIELD, "mine ");
    let mine = file(&rig).text;
    rig.emit(Event::FileChanged {
        path: PATH.to_owned(),
        content: FileContent::Text("theirs\n".to_owned()),
        by: Some("Add auth".to_owned()),
    });
    rig.harness.run();
    let title = banner_title("App.tsx", Some("Add auth"), false);
    assert!(rig.has_label(&title));
    rig.click(COMPARE);
    assert_eq!(
        rig.commands(),
        [Command::CompareFile {
            path: PATH.to_owned(),
            mine: mine.clone(),
            theirs: "theirs\n".to_owned(),
        }]
    );
    assert!(
        !rig.has_label(FIELD),
        "the comparison takes the editor's place"
    );
    rig.emit(Event::FileCompared {
        path: PATH.to_owned(),
        diff: "diff --git a/src/App.tsx b/src/App.tsx\n--- original\n+++ modified\n@@ -1 +1 @@\n-mine\n+theirs\n".to_owned(),
    });
    rig.harness.run();
    assert!(rig.has_label("+theirs"));
    rig.click(BACK);
    assert!(rig.has_label(FIELD));
    rig.click(USE_NEWER);
    assert_eq!(file(&rig).text, "theirs\n");
    assert!(!rig.has_label(&title));
    assert!(rig.has_label(&updated_by("Add auth")));

    rig.type_into(Role::MultilineTextInput, FIELD, "again ");
    rig.emit(Event::FileChanged {
        path: PATH.to_owned(),
        content: FileContent::Text("third\n".to_owned()),
        by: None,
    });
    rig.harness.run();
    assert!(rig.has_label(&banner_title("App.tsx", None, false)));
    rig.click(KEEP_MINE);
    assert!(!rig.has_label(&banner_title("App.tsx", None, false)));
    rig.harness
        .key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::S);
    rig.harness.run();
    assert!(matches!(
        rig.commands().as_slice(),
        [Command::SaveFile { base, .. }] if base == "third\n"
    ));
}

#[test]
fn a_newer_version_that_is_not_text_cannot_be_compared() {
    let _trace = tracing_guard();
    let mut rig = code();
    rig.type_into(Role::MultilineTextInput, FIELD, "mine ");
    rig.emit(Event::FileChanged {
        path: PATH.to_owned(),
        content: FileContent::Binary { size: 4 },
        by: None,
    });
    rig.harness.run();
    rig.click(COMPARE);
    assert_eq!(rig.commands(), []);
}

#[test]
fn a_removed_file_can_be_kept_or_closed() {
    let _trace = tracing_guard();
    let mut rig = code();
    rig.emit(Event::FileChanged {
        path: PATH.to_owned(),
        content: FileContent::Missing,
        by: Some("Tidy".to_owned()),
    });
    rig.harness.run();
    assert!(rig.has_label(&banner_title("App.tsx", Some("Tidy"), true)));
    rig.click(KEEP_MINE);
    assert!(file(&rig).dirty(), "saving puts it back");
    rig.emit(Event::FileChanged {
        path: PATH.to_owned(),
        content: FileContent::Missing,
        by: None,
    });
    rig.harness.run();
    assert!(rig.has_label(&banner_title("App.tsx", None, true)));
    rig.click(CLOSE);
    assert_eq!(rig.project_screen().ui_state.page, Page::ProjectStart);
    assert_eq!(rig.commands(), [Command::CloseFile(PATH.to_owned())]);
}

#[test]
fn a_file_too_large_shows_its_start_read_only_and_one_not_text_a_note() {
    let _trace = tracing_guard();
    let mut rig = opened(FileContent::TooLarge {
        size: 3 * 1024 * 1024,
        head: "line one\n".to_owned(),
    });
    assert!(rig.has_label(&crate::views::editor::notes::too_large_title(
        "App.tsx",
        3 * 1024 * 1024
    )));
    rig.type_into(Role::MultilineTextInput, FIELD, "x");
    assert_eq!(file(&rig).text, "line one\n");
    assert!(!rig.has_label(EDITED));
    rig.launched_all();
    rig.click("Show in Files");
    assert_eq!(
        rig.launched_all(),
        [LauncherCommand::Reveal(
            std::path::PathBuf::from(ROOT).join(PATH)
        )]
    );
    right_click(&mut rig);
    assert!(
        rig.control("Paste").accesskit_node().is_disabled(),
        "read-only"
    );
    assert!(rig.control(CHANGE).accesskit_node().is_disabled());
    assert!(!rig.control(CHAT).accesskit_node().is_disabled());

    let rig = opened(FileContent::Binary { size: 2048 });
    assert!(rig.has_label("App.tsx isn't text (2 KB)"));
    assert!(!rig.has_label(FIELD));
}

#[test]
fn a_file_that_cannot_open_says_why_and_can_be_tried_again() {
    let _trace = tracing_guard();
    let mut rig = with_reply();
    rig.click("App.tsx");
    rig.commands();
    rig.emit(Event::Refused {
        subject: Subject::File(PATH.to_owned()),
        message: "src/App.tsx isn't in the project.".to_owned(),
    });
    rig.harness.run();
    assert!(rig.has_label("App.tsx can't be opened"));
    assert!(rig.has_label("src/App.tsx isn't in the project."));
    rig.click("Try again");
    assert_eq!(rig.commands(), [Command::OpenFile(PATH.to_owned())]);

    screen(&mut rig).ui_state.page = Page::File(".git/config".to_owned());
    rig.harness.run();
    assert!(rig.has_label("config can't be opened"));
    assert!(!rig.has_label("Try again"));
    assert_eq!(
        rig.commands(),
        [],
        "a path the editor refuses is never asked for"
    );
}

#[test]
fn the_menu_over_the_text_edits_with_the_clipboard() {
    let _trace = tracing_guard();
    let mut rig = code();
    select(&mut rig, 9, 10);
    right_click(&mut rig);
    for item in ["Cut", "Copy", "Paste", "Select All", CHAT, CHANGE] {
        assert!(rig.has_label(item), "{item}");
    }
    rig.control("Copy").click();
    rig.harness.step();
    assert_eq!(copied(&rig), ["a"]);
    rig.harness.run();
    right_click(&mut rig);
    rig.control("Cut").click();
    rig.harness.step();
    assert_eq!(copied(&rig), ["a"]);
    rig.harness.run();
    assert!(file(&rig).text.starts_with("import {  } from"));
    right_click(&mut rig);
    rig.control("Paste").click();
    rig.harness.step();
    assert!(
        rig.viewport_commands()
            .contains(&ViewportCommand::RequestPaste)
    );
    rig.harness.run();
    right_click(&mut rig);
    rig.click("Select All");
    let all = egui::TextEdit::load_state(&rig.harness.ctx, field_id(PATH))
        .and_then(|state| state.cursor.char_range())
        .unwrap();
    assert_eq!(
        all.as_sorted_char_range().end.0,
        file(&rig).text.chars().count()
    );
}

#[test]
fn chat_with_agent_attaches_the_selection_and_sends_it_with_the_message() {
    let _trace = tracing_guard();
    let mut rig = code();
    select(&mut rig, 25, 45);
    right_click(&mut rig);
    rig.click(CHAT);
    rig.harness.run();
    let ui_state = &rig.project_screen().ui_state;
    assert!(ui_state.drawer_open);
    let attached = ui_state.attached.clone().unwrap();
    assert_eq!(attached.lines, Some((2, 2)));
    assert_eq!(attached.selection, "export function App(");
    assert!(rig.has_label("About App.tsx · line 2"));
    rig.type_into(Role::MultilineTextInput, "Message", "What does this do?");
    rig.click("Send");
    assert_eq!(
        rig.commands(),
        [Command::AskAboutFile {
            conversation: conv(),
            text: "What does this do?".to_owned(),
            file: attached,
            attachments: Vec::new(),
        }]
    );
    assert!(rig.project_screen().ui_state.attached.is_none());
}

#[test]
fn ask_the_agent_to_change_this_starts_a_request_and_the_file_can_be_taken_off() {
    let _trace = tracing_guard();
    let mut rig = code();
    right_click(&mut rig);
    rig.click(CHANGE);
    let ui_state = &rig.project_screen().ui_state;
    assert_eq!(ui_state.composer, CHANGE_PROMPT);
    assert_eq!(
        ui_state.attached,
        Some(FileContext::whole(PATH)),
        "nothing selected"
    );
    assert!(rig.has_label("About App.tsx"));
    // The drawer slides open; let it settle before aiming at it.
    rig.harness.run();
    rig.click("Don't attach the file");
    assert!(rig.project_screen().ui_state.attached.is_none());
}

#[test]
fn the_page_menu_asks_about_the_file_reveals_it_and_discards_edits() {
    let _trace = tracing_guard();
    let mut rig = code();
    rig.click("App.tsx actions");
    rig.click("Ask the agent about this file");
    assert_eq!(
        rig.project_screen().ui_state.attached,
        Some(FileContext::whole(PATH))
    );
    rig.click(crate::screens::project::drawer::CLOSE);
    rig.click("App.tsx actions");
    rig.launched_all();
    rig.click("Show in Files");
    assert_eq!(
        rig.launched_all(),
        [LauncherCommand::Reveal(
            std::path::PathBuf::from(ROOT).join(PATH)
        )]
    );
    rig.type_into(Role::MultilineTextInput, FIELD, "x");
    rig.click("App.tsx actions");
    rig.click(DISCARD);
    assert!(!file(&rig).dirty());
}

#[test]
fn the_ask_bar_asks_about_the_file_or_its_selection() {
    let _trace = tracing_guard();
    let mut rig = code();
    rig.type_into(
        Role::MultilineTextInput,
        "Question about App.tsx",
        "Explain it",
    );
    rig.click("Ask about App.tsx");
    assert_eq!(
        rig.commands(),
        [Command::AskAboutFile {
            conversation: conv(),
            text: "Explain it".to_owned(),
            file: FileContext::whole(PATH),
            attachments: Vec::new(),
        }]
    );
    assert!(rig.project_screen().ui_state.drawer_open);
    rig.click(crate::screens::project::drawer::CLOSE);
    select(&mut rig, 0, 6);
    rig.type_into(Role::MultilineTextInput, "Question about App.tsx", "Why?");
    rig.click("Ask about App.tsx");
    assert_eq!(
        rig.commands(),
        [Command::AskAboutFile {
            conversation: conv(),
            text: "Why?".to_owned(),
            file: FileContext::selected(PATH, (1, 1), "import"),
            attachments: Vec::new(),
        }]
    );
}

#[test]
fn find_tints_matches_and_moves_between_them() {
    let _trace = tracing_guard();
    let mut rig = code();
    rig.harness
        .key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::F);
    rig.harness.run();
    assert!(rig.has_label("Find in App.tsx"));
    rig.type_into(Role::TextInput, "Find in App.tsx", "plan");
    assert!(rig.has_label("1 of 3"));
    let selected = || {
        egui::TextEdit::load_state(&rig.harness.ctx, field_id(PATH))
            .and_then(|state| state.cursor.char_range())
            .map(|range| range.as_sorted_char_range().start.0)
    };
    let first = selected();
    rig.harness.key_press(egui::Key::Enter);
    rig.harness.run();
    assert!(rig.has_label("2 of 3"));
    rig.harness
        .key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::Enter);
    rig.harness.run();
    assert!(rig.has_label("1 of 3"));
    rig.click("Next");
    rig.click("Next");
    assert!(rig.has_label("3 of 3"));
    rig.click("Previous");
    assert!(rig.has_label("2 of 3"));
    rig.harness
        .key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::G);
    rig.harness.run();
    assert!(rig.has_label("3 of 3"));
    rig.harness.key_press_modifiers(
        egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
        egui::Key::G,
    );
    rig.harness.run();
    assert!(rig.has_label("2 of 3"));
    assert_ne!(first, None);
    rig.type_into(Role::TextInput, "Find in App.tsx", "zz");
    assert!(rig.has_label(crate::views::editor::find::NO_RESULTS));
    rig.click("Done");
    assert!(!rig.has_label("Find in App.tsx"));
    rig.click("App.tsx actions");
    rig.click("Find");
    assert!(rig.has_label("Find in App.tsx"));
    rig.harness.key_press(egui::Key::Escape);
    rig.harness.run();
    assert!(!rig.has_label("Find in App.tsx"));
}

#[test]
fn find_starts_with_a_selected_word_but_not_with_lines() {
    let _trace = tracing_guard();
    let mut rig = code();
    select(&mut rig, 0, 6);
    rig.harness
        .key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::F);
    rig.harness.run();
    let query = rig
        .project_screen()
        .ui_state
        .editor
        .find
        .clone()
        .unwrap()
        .query;
    assert_eq!(query, "import");
    rig.click("Done");
    select(&mut rig, 0, 30);
    rig.harness
        .key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::F);
    rig.harness.run();
    let query = rig
        .project_screen()
        .ui_state
        .editor
        .find
        .clone()
        .unwrap()
        .query;
    assert_eq!(query, "", "two lines are not a query");
}

#[test]
fn a_file_opened_at_a_line_puts_the_cursor_there() {
    let _trace = tracing_guard();
    let mut rig = opened(FileContent::Text(CODE.to_owned()));
    crate::views::editor::go_to(&mut screen(&mut rig).ui_state, PATH, 2, 8);
    rig.harness.run();
    let at = crate::views::editor::char_at(CODE, 2, 8);
    let state = egui::TextEdit::load_state(&rig.harness.ctx, field_id(PATH)).expect("a field");
    assert_eq!(
        state.cursor.char_range(),
        Some(CCursorRange::one(CCursor::new(at)))
    );
    assert_eq!(rig.project_screen().ui_state.editor.go_to, None);
}

/// A Markdown file whose graph's API node links to a project file.
const DOC: &str = "# Sync\n\nHow it works.\n\n```mermaid\nflowchart LR\n  api[API] --> db[(DB)]\n  click api \"src/api.ts\" \"Serves requests.\"\n```\n";

#[test]
fn a_markdown_file_previews_with_its_graphs() {
    let _trace = tracing_guard();
    let mut rig = with_reply();
    rig.set_focused(true);
    rig.click("the doc");
    rig.commands();
    rig.emit(Event::FileOpened {
        path: "docs/sync.md".to_owned(),
        content: FileContent::Text(DOC.to_owned()),
    });
    rig.click(crate::screens::project::drawer::CLOSE);
    rig.click("Preview");
    assert!(rig.has_label("How it works."));
    assert!(!rig.has_label("sync.md contents"));
    rig.click("API");
    rig.harness.run();
    // The link opens its file in the editor, which asks the worker for it.
    assert_eq!(
        screen(&mut rig).ui_state.page,
        Page::File("src/api.ts".to_owned())
    );
    screen(&mut rig).ui_state.page = Page::File("docs/sync.md".to_owned());
    rig.harness.run();
    rig.emit(Event::FileOpened {
        path: "docs/sync.md".to_owned(),
        content: FileContent::Text(DOC.to_owned()),
    });
    rig.harness.run();
    assert!(rig.has_label("How it works."), "still the preview");
    rig.click("Edit");
    assert!(rig.has_label("sync.md contents"));
}

#[test]
fn a_markdown_preview_keeps_to_a_narrow_window() {
    let _trace = tracing_guard();
    let size = egui::vec2(900.0, 580.0);
    let mut rig = super::Setup {
        size,
        ..super::Setup::default()
    }
    .build()
    .loaded();
    rig.emit(Event::MessageAdded {
        conversation: conv(),
        message: text(Who::Agent, REPLY),
    });
    rig.harness.run();
    rig.set_focused(true);
    rig.click("the doc");
    rig.commands();
    let chain = (0..6)
        .map(|at| format!("n{at}[Step number {at}]"))
        .collect::<Vec<_>>()
        .join(" --> ");
    let words = "Every plan lives in the local store first, so it works offline, and \
                 the relay only ever sees encrypted changes on their way.";
    rig.emit(Event::FileOpened {
        path: "docs/sync.md".to_owned(),
        content: FileContent::Text(format!(
            "# Sync\n\n{words}\n\n```mermaid\nflowchart LR\n  {chain}\n```\n"
        )),
    });
    rig.click(crate::screens::project::drawer::CLOSE);
    rig.click("Preview");
    // The text wraps inside the window, and the chart is drawn whole in
    // the document: all six steps, none past the window's right edge (the
    // page scrolls to the ones under its bottom).
    let paragraph = rig.harness.get_by_label(words).rect();
    assert!(paragraph.right() <= size.x, "{paragraph:?}");
    let shown: Vec<egui::Rect> = (0..6)
        .filter_map(|at| {
            rig.harness
                .query_by_label(&format!("Step number {at}"))
                .map(|node| node.rect())
        })
        .collect();
    assert_eq!(shown.len(), 6, "{shown:?}");
    assert!(
        shown
            .iter()
            .all(|rect| rect.left() >= 0.0 && rect.right() <= size.x),
        "{shown:?}"
    );
}

#[test]
fn a_message_about_a_file_shows_it_and_opens_it() {
    let _trace = tracing_guard();
    let mut rig = Rig::new().loaded();
    let mut asked = message(
        Who::User,
        MessageContent::Text {
            text: "Why?".to_owned(),
        },
    );
    asked.file = Some(Box::new(FileContext::selected(PATH, (2, 3), "x")));
    rig.emit(Event::MessageAdded {
        conversation: conv(),
        message: asked,
    });
    rig.harness.run();
    rig.click("Open App.tsx · lines 2–3");
    rig.harness.run();
    assert_eq!(
        rig.project_screen().ui_state.page,
        Page::File(PATH.to_owned())
    );
}

#[test]
fn a_question_about_a_file_before_the_conversation_opens_waits_for_it() {
    let _trace = tracing_guard();
    let mut rig = Rig::new();
    assert_eq!(rig.commands(), startup_commands(false));
    rig.emit(Event::SummaryLoaded(Ok(summary(Vec::new(), false))));
    rig.harness.run();
    screen(&mut rig).ui_state.page = Page::File(PATH.to_owned());
    rig.harness.run();
    rig.commands();
    rig.emit(Event::FileOpened {
        path: PATH.to_owned(),
        content: FileContent::Text(CODE.to_owned()),
    });
    rig.harness.run();
    rig.type_into(Role::MultilineTextInput, "Question about App.tsx", "Now?");
    rig.click("Ask about App.tsx");
    rig.click("App.tsx actions");
    rig.click("Ask the agent about this file");
    rig.type_into(Role::MultilineTextInput, "Message", "And this?");
    rig.click("Send");
    let unsent = &rig.project_screen().ui_state.unsent;
    assert_eq!(unsent.len(), 2);
    assert_eq!(unsent[1].file, Some(FileContext::whole(PATH)));
    assert!(rig.has_label("Open App.tsx"));
    rig.answer_startup(ready_report(), Vec::new());
    rig.harness.run();
    let asked: Vec<Command> = rig
        .commands()
        .into_iter()
        .filter(|command| matches!(command, Command::AskAboutFile { .. }))
        .collect();
    assert_eq!(asked.len(), 2);
}

#[test]
fn a_changed_file_in_a_task_or_its_history_opens_unless_it_was_removed() {
    let _trace = tracing_guard();
    let mut record = landed_task("t1", "Add a footer", &[PATH, "new.css", "old.css"]);
    record.result = Some(TaskResult {
        summary: "Done.".to_owned(),
        changed_files: vec![
            ChangedFile {
                path: PATH.to_owned(),
                change: FileChange::Modified,
            },
            ChangedFile {
                path: "old.css".to_owned(),
                change: FileChange::Deleted,
            },
        ],
        ..TaskResult::default()
    });
    let mut rig = Rig::new().loaded();
    rig.emit(Event::Tasks(vec![record]));
    rig.click(crate::screens::project::drawer::CLOSE);
    rig.show("History");
    rig.emit(Event::History(vec![land_record(
        "t1",
        30,
        &[PATH, "new.css", "old.css"],
    )]));
    rig.harness.run();
    rig.click("Add a footer");
    rig.harness.get_by_role_and_label(Role::Label, "D old.css");
    rig.harness
        .get_by_role_and_label(Role::Link, "M src/App.tsx")
        .hover();
    rig.harness.run();
    rig.click("M src/App.tsx");
    rig.harness.run();
    assert_eq!(
        rig.project_screen().ui_state.page,
        Page::File(PATH.to_owned())
    );

    screen(&mut rig).ui_state.page = Page::ProjectStart;
    screen(&mut rig).ui_state.drawer_open = true;
    rig.harness.run();
    let tab = super::tasks::tasks_tab(&rig);
    rig.click(&tab);
    rig.click("Add a footer");
    assert!(rig.has_label("old.css"));
    rig.click(PATH);
    assert_eq!(
        rig.project_screen().ui_state.page,
        Page::File(PATH.to_owned())
    );
}
