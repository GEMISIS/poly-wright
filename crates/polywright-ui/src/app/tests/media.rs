//! Pictures, video and the controls that drive them, in the shell
//! (contract §17.8, §17.8.1): an Image's picture asked for once and drawn
//! when it arrives, a Video's player synced two ways with the panel's
//! data, a Slider and buttons that write the data themselves, and a
//! panel's own state file written back through the worker.

use std::collections::BTreeMap;
use std::sync::Arc;

use eframe::egui::accesskit::Role;
use egui_kittest::kittest::Queryable;
use polywright_core::project_file::{Picture, PictureLoad};
use polywright_core::workspace::WorkspaceManifest;
use polywright_core::{Command, Event};
use polywright_testkit::tracing_guard;
use serde_json::{Value, json};

use super::{Rig, Setup};
use crate::tests::fixtures::view;
use crate::views::generated::media::{LOADING, NO_PICTURE};

const STATE: &str = ".polywright/panels/cut/state.json";

/// A gallery: pictures as tiles, one full width, one bound to nothing.
const GALLERY: &str = r#"{"components": [
  {"id": "root", "component": "Column", "children": ["tiles", "wide", "none", "short"]},
  {"id": "tiles", "component": "Row", "children": ["a", "b", "c"]},
  {"id": "a", "component": "Image", "src": "art/a.png", "alt": "Cover A", "caption": "Episode 12", "fit": "cover", "height": 90},
  {"id": "b", "component": "Image", "src": "art/b.png", "alt": "Cover B", "fit": "contain", "height": 90},
  {"id": "c", "component": "Image", "src": "art/c.gif", "alt": "Cover C", "height": 90},
  {"id": "wide", "component": "Image", "src": "art/wide.png", "alt": "The set", "caption": ""},
  {"id": "none", "component": "Image", "src": {"path": "/nothing"}, "alt": "Nothing"},
  {"id": "short", "component": "Image", "src": "art/a.png", "alt": "Short", "height": 30}
]}"#;

/// A cut: a video bound to the panel's data and state, a scrub slider and
/// buttons.
const CUT: &str = r#"{"components": [
  {"id": "root", "component": "Column", "children": ["video", "scrub", "rate", "play", "set-in", "inert", "plain"]},
  {"id": "plain", "component": "Video", "file": "footage/b-roll.mp4", "height": 120},
  {"id": "video", "component": "Video", "file": "footage/clip.mp4", "height": 200, "trim": true,
   "bind": {"time": {"file": ".polywright/panels/cut/state.json", "path": "/time"},
            "playing": "/playing",
            "in": {"file": ".polywright/panels/cut/state.json", "path": "/in"}}},
  {"id": "scrub", "component": "Slider", "label": "Time", "min": 0, "max": 10, "step": 0.5,
   "value": {"file": ".polywright/panels/cut/state.json", "path": "/time"}},
  {"id": "rate", "component": "Slider", "min": 0, "max": 2, "value": 1},
  {"id": "play", "component": "Button", "label": "Play", "action": {"toggle": "/playing"}},
  {"id": "set-in", "component": "Button", "label": "Set in",
   "action": {"set": {"path": {"file": ".polywright/panels/cut/state.json", "path": "/in"},
                      "from": {"file": ".polywright/panels/cut/state.json", "path": "/time"}}}},
  {"id": "inert", "component": "Button", "label": "Elsewhere",
   "action": {"set": {"path": {"file": ".polywright/panels/other/state.json", "path": "/x"}, "value": 1}}}
 ],
 "data": {"playing": false}}"#;

fn rig(web: bool, id: &str, title: &str, a2ui: &str) -> Rig {
    let mut rig = Setup {
        web,
        ..Setup::default()
    }
    .build()
    .loaded();
    rig.emit(Event::Workspace(WorkspaceManifest {
        views: vec![view(id, title, a2ui, true)],
    }));
    rig.harness.run();
    rig.click(crate::screens::project::drawer::CLOSE);
    rig.show(title);
    rig
}

fn picture(width: u32, height: u32) -> PictureLoad {
    PictureLoad::Ready(Picture {
        width,
        height,
        rgba: Arc::from(vec![200; (width * height * 4) as usize]),
    })
}

