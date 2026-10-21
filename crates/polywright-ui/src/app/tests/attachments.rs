//! Attaching to a message: files dropped on the window and pictures pasted
//! into the composer become chips, Send carries what was staged, and a
//! message's pictures show under it and open in the viewer.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use eframe::egui::{self, Color32, ColorImage, Key};
use leviath_core::mime::{Blob, MimeRegistry};
use pipeui_core::path::ProjectPath;
use polywright_core::attachment::{AttachmentSource, StagedAttachment};
use polywright_core::conversation::{Attachment, Role as Who};
use polywright_core::project_file::{Picture, PictureLoad};
use polywright_core::{Command, Event, ItemId};
use polywright_testkit::tracing_guard;

use super::Rig;
use super::conversation::rig_with;
use crate::tests::fixtures::{conv, text};
use crate::views::attachments::{CLOSE_VIEWER, PASTED, REMOVE};

/// A file dropped on the window.
#[derive(Debug)]
struct Dropped(PathBuf);

impl egui::DroppedFile for Dropped {
    fn path(&self) -> &Path {
        &self.0
    }

    fn bytes(&self) -> Result<Vec<u8>, String> {
        Ok(Vec::new())
    }
}

fn drop_file(rig: &mut Rig, path: &str) {
    let dropped = Arc::new(Dropped(PathBuf::from(path)));
    assert_eq!(egui::DroppedFile::bytes(dropped.as_ref()), Ok(Vec::new()));
    rig.harness.input_mut().dropped_files.push(dropped);
    rig.harness.step();
    rig.harness.step();
}

fn staged(name: &str, mime: &str, bytes: &[u8]) -> StagedAttachment {
    let blob = Blob::new(mime.parse().unwrap(), bytes.to_vec())
        .named(name)
        .describe(&MimeRegistry::builtin());
    StagedAttachment {
        name: name.to_string(),
        path: ProjectPath::new(&format!(".polywright/local/blobs/{}", blob.sha256)).unwrap(),
        blob,
    }
}

fn picture() -> PictureLoad {
    PictureLoad::Ready(Picture {
        width: 4,
        height: 2,
        rgba: Arc::from(&[200u8; 32][..]),
    })
}

fn stage_commands(rig: &Rig) -> Vec<(u64, AttachmentSource)> {
    rig.commands()
        .into_iter()
        .filter_map(|command| match command {
            Command::StageAttachment { id, source } => Some((id, source)),
            _ => None,
        })
        .collect()
}

#[test]
fn a_dropped_file_becomes_a_chip_and_goes_with_the_message() {
    let _trace = tracing_guard();
    let mut rig = rig_with(Vec::new());
    // Dragged over the window, the composer says a drop attaches it.
    rig.harness
        .input_mut()
        .hovered_files
        .push(egui::HoveredFile::default());
    rig.harness.step();
    rig.harness.input_mut().hovered_files.clear();
    drop_file(&mut rig, "/tmp/cat.png");
    drop_file(&mut rig, "");
    assert_eq!(
        stage_commands(&rig),
        [(0, AttachmentSource::File(PathBuf::from("/tmp/cat.png")))]
    );
    assert!(rig.has_label("cat.png"));
    assert!(rig.has_label("Adding…"));
    // Send waits while it is being added.
    rig.compose("Look");
    rig.harness.key_press(Key::Enter);
    rig.harness.step();
    assert!(rig.commands().is_empty(), "nothing sent yet");
    let cat = staged("cat.png", "image/png", b"cat");
    rig.emit(Event::AttachmentPicture {
        sha256: cat.blob.sha256.clone(),
        picture: picture(),
    });
    rig.emit(Event::AttachmentStaged {
        id: 0,
        attachment: Ok(cat.clone()),
    });
    rig.harness.run();
    assert!(!rig.has_label("Adding…"));
    assert!(rig.has_label("3 B"));
    rig.harness.key_press(Key::Enter);
    rig.harness.step();
    rig.harness.step();
    assert_eq!(
        rig.commands(),
        [Command::SendMessage {
            conversation: conv(),
            text: "Look".to_string(),
            panel: None,
            attachments: vec![cat],
        }]
    );
    assert!(!rig.has_label("cat.png"), "the composer let it go");
}

