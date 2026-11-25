//! Pictures, sounds and videos opened from the file tree: each shown as
//! panels show it, read off the UI thread; one that can't be read says
//! why; the item part it is, with a way to it; and the ask bar, which
//! hands the Project Agent the item and part with the file.

use std::sync::Arc;

use eframe::egui::accesskit::Role;
use egui_kittest::kittest::Queryable;
use polywright_core::conversation::{FileContext, FilePart};
use polywright_core::project_file::{FileContent, MediaKind};
use polywright_core::worker::{
    DecodedImage, FileAsk, FileMedia, HostedPanel, ModelSnapshot, PanelEvent, TrackInfo,
};
use polywright_core::{Command, Event};
use polywright_testkit::tracing_guard;

use super::{Rig, Setup};
use crate::model::files::owner::owner_line;
use crate::tests::fixtures::conv;
use crate::views::Page;
use crate::views::editor::media::{OPEN_IN, unreadable};

const PICTURE: &str = "art/hero.png";

pub(super) const SOUND: &str = "sfx/jump.wav";

pub(super) const VIDEO: &str = "clips/intro.mp4";

/// A loaded rig showing `path`, read as a `media` of `size` bytes, the
/// drawer closed; the commands sent since it was read are left unread.
pub(super) fn shown(path: &str, media: MediaKind, size: u64) -> Rig {
    shown_in(Setup::default(), path, media, size)
}

/// [`shown`], in the window `setup` makes.
fn shown_in(setup: Setup, path: &str, media: MediaKind, size: u64) -> Rig {
    let mut rig = setup.build().loaded();
    rig.click(crate::screens::project::drawer::CLOSE);
    rig.project_screen_mut().ui_state.open_file(path);
    rig.harness.run();
    assert_eq!(rig.commands(), [Command::OpenFile(path.to_owned())]);
    rig.emit(Event::FileOpened {
        path: path.to_owned(),
        content: FileContent::Media { size, media },
    });
    rig.harness.run();
    rig
}

/// What the rig asked the worker of `path` since last asked.
fn asks(rig: &Rig, path: &str) -> Vec<FileAsk> {
    rig.commands()
        .into_iter()
        .filter_map(|command| match command {
            Command::LoadFileMedia { path: of, ask, .. } if of == path => Some(ask),
            _ => None,
        })
        .collect()
}

/// Hand the rig what reading `ask` of `path` gave, for the read of it the
/// page shows (the first, when it isn't open).
pub(super) fn read(rig: &mut Rig, path: &str, ask: FileAsk, media: Result<FileMedia, String>) {
    let files = &rig.project_screen().model.files;
    let at = files.get(path).map_or(1, |file| file.reads);
    read_at(rig, (path, at), ask, media);
}

/// Hand the rig what reading `ask` of the `at`th read of `path` gave.
pub(super) fn read_at(
    rig: &mut Rig,
    (path, at): (&str, u64),
    ask: FileAsk,
    media: Result<FileMedia, String>,
) {
    rig.emit(Event::FileMedia {
        path: path.to_owned(),
        read: at,
        ask,
        media,
    });
    rig.harness.run();
}

/// A picture `width` by `height`, all one grey.
fn pixels(width: u32, height: u32) -> FileMedia {
    let rgba: Arc<[u8]> = vec![128; (width * height * 4) as usize].into();
    FileMedia::Image(DecodedImage {
        width,
        height,
        rgba,
    })
}

/// What the ask bar on `path`, named `name`, sends of `question`.
fn ask(rig: &mut Rig, name: &str, question: &str) -> Vec<Command> {
    let field = format!("Question about {name}");
    rig.type_into(Role::MultilineTextInput, &field, question);
    rig.click(&format!("Ask about {name}"));
    rig.commands()
}

