//! Pictures, sounds and videos opened from the file tree: a sprite sheet
//! that is an item's part, with a way to its panel; a sound; a video; a
//! picture no item owns; and a picture that can't be read.

use std::sync::Arc;

use polywright_core::conversation::FilePart;
use polywright_core::project_dir::Listing;
use polywright_core::project_file::{FileContent, MediaKind};
use polywright_core::worker::{
    BrowseEvent, DecodedImage, FileAsk, FileMedia, HostedPanel, ModelSnapshot, PanelEvent,
    TrackInfo,
};
use polywright_core::workspace::WorkspaceManifest;
use polywright_core::{Entry, EntryKind, Event};

use super::common::{self, Startup};
use super::{Launch, Scene, kit};
use crate::art;
use crate::stage::Stage;

/// The scenes.
pub fn scenes() -> Vec<Scene> {
    vec![
        Scene::app("editor-media-owned-picture", Launch::Project, owned_picture),
        Scene::app("editor-media-sound", Launch::Project, sound),
        Scene::app("editor-media-video", Launch::Project, video),
        Scene::app(
            "editor-media-unowned-picture",
            Launch::Project,
            unowned_picture,
        ),
        Scene::app(
            "editor-media-damaged-picture",
            Launch::Project,
            damaged_picture,
        ),
        Scene::app(
            "editor-media-unreadable-video",
            Launch::Project,
            unreadable_video,
        ),
    ]
}

/// The characters panel: the sprites, the one picked shown.
const CHARACTERS: &str = "
panel_id: characters
title: Characters
layout: { split: { direction: horizontal, ratio: 0.35, a: list, b: sheet } }
selections:
  sprite: { kind: sprite, cardinality: one, default: first }
components:
  - slot: list
    component: view.table
    bind: { items: [sprite] }
    controllers: [{ pack: ctl.select, into: sprite }]
  - slot: sheet
    component: view.image_canvas
    bind: { item: $sprite }
";