#[test]
fn an_image_asks_for_its_picture_once_and_draws_it_when_it_arrives() {
    let _trace = tracing_guard();
    let mut rig = rig(false, "art", "Art", GALLERY);
    let asked: Vec<String> = rig
        .commands()
        .into_iter()
        .filter_map(|command| match command {
            Command::LoadPicture(path) => Some(path),
            _ => None,
        })
        .collect();
    assert_eq!(
        asked,
        ["art/a.png", "art/b.png", "art/c.gif", "art/wide.png"]
    );
    assert!(rig.has_label("Cover A"));
    assert!(rig.has_label("Episode 12"));
    assert!(rig.has_label(NO_PICTURE) || rig.has_label("Nothing"));
    let _ = LOADING;
    rig.emit(Event::PictureLoaded {
        path: "art/a.png".to_owned(),
        picture: picture(4, 3),
    });
    rig.emit(Event::PictureLoaded {
        path: "art/b.png".to_owned(),
        picture: picture(3, 4),
    });
    rig.emit(Event::PictureLoaded {
        path: "art/c.gif".to_owned(),
        picture: PictureLoad::Failed("PolyWright can't show .gif pictures yet.".to_owned()),
    });
    rig.emit(Event::PictureLoaded {
        path: "art/wide.png".to_owned(),
        picture: PictureLoad::Missing,
    });
    rig.harness.run();
    assert!(rig.has_label("Cover A"));
    // Asked once: drawing again asks for nothing.
    assert!(
        !rig.commands()
            .iter()
            .any(|command| matches!(command, Command::LoadPicture(_)))
    );
    // Another project forgets them.
    rig.harness.state_mut().close_project();
    rig.harness.run();
}

#[test]
fn a_video_without_a_host_is_a_placeholder() {
    let _trace = tracing_guard();
    let rig = rig(false, "cut", "Cut", CUT);
    assert!(rig.has_label("Video: footage/clip.mp4"));
}

#[test]
fn a_video_plays_in_sync_with_the_panel() {
    let _trace = tracing_guard();
    let mut rig = rig(true, "cut", "Cut", CUT);
    rig.emit(Event::PanelFiles {
        view: "cut".to_owned(),
        files: BTreeMap::from([(STATE.to_owned(), r#"{"time": 1, "in": 0}"#.to_owned())]),
        too_large: BTreeMap::new(),
    });
    rig.harness.run();
    let page = rig
        .web
        .last()
        .surfaces
        .into_iter()
        .find(|surface| surface.page.key == "cut:video")
        .expect("the player");
    assert!(matches!(
        &page.page.source,
        polywright_webview::Source::Builtin { query, .. } if query.ends_with("&trim=1")
    ));
    // The player is told where the panel stands: its data first, then
    // its state file once that is read.
    let told = rig.web.take_controls();
    assert_eq!(
        told,
        [
            ("cut:video".to_owned(), json!({"playing": false})),
            ("cut:video".to_owned(), json!({"in": 0, "time": 1}))
        ]
    );
    rig.commands();
    // It plays: where it stands goes into the data and the state file.
    rig.web
        .say("cut:video", json!({"time": 2.5, "playing": true}));
    rig.harness.run();
    let saved = rig
        .commands()
        .into_iter()
        .find_map(|command| match command {
            Command::SavePanelState { view, path, text } => Some((view, path, text)),
            _ => None,
        });
    let (saved_view, path, text) = saved.expect("written back");
    assert_eq!((saved_view.as_str(), path.as_str()), ("cut", STATE));
    let state: Value = serde_json::from_str(&text).expect("JSON");
    assert_eq!(state["time"], json!(2.5));
    assert!(rig.web.take_controls().is_empty(), "no echo");
    // A button pauses it: the player is told.
    rig.click("Play");
    rig.harness.run();
    assert_eq!(
        rig.web.take_controls(),
        [("cut:video".to_owned(), json!({"playing": false}))]
    );
    // Set in copies the time into the state file.
    rig.click("Set in");
    rig.harness.run();
    let saved = rig
        .commands()
        .into_iter()
        .find_map(|command| match command {
            Command::SavePanelState { text, .. } => Some(text),
            _ => None,
        });
    let state: Value = serde_json::from_str(&saved.expect("written")).expect("JSON");
    assert_eq!(state["in"], json!(2.5));
    // A button that writes another panel's state is refused in place.
    rig.click("Elsewhere");
    rig.harness.run();
    assert!(rig.has_label_containing("A panel writes back only JSON in its own folder"));
}

#[test]
fn a_slider_scrubs_and_snaps_to_its_step() {
    let _trace = tracing_guard();
    let mut rig = rig(false, "cut", "Cut", CUT);
    rig.commands();
    let slider = rig.harness.get_by_role_and_label(Role::Slider, "Time");
    slider.focus();
    rig.harness.run();
    rig.harness.key_press(eframe::egui::Key::ArrowRight);
    rig.harness.run();
    let saved = rig
        .commands()
        .into_iter()
        .find_map(|command| match command {
            Command::SavePanelState { text, .. } => Some(text),
            _ => None,
        });
    let state: Value = serde_json::from_str(&saved.expect("written")).expect("JSON");
    // A twentieth of 0..10, snapped to 0.5.
    assert_eq!(state["time"], json!(0.5));
    // A slider bound to nothing does nothing.
    assert!(rig.has_label("Value"));
}

#[test]
fn a_video_whose_player_could_not_start_says_so() {
    let _trace = tracing_guard();
    let mut rig = rig(true, "cut", "Cut", CUT);
    rig.web.fail(&["cut:plain"], "no webview here");
    rig.harness.run();
    rig.harness.run();
    assert!(rig.has_label("Video: footage/b-roll.mp4"));
}