#[test]
fn a_picture_shows_itself_not_the_note_for_files_that_are_not_text() {
    let _trace = tracing_guard();
    let mut rig = shown(PICTURE, MediaKind::Picture, 2048);
    assert!(!rig.has_label_containing("isn't text"));
    // Asked of the worker once, and shown quietly loading meanwhile.
    assert_eq!(asks(&rig, PICTURE), [FileAsk::Picture]);
    rig.harness.run();
    assert_eq!(asks(&rig, PICTURE), []);
    read(&mut rig, PICTURE, FileAsk::Picture, Ok(pixels(64, 32)));
    assert!(rig.has_label_containing("64 x 32 px"), "its size in pixels");
    for zoom in ["Zoom in", "Zoom out", "Fit"] {
        assert!(rig.has_label(zoom), "{zoom}");
    }
}

#[test]
fn a_damaged_picture_says_why_it_can_not_be_shown() {
    let _trace = tracing_guard();
    let mut rig = shown(PICTURE, MediaKind::Picture, 12);
    let why = "art/hero.png couldn't be read as a picture: the file ends too soon.";
    read(&mut rig, PICTURE, FileAsk::Picture, Err(why.to_owned()));
    assert!(rig.has_label(panel_egui::media::COULDNT_LOAD));
    assert!(rig.has_label(crate::views::editor::media::OPEN_ELSEWHERE));
    assert!(rig.has_label(why));
    // A picture that isn't there has nothing to zoom.
    for zoom in ["Zoom in", "Zoom out", "Fit"] {
        assert!(!rig.has_label(zoom), "{zoom}");
    }
    // Not asked again over and over.
    assert_eq!(asks(&rig, PICTURE), [FileAsk::Picture]);
    rig.harness.run();
    assert_eq!(asks(&rig, PICTURE), []);
}

#[test]
fn a_sound_shows_its_waveform_length_and_transport() {
    let _trace = tracing_guard();
    let mut rig = shown(SOUND, MediaKind::Sound, 44_100);
    assert_eq!(asks(&rig, SOUND), [FileAsk::Track]);
    let track = TrackInfo {
        duration_ms: Some(2_500),
        peaks: vec![0.2, 0.9, 0.4, 0.6],
        sound: None,
    };
    read(&mut rig, SOUND, FileAsk::Track, Ok(FileMedia::Track(track)));
    assert!(rig.has_label("Timeline, 0:02.5"));
    assert!(rig.has_label_containing("jump.wav"));
    // The time is said once, beside the transport.
    assert_eq!(rig.label_count("0:00.0 / 0:02.5"), 1);
    assert!(rig.has_label("jump.wav"));
    rig.click(panel_egui::packs::transport::PLAY);
    assert!(rig.has_label(panel_egui::packs::transport::PAUSE));
}

#[test]
fn a_sound_that_can_not_be_read_says_why() {
    let _trace = tracing_guard();
    let mut rig = shown(SOUND, MediaKind::Sound, 10);
    let why = "sfx/jump.wav: end of stream.";
    read(&mut rig, SOUND, FileAsk::Track, Err(why.to_owned()));
    assert!(rig.has_label(&unreadable(MediaKind::Sound, why)));
    // A timeline that came back as pixels is the worker's mistake, said so.
    let mut rig = shown(SOUND, MediaKind::Sound, 10);
    read(&mut rig, SOUND, FileAsk::Track, Ok(pixels(1, 1)));
    let wrong = crate::screens::project::panels::file_page::WRONG_ANSWER;
    assert!(rig.has_label(&unreadable(MediaKind::Sound, wrong)));
}

