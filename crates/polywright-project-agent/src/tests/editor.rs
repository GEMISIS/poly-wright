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
fn a_picture_opens_as_one_and_says_which_items_part_it_is() {
    use polywright_core::conversation::FilePart;
    use polywright_core::project_file::MediaKind;
    let rig = Rig::new(Vec::new());
    super::kinds::with_story(&rig);
    std::fs::write(rig.project.root.join("art/loose.png"), png()).unwrap();
    let unit = rig.unit();
    let owner = |path: &str| {
        unit.service.open_file(path.to_owned());
        let mut seen = Vec::new();
        polywright_testkit::wait_until("the owner", &mut || {
            seen.extend(unit.link.drain());
            seen.iter()
                .any(|event| matches!(event, Event::FileOwner { .. }))
        });
        let opened = seen.iter().find_map(|event| match event {
            Event::FileOpened { content, .. } => Some(content.clone()),
            _ => None,
        });
        assert!(
            matches!(
                opened,
                Some(FileContent::Media {
                    media: MediaKind::Picture,
                    ..
                })
            ),
            "{opened:?}"
        );
        seen.into_iter()
            .find_map(|event| match event {
                Event::FileOwner { path: of, part } if of == path => Some(part),
                _ => None,
            })
            .unwrap()
    };
    assert_eq!(
        owner("art/mira.png"),
        Some(FilePart {
            item: "character/mira".to_owned(),
            slot: "sheet".to_owned(),
        })
    );
    assert_eq!(owner("art/loose.png"), None);
    // A text file says nothing of an owner.
    unit.service.open_file("src/app.js".to_owned());
    let mut seen = Vec::new();
    polywright_testkit::wait_until("the text file", &mut || {
        seen.extend(unit.link.drain());
        seen.iter()
            .any(|event| matches!(event, Event::FileOpened { .. }))
    });
    assert!(
        !seen
            .iter()
            .any(|event| matches!(event, Event::FileOwner { .. }))
    );
}

#[test]
fn an_ask_about_a_media_file_says_whose_part_it_is_as_the_model_says_now() {
    use polywright_core::conversation::FilePart;
    let rig = Rig::new(vec![reply("Sure."), reply("Sure.")]);
    super::kinds::with_story(&rig);
    let mut h = rig.start();
    let conversation = h.open();
    let mut ask = |text: &str, file: FileContext| {
        h.send(Command::AskAboutFile {
            conversation: conversation.clone(),
            text: text.to_owned(),
            file,
            attachments: Vec::new(),
        });
        let want = text.to_owned();
        let shown = h.message(
            "the question",
            &|c| matches!(c, MessageContent::Text { text } if *text == want),
        );
        h.turn_finished();
        shown.file.unwrap().part
    };
    // Asked before the window heard whose part it is.
    let early = FileContext::media("art/mira.png", "image/png", None);
    let sheet = FilePart {
        item: "character/mira".to_owned(),
        slot: "sheet".to_owned(),
    };
    assert_eq!(ask("Make her hat red", early), Some(sheet.clone()));
    // What the window last heard is out of date: no item owns it now.
    let stale = FileContext::media("art/loose.png", "image/png", Some(sheet));
    assert_eq!(ask("And this one?", stale), None);
    h.stop();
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
        attachments: Vec::new(),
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
        text: "About `src/app.js`, line 1 (selected in the editor; the selection is in \
               [file_refs] → ### [src/app.js:1-1]):\n\nWhat does this do?"
            .to_owned(),
        parts: Vec::new(),
    };
    assert!(
        requests[0].history.contains(&asked),
        "{:?}",
        requests[0].history
    );
    // The selection itself is in the `file_refs` region, under its lines.
    assert_eq!(
        block(&requests[0], "file_refs"),
        "Lines 1-1 of `src/app.js`, selected in the editor:\n```\nconst accent = 'red';\n```"
    );
    assert!(block(&requests[0], "origin").contains("[file_refs] → ### [src/app.js:1-1]"));
    h.stop();
}
