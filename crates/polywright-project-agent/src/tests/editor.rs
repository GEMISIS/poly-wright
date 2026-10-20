//! The editor end to end, through the UI's channel: opening, saving,
//! comparing and closing a file, and asking the Project Agent about part of
//! one.

use polywright_backend::TurnItem;
use polywright_core::conversation::{FileContext, MessageContent};
use polywright_core::project_file::FileContent;
use polywright_core::{Command, Event};

use super::support::*;

#[test]
fn a_file_opens_saves_compares_and_closes_on_command() {
    let mut h = Rig::new(Vec::new()).start();
    h.send(Command::OpenFile("src/app.js".to_owned()));
    let opened = h.next("the file", &|e| matches!(e, Event::FileOpened { .. }));
    assert_eq!(
        opened,
        Event::FileOpened {
            path: "src/app.js".to_owned(),
            content: FileContent::Text("const accent = 'red';\n".to_owned()),
        }
    );
    h.send(Command::SaveFile {
        path: "src/app.js".to_owned(),
        text: "const accent = 'blue';\n".to_owned(),
        base: "const accent = 'red';\n".to_owned(),
    });
    let saved = h.next("the save", &|e| matches!(e, Event::FileSaved { .. }));
    assert!(matches!(saved, Event::FileSaved { path, .. } if path == "src/app.js"));
    h.send(Command::CompareFile {
        path: "src/app.js".to_owned(),
        mine: "a\n".to_owned(),
        theirs: "b\n".to_owned(),
    });
    let compared = h.next("the comparison", &|e| {
        matches!(e, Event::FileCompared { .. })
    });
    assert!(matches!(compared, Event::FileCompared { diff, .. } if diff.contains("-a\n+b\n")));
    h.send(Command::CloseFile("src/app.js".to_owned()));
    let rig = h.stop();
    assert_eq!(
        std::fs::read_to_string(rig.project.root.join("src/app.js")).unwrap(),
        "const accent = 'blue';\n"
    );
}

#[test]
fn a_message_about_part_of_a_file_shows_the_file_and_tells_the_agent_the_selection() {
    let mut h = Rig::new(vec![reply("It sets the accent.")]).start();
    let conversation = h.open();
    let file = FileContext::selected("src/app.js", (1, 1), "const accent = 'red';\n");
    h.send(Command::AskAboutFile {
        conversation,
        text: "What does this do?".to_owned(),
        file: file.clone(),
    });
    let shown = h.message(
        "the question",
        &|c| matches!(c, MessageContent::Text { text } if text == "What does this do?"),
    );
    assert_eq!(shown.file, Some(Box::new(file)));
    assert_eq!(shown.panel, None);
    h.turn_finished();
    let requests = h.requests(1);
    let asked = TurnItem::User {
        text: "About `src/app.js`, line 1 (selected in the editor):\n```\n\
               const accent = 'red';\n```\n\nWhat does this do?"
            .to_owned(),
    };
    assert!(
        requests[0].history.contains(&asked),
        "{:?}",
        requests[0].history
    );
    h.stop();
}

#[test]
fn a_panel_s_picture_loads_off_the_ui_thread() {
    let mut h = Rig::new(Vec::new()).start();
    h.send(Command::LoadPicture("art/missing.png".to_owned()));
    let loaded = h.next("the picture", &|e| matches!(e, Event::PictureLoaded { .. }));
    assert_eq!(
        loaded,
        Event::PictureLoaded {
            path: "art/missing.png".to_owned(),
            picture: polywright_core::project_file::PictureLoad::Missing,
        }
    );
    h.stop();
}

#[test]
fn a_panel_s_state_is_written_back_on_command() {
    let mut h = Rig::new(Vec::new()).start();
    h.send(Command::SavePanelState {
        view: "cut".to_owned(),
        path: "docs/elsewhere.json".to_owned(),
        text: "{}".to_owned(),
    });
    let refused = h.next("the refusal", &|e| matches!(e, Event::Refused { .. }));
    assert!(matches!(
        refused,
        Event::Refused { subject: polywright_core::worker::Subject::View(view), .. } if view == "cut"
    ));
    h.stop();
}