#[test]
fn a_video_shows_its_poster_and_transport() {
    let _trace = tracing_guard();
    let mut rig = shown(VIDEO, MediaKind::Video, 1_000_000);
    let mut asked = asks(&rig, VIDEO);
    asked.sort_by_key(|ask| format!("{ask:?}"));
    assert_eq!(asked, [FileAsk::Frame(0), FileAsk::Track]);
    let track = TrackInfo {
        duration_ms: Some(4_000),
        peaks: Vec::new(),
        sound: None,
    };
    read(&mut rig, VIDEO, FileAsk::Track, Ok(FileMedia::Track(track)));
    read(&mut rig, VIDEO, FileAsk::Frame(0), Ok(pixels(16, 9)));
    assert!(rig.has_label("Video intro.mp4"));
    assert!(rig.has_label("Timeline, 0:04.0"));
    assert!(rig.has_label(panel_egui::packs::transport::PLAY));
    // A frame that can't be decoded says why.
    let why = "clips/intro.mp4: no video track.";
    let mut rig = shown(VIDEO, MediaKind::Video, 10);
    read(&mut rig, VIDEO, FileAsk::Frame(0), Err(why.to_owned()));
    assert!(rig.has_label(&unreadable(MediaKind::Video, why)));
}

#[test]
fn a_file_read_again_is_shown_afresh_and_old_answers_are_dropped() {
    let _trace = tracing_guard();
    let mut rig = shown(PICTURE, MediaKind::Picture, 2048);
    assert_eq!(asks(&rig, PICTURE), [FileAsk::Picture]);
    read(&mut rig, PICTURE, FileAsk::Picture, Ok(pixels(64, 32)));
    rig.emit(Event::FileChanged {
        path: PICTURE.to_owned(),
        content: FileContent::Media {
            size: 4096,
            media: MediaKind::Picture,
        },
        by: Some("Redraw the hero".to_owned()),
    });
    rig.harness.run();
    assert_eq!(asks(&rig, PICTURE), [FileAsk::Picture], "asked again");
    assert!(!rig.has_label_containing("64 x 32 px"));
    // An answer about another file is not this page's.
    read(
        &mut rig,
        "art/other.png",
        FileAsk::Picture,
        Ok(pixels(8, 8)),
    );
    assert!(!rig.has_label_containing("8 x 8 px"));
    // Nor is an answer to the first read, landing at the second's page.
    read_at(&mut rig, (PICTURE, 1), FileAsk::Picture, Ok(pixels(16, 16)));
    assert!(!rig.has_label_containing("16 x 16 px"));
    read(&mut rig, PICTURE, FileAsk::Picture, Ok(pixels(128, 64)));
    assert!(rig.has_label_containing("128 x 64 px"));
}

#[test]
fn a_failure_shows_only_while_the_last_answer_taken_failed() {
    let _trace = tracing_guard();
    let mut rig = shown(VIDEO, MediaKind::Video, 1_000);
    let why = "clips/intro.mp4: the file ends too soon.";
    let said = unreadable(MediaKind::Video, why);
    // A frame never asked for is not the views', so it says nothing.
    read(&mut rig, VIDEO, FileAsk::Frame(900), Err(why.to_owned()));
    assert!(!rig.has_label(&said));
    read(&mut rig, VIDEO, FileAsk::Frame(0), Ok(pixels(16, 9)));
    assert!(!rig.has_label(&said));
    // A timeline that failed, then read, says nothing once it read.
    read(&mut rig, VIDEO, FileAsk::Track, Err(why.to_owned()));
    assert!(rig.has_label(&said));
    let track = TrackInfo {
        duration_ms: Some(4_000),
        peaks: Vec::new(),
        sound: None,
    };
    read(&mut rig, VIDEO, FileAsk::Track, Ok(FileMedia::Track(track)));
    assert!(!rig.has_label(&said));
}

#[test]
fn a_video_this_build_can_not_show_says_so_plainly_with_a_way_elsewhere() {
    let _trace = tracing_guard();
    let mut rig = shown(VIDEO, MediaKind::Video, 1_000);
    let not_here = polywright_core::worker::VIDEO_NOT_HERE;
    read(&mut rig, VIDEO, FileAsk::Frame(0), Err(not_here.to_owned()));
    assert!(rig.has_label(not_here));
    assert!(!rig.has_label_containing("couldn't be read"));
    // Nothing to play or scrub: none of it is offered.
    for control in [
        panel_egui::packs::transport::PLAY,
        panel_egui::packs::transport::BACK,
        panel_egui::packs::transport::FORWARD,
        "Playhead",
    ] {
        assert!(!rig.has_label(control), "{control}");
    }
    assert!(rig.has_label(panel_egui::media::CANT_SHOW));
    rig.click("Show in Files");
    assert_eq!(
        rig.launched_all().last(),
        Some(&polywright_core::launcher::LauncherCommand::Reveal(
            std::path::PathBuf::from(super::ROOT).join(VIDEO)
        ))
    );
}