/// A folder's entries: `dirs`, then `files`.
fn listing(dir: &str, dirs: &[&str], files: &[&str]) -> Event {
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

/// Northstar with the characters panel, the drawer closed, and `folder`
/// open in the file tree, holding `files`.
fn with_assets(stage: &mut Stage, folder: &str, files: &[&str]) {
    common::answer(
        stage,
        Startup {
            workspace: WorkspaceManifest {
                views: vec![kit::view(CHARACTERS)],
            },
            ..Startup::default()
        },
    );
    let mut model = ModelSnapshot::default();
    for (key, label) in [("sprite/slime", "Slime"), ("sprite/hero", "Hero")] {
        model
            .pickable
            .push("sprite", key, label, serde_json::Map::new());
    }
    stage.emit(Event::Panel(PanelEvent::Model(Arc::new(model))));
    let spec = panel_spec::parse_panel(CHARACTERS).expect("the characters panel");
    stage.emit(Event::Panel(PanelEvent::Listed(vec![HostedPanel {
        id: "characters".to_owned(),
        title: "Characters".to_owned(),
        spec: Some(Arc::new(spec)),
        errors: Vec::new(),
        saved: None,
    }])));
    stage.click("Close the Project Agent");
    stage.emit(listing(
        "",
        &["art", "clips", "sfx", "src"],
        &["package.json", "README.md"],
    ));
    stage.emit(listing(folder, &[], files));
    stage.settle();
    let name = folder.rsplit('/').next().unwrap_or(folder);
    stage.click(name);
    stage.drain_commands();
}

/// Open `path` from the file tree, read as a `media` of `size` bytes.
fn open(stage: &mut Stage, path: &str, media: MediaKind, size: u64) {
    let name = path.rsplit('/').next().unwrap_or(path);
    stage.click(name);
    stage.emit(Event::FileOpened {
        path: path.to_owned(),
        content: FileContent::Media { size, media },
    });
    stage.settle();
}

/// What reading `ask` of `path` gave.
fn read(stage: &mut Stage, path: &str, ask: FileAsk, media: Result<FileMedia, String>) {
    stage.emit(Event::FileMedia {
        path: path.to_owned(),
        read: 1,
        ask,
        media,
    });
    stage.settle();
}

/// `image` as the worker hands it over.
fn pixels(image: &image::RgbaImage) -> FileMedia {
    FileMedia::Image(DecodedImage {
        width: image.width(),
        height: image.height(),
        rgba: image.as_raw().clone().into(),
    })
}

/// Who owns `path`: `part`, if anyone.
fn owner(stage: &mut Stage, path: &str, part: Option<(&str, &str)>) {
    stage.emit(Event::FileOwner {
        path: path.to_owned(),
        part: part.map(|(item, slot)| FilePart {
            item: item.to_owned(),
            slot: slot.to_owned(),
        }),
    });
    stage.settle();
}

fn owned_picture(stage: &mut Stage) {
    let path = "art/slime.png";
    with_assets(stage, "art", &["shore.jpg", "slime.png", "torn.png"]);
    open(stage, path, MediaKind::Picture, 6_144);
    owner(stage, path, Some(("sprite/slime", "sprite_sheet")));
    let sheet = art::sheet(4, art::slime);
    read(stage, path, FileAsk::Picture, Ok(pixels(&sheet)));
    stage.drain_commands();
}

fn sound(stage: &mut Stage) {
    let path = "sfx/jump.wav";
    with_assets(stage, "sfx", &["coin.wav", "jump.wav"]);
    open(stage, path, MediaKind::Sound, 28_800);
    owner(stage, path, None);
    let track = TrackInfo {
        duration_ms: Some(1_800),
        peaks: art::peaks("jump"),
    };
    read(stage, path, FileAsk::Track, Ok(FileMedia::Track(track)));
    stage.drain_commands();
}

fn video(stage: &mut Stage) {
    let path = "clips/intro.mp4";
    with_assets(stage, "clips", &["intro.mp4"]);
    open(stage, path, MediaKind::Video, 2_400_000);
    owner(stage, path, Some(("sprite/hero", "intro_clip")));
    let track = TrackInfo {
        duration_ms: Some(12_400),
        peaks: Vec::new(),
    };
    read(stage, path, FileAsk::Track, Ok(FileMedia::Track(track)));
    let frame = art::video_frame(0);
    read(stage, path, FileAsk::Frame(0), Ok(pixels(&frame)));
    stage.drain_commands();
}

fn unowned_picture(stage: &mut Stage) {
    let path = "art/shore.jpg";
    with_assets(stage, "art", &["shore.jpg", "slime.png", "torn.png"]);
    open(stage, path, MediaKind::Picture, 182_000);
    owner(stage, path, None);
    let shore = art::shoreline(960, 540);
    read(stage, path, FileAsk::Picture, Ok(pixels(&shore)));
    stage.drain_commands();
}

fn damaged_picture(stage: &mut Stage) {
    let path = "art/torn.png";
    with_assets(stage, "art", &["shore.jpg", "slime.png", "torn.png"]);
    open(stage, path, MediaKind::Picture, 812);
    owner(stage, path, None);
    let why = "art/torn.png couldn't be read as a picture: Format error decoding Png: \
               unexpected end of data.";
    read(stage, path, FileAsk::Picture, Err(why.to_owned()));
    stage.drain_commands();
}

fn unreadable_video(stage: &mut Stage) {
    let path = "clips/intro.mp4";
    with_assets(stage, "clips", &["intro.mp4"]);
    open(stage, path, MediaKind::Video, 2_400_000);
    owner(stage, path, None);
    let track = TrackInfo {
        duration_ms: Some(12_400),
        peaks: Vec::new(),
    };
    read(stage, path, FileAsk::Track, Ok(FileMedia::Track(track)));
    let not_here = polywright_core::worker::VIDEO_NOT_HERE.to_owned();
    read(stage, path, FileAsk::Frame(0), Err(not_here));
    stage.drain_commands();
}