#[test]
fn an_attachment_alone_can_be_sent_and_one_that_failed_is_left_out() {
    let _trace = tracing_guard();
    let mut rig = rig_with(Vec::new());
    drop_file(&mut rig, "/tmp/a.mp4");
    drop_file(&mut rig, "/tmp/b.glb");
    rig.commands();
    let clip = staged("a.mp4", "video/mp4", &[1u8; 2048]);
    rig.emit(Event::AttachmentStaged {
        id: 0,
        attachment: Ok(clip.clone()),
    });
    rig.emit(Event::AttachmentStaged {
        id: 1,
        attachment: Err("b.glb is more than the 200 MB an attachment may be.".to_string()),
    });
    rig.harness.run();
    assert!(rig.has_label("2 KB"));
    assert!(rig.has_label("b.glb is more than the 200 MB an attachment may be."));
    rig.click("Send");
    assert_eq!(
        rig.commands(),
        [Command::SendMessage {
            conversation: conv(),
            text: String::new(),
            panel: None,
            attachments: vec![clip],
        }]
    );
}

#[test]
fn a_chip_can_be_removed() {
    let _trace = tracing_guard();
    let mut rig = rig_with(Vec::new());
    drop_file(&mut rig, "/tmp/notes.md");
    rig.commands();
    rig.emit(Event::AttachmentStaged {
        id: 0,
        attachment: Err("nope".to_string()),
    });
    rig.harness.run();
    rig.click(REMOVE);
    assert!(!rig.has_label("notes.md"));
    rig.click("Send");
    assert!(rig.commands().is_empty(), "nothing to send");
}

#[test]
fn a_picture_pasted_into_the_composer_is_staged_as_pixels() {
    let _trace = tracing_guard();
    let mut rig = rig_with(Vec::new());
    let image = Arc::new(ColorImage::new([2, 1], vec![Color32::RED; 2]));
    // Pasted while the composer doesn't have focus, it is someone else's.
    rig.harness
        .event(egui::Event::PasteImage(Arc::clone(&image)));
    rig.harness.step();
    assert!(stage_commands(&rig).is_empty());
    rig.compose("x");
    rig.harness.event(egui::Event::PasteImage(image));
    rig.harness.step();
    rig.harness.step();
    let staged = stage_commands(&rig);
    let [
        (
            _,
            AttachmentSource::Pixels {
                width,
                height,
                rgba,
            },
        ),
    ] = staged.as_slice()
    else {
        panic!("{staged:?}");
    };
    assert_eq!((*width, *height), (2, 1));
    assert_eq!(&rgba[..4], &[255, 0, 0, 255]);
    assert!(rig.has_label(PASTED));
}

fn sent(name: &str, mime: &str, bytes: &[u8]) -> Attachment {
    let staged = staged(name, mime, bytes);
    Attachment {
        item: ItemId(format!("item_{name}")),
        name: staged.name,
        path: staged.path,
        blob: staged.blob,
    }
}

#[test]
fn a_messages_pictures_show_under_it_and_open_in_the_viewer() {
    let _trace = tracing_guard();
    let cat = sent("cat.png", "image/png", b"cat");
    let notes = sent("brief.pdf", "application/pdf", b"%PDF");
    let broken = sent("broken.gif", "image/gif", b"GIF");
    let mut message = text(Who::User, "");
    // The same picture twice is asked for once.
    message.attachments = vec![cat.clone(), notes.clone(), broken.clone(), cat.clone()];
    let mut rig = rig_with(vec![message]);
    let asked: Vec<String> = rig
        .commands()
        .into_iter()
        .filter_map(|command| match command {
            Command::LoadAttachmentPicture { sha256, path } => {
                assert!(path.ends_with(&sha256));
                Some(sha256)
            }
            _ => None,
        })
        .collect();
    assert_eq!(asked, [cat.blob.sha256.clone(), broken.blob.sha256.clone()]);
    rig.harness.run();
    assert!(rig.commands().is_empty(), "asked once");
    rig.emit(Event::AttachmentPicture {
        sha256: cat.blob.sha256.clone(),
        picture: picture(),
    });
    rig.emit(Event::AttachmentPicture {
        sha256: broken.blob.sha256.clone(),
        picture: PictureLoad::Failed("not a picture".to_string()),
    });
    rig.harness.run();
    assert!(rig.has_label("brief.pdf"));
    // The file opens in the viewer, which says what it is.
    rig.click("brief.pdf");
    assert_eq!(
        rig.project_screen().ui_state.attachments.viewing,
        Some(notes.clone())
    );
    rig.harness.run();
    assert!(rig.has_label("application/pdf · 4 B"));
    rig.click(CLOSE_VIEWER);
    assert!(!rig.has_label("application/pdf · 4 B"));
    // So does the picture.
    rig.click("cat.png");
    rig.harness.run();
    assert!(rig.has_label("image/png · 3 B"));
    let viewing = rig.project_screen().ui_state.attachments.viewing.clone();
    assert_eq!(viewing, Some(cat));
    rig.harness.key_press(Key::Escape);
    rig.harness.run();
    assert!(!rig.has_label("image/png · 3 B"));
}