/// The characters panel: a list of sprites, the one picked shown.
const CHARACTERS: &str = "
panel_id: characters
title: Characters
layout: { split: { direction: horizontal, a: list, b: sheet } }
selections:
  hero: { kind: sprite, cardinality: one, default: first }
  area: { kind: sprite, of: sheet, shape: rect }
components:
  - slot: list
    component: view.table
    bind: { items: [sprite] }
    controllers: [{ pack: ctl.select, into: hero }]
  - slot: sheet
    component: view.image_canvas
    bind: { item: $hero }
";

/// A rig showing the picture, which is `sprite/hero`'s `sheet` and whose
/// item the characters panel shows.
fn owned() -> Rig {
    let mut rig = shown(PICTURE, MediaKind::Picture, 2048);
    let mut model = ModelSnapshot::default();
    let fields = Default::default();
    model.pickable.push("sprite", "sprite/hero", "Hero", fields);
    rig.emit(Event::Panel(PanelEvent::Model(Arc::new(model))));
    let spec = panel_spec::parse_panel(CHARACTERS).unwrap();
    rig.emit(Event::Panel(PanelEvent::Listed(vec![HostedPanel {
        id: "characters".to_owned(),
        title: "Characters".to_owned(),
        spec: Some(Arc::new(spec)),
        errors: Vec::new(),
        saved: None,
        can_update: false,
    }])));
    rig.emit(Event::FileOwner {
        path: PICTURE.to_owned(),
        part: Some(hero_sheet()),
    });
    rig.harness.run();
    rig.commands();
    rig
}

fn hero_sheet() -> FilePart {
    FilePart {
        item: "sprite/hero".to_owned(),
        slot: "sheet".to_owned(),
    }
}

#[test]
fn an_items_part_says_whose_it_is_and_opens_the_item_in_its_panel() {
    let _trace = tracing_guard();
    let mut rig = owned();
    assert!(rig.has_label(&owner_line("Hero", "sheet")));
    rig.click(&format!("{OPEN_IN} Characters"));
    let screen = rig.project_screen();
    assert_eq!(screen.ui_state.page, Page::Panel("characters".to_owned()));
    let state = screen.panels.pages["characters"].view.view_state();
    assert_eq!(state.selected("hero"), ["sprite/hero".to_owned()]);
}

#[test]
fn a_part_no_panel_shows_is_named_without_a_link() {
    let _trace = tracing_guard();
    let mut rig = shown(PICTURE, MediaKind::Picture, 2048);
    // Panels are listed, but none shows props: one shows sprites, one
    // can't be read.
    let spec = panel_spec::parse_panel(CHARACTERS).unwrap();
    let panel = |id: &str, spec| HostedPanel {
        id: id.to_owned(),
        title: id.to_owned(),
        spec,
        errors: Vec::new(),
        saved: None,
        can_update: false,
    };
    let listed = vec![
        panel("broken", None),
        panel("characters", Some(Arc::new(spec))),
    ];
    rig.emit(Event::Panel(PanelEvent::Listed(listed)));
    rig.emit(Event::FileOwner {
        path: PICTURE.to_owned(),
        part: Some(FilePart {
            item: "prop/lamp".to_owned(),
            slot: "icon_art".to_owned(),
        }),
    });
    rig.harness.run();
    // Named by its id when the model lists no title for it.
    assert!(rig.has_label(&owner_line("lamp", "icon_art")));
    assert!(rig.has_label("lamp\u{2019}s icon art"));
    assert!(!rig.has_label_containing(OPEN_IN));
}

#[test]
fn the_ask_bar_hands_the_agent_the_item_and_part_of_an_owned_file() {
    let _trace = tracing_guard();
    let mut rig = owned();
    let sent = ask(&mut rig, "hero.png", "Make her hat red");
    let file = FileContext::media(PICTURE, "image/png", Some(hero_sheet()));
    assert_eq!(
        sent,
        [Command::AskAboutFile {
            conversation: conv(),
            text: "Make her hat red".to_owned(),
            file: file.clone(),
            attachments: Vec::new(),
        }]
    );
    // The file's menu attaches the same to the conversation's next message.
    rig.click(crate::screens::project::drawer::CLOSE);
    rig.click("hero.png actions");
    rig.click("Ask the agent about this file");
    assert_eq!(rig.project_screen().ui_state.attached, Some(file));
}

#[test]
fn the_ask_bar_on_a_file_no_item_owns_sends_its_type_alone() {
    let _trace = tracing_guard();
    let mut rig = shown(SOUND, MediaKind::Sound, 44_100);
    rig.emit(Event::FileOwner {
        path: SOUND.to_owned(),
        part: None,
    });
    rig.harness.run();
    assert!(!rig.has_label_containing("\u{2019}s "));
    rig.commands();
    let sent = ask(&mut rig, "jump.wav", "Make it shorter");
    let file = FileContext::media(SOUND, "audio/wav", None);
    assert_eq!(
        sent,
        [Command::AskAboutFile {
            conversation: conv(),
            text: "Make it shorter".to_owned(),
            file,
            attachments: Vec::new(),
        }]
    );
}

#[test]
fn a_file_that_is_neither_text_nor_media_keeps_its_note() {
    let _trace = tracing_guard();
    let mut rig = Rig::new().loaded();
    rig.project_screen_mut()
        .ui_state
        .open_file("build/game.pck");
    rig.harness.run();
    rig.emit(Event::FileOpened {
        path: "build/game.pck".to_owned(),
        content: FileContent::Binary { size: 2048 },
    });
    rig.harness.run();
    assert!(rig.has_label("game.pck isn't text (2 KB)"));
    assert!(rig.project_screen().panels.file.is_none());
}

#[test]
fn leaving_the_file_lets_its_view_go_and_drops_what_arrives_for_it() {
    let _trace = tracing_guard();
    let mut rig = shown(PICTURE, MediaKind::Picture, 2048);
    let kept = |rig: &Rig| {
        let page = rig.project_screen().panels.file.as_ref();
        page.map(|page| page.path.clone())
    };
    assert_eq!(kept(&rig).as_deref(), Some(PICTURE));
    rig.project_screen_mut().ui_state.page = Page::ProjectStart;
    rig.harness.run();
    assert_eq!(kept(&rig), None);
    read(&mut rig, PICTURE, FileAsk::Picture, Ok(pixels(2, 2)));
    assert_eq!(kept(&rig), None);
}

#[test]
fn the_page_asks_the_view_how_little_room_it_shows_whole_in() {
    let _trace = tracing_guard();
    // Nothing is drawn yet: the page has been told nothing.
    let mut rig = shown(PICTURE, MediaKind::Picture, 2048);
    read(&mut rig, PICTURE, FileAsk::Picture, Ok(pixels(64, 32)));
    let panels = &rig.project_screen().panels;
    let picture = panels.file_least();
    assert!(picture > 100.0, "{picture}");
    // A video's well, strip and transport need more than a picture's
    // zoom row does.
    let mut rig = shown(VIDEO, MediaKind::Video, 1_000_000);
    read(&mut rig, VIDEO, FileAsk::Frame(0), Ok(pixels(16, 9)));
    let track = TrackInfo {
        duration_ms: Some(4_000),
        peaks: Vec::new(),
        sound: None,
    };
    read(&mut rig, VIDEO, FileAsk::Track, Ok(FileMedia::Track(track)));
    let video = rig.project_screen().panels.file_least();
    assert!(video > picture, "{video} {picture}");
}

/// The smallest window PolyWright allows.
fn smallest() -> Setup {
    Setup {
        size: eframe::egui::vec2(
            crate::theme::metrics::shell::WINDOW_MIN[0],
            crate::theme::metrics::shell::WINDOW_MIN[1],
        ),
        ..Setup::default()
    }
}

/// Whether every slider and button of the page (its scrub strip, its
/// scrub bar, Play) lies above the ask bar, so nothing of it is scrolled
/// out of sight.
fn controls_in_view(rig: &Rig) -> bool {
    let ask = rig
        .harness
        .query_all_by_role(Role::MultilineTextInput)
        .next()
        .expect("the ask bar")
        .rect();
    let controls = rig
        .harness
        .query_all_by_role(Role::Slider)
        .chain(
            rig.harness
                .query_all_by_label(panel_egui::packs::transport::PLAY),
        )
        .map(|node| node.rect());
    let mut any = false;
    for rect in controls {
        any = true;
        if rect.bottom() > ask.top() {
            return false;
        }
    }
    any
}

#[test]
fn at_the_smallest_window_a_video_s_and_a_sound_s_controls_lie_inside_the_page() {
    let _trace = tracing_guard();
    let mut rig = shown_in(smallest(), VIDEO, MediaKind::Video, 1_000_000);
    let track = TrackInfo {
        duration_ms: Some(4_000),
        peaks: Vec::new(),
        sound: None,
    };
    read(&mut rig, VIDEO, FileAsk::Track, Ok(FileMedia::Track(track)));
    read(&mut rig, VIDEO, FileAsk::Frame(0), Ok(pixels(16, 9)));
    assert!(controls_in_view(&rig), "the video's controls");
    let mut rig = shown_in(smallest(), SOUND, MediaKind::Sound, 44_100);
    let track = TrackInfo {
        duration_ms: Some(2_500),
        peaks: vec![0.2, 0.9, 0.4, 0.6],
        sound: None,
    };
    read(&mut rig, SOUND, FileAsk::Track, Ok(FileMedia::Track(track)));
    assert!(controls_in_view(&rig), "the sound's controls");
}

#[test]
fn a_video_with_a_frame_and_then_a_failure_can_still_be_played() {
    let _trace = tracing_guard();
    let mut rig = shown(VIDEO, MediaKind::Video, 1_000_000);
    let track = TrackInfo {
        duration_ms: Some(4_000),
        peaks: Vec::new(),
        sound: None,
    };
    read(&mut rig, VIDEO, FileAsk::Track, Ok(FileMedia::Track(track)));
    read(&mut rig, VIDEO, FileAsk::Frame(0), Ok(pixels(16, 9)));
    // A later step fails: the first frame still shows, with its player.
    rig.click(panel_egui::packs::transport::FORWARD);
    rig.harness.run();
    let _ = asks(&rig, VIDEO);
    read(&mut rig, VIDEO, FileAsk::Frame(100), Err("tail".to_owned()));
    assert!(!rig.has_label(panel_egui::media::CANT_SHOW));
    assert!(rig.has_label(panel_egui::packs::transport::PLAY));
    assert!(rig.has_label("Timeline, 0:04.0"));
}

#[test]
fn a_video_that_can_not_be_shown_gives_back_the_room_its_controls_held() {
    let _trace = tracing_guard();
    let mut rig = shown_in(smallest(), VIDEO, MediaKind::Video, 1_000);
    let before = rig.project_screen().panels.file_least();
    let not_here = polywright_core::worker::VIDEO_NOT_HERE;
    read(&mut rig, VIDEO, FileAsk::Frame(0), Err(not_here.to_owned()));
    // Its strip and transport are gone, and so is what they needed.
    let after = rig.project_screen().panels.file_least();
    assert!(after < before - 40.0, "{after} {before}");
}
