//! Play on a sound plays it: the file page's sound and a panel's, through
//! the fake sound output. Play plays the file the worker read from the
//! playhead; pause, step and drag are heard; leaving the view, a changed
//! file and another Play stop it; nothing plays on its own; a muted
//! interface still plays; with no output it says so.

use std::path::PathBuf;
use std::sync::Arc;

use egui_kittest::kittest::{NodeT, Queryable};
use panel_egui::packs::transport::{FORWARD, PAUSE, PLAY};
use panel_spec::slice::{ModelSlice, PartStatus, Playback, SliceItem, SlicePart, ViewState};
use polywright_audio::{Heard, NO_OUTPUT};
use polywright_core::project_file::{FileContent, MediaKind};
use polywright_core::worker::{
    FileAsk, FileMedia, HostedPanel, ModelSnapshot, PanelCommand, PanelEvent, TrackInfo,
};
use polywright_core::workspace::WorkspaceManifest;
use polywright_core::{Command, Event};
use polywright_testkit::tracing_guard;
use serde_json::Value;

use super::media_files::{SOUND, read, shown};
use super::{Rig, Setup, SoundAsk};
use crate::tests::fixtures::view;

/// Where the worker read the jump sound.
fn jump_path() -> PathBuf {
    PathBuf::from("/project/sfx/jump.wav")
}

/// The jump sound as the worker read it: two and a half seconds, with
/// sound to play.
fn jump() -> FileMedia {
    FileMedia::Track(TrackInfo {
        duration_ms: Some(2_500),
        peaks: vec![0.2, 0.9, 0.4, 0.6],
        sound: Some(jump_path()),
    })
}

/// The file page on the jump sound, read.
fn jump_page() -> Rig {
    let mut rig = shown(SOUND, MediaKind::Sound, 44_100);
    read(&mut rig, SOUND, FileAsk::Track, Ok(jump()));
    rig
}

#[test]
fn play_plays_the_file_the_worker_read_and_the_playhead_follows_it() {
    let _trace = tracing_guard();
    let mut rig = jump_page();
    // The interface's own sounds are off: a file still plays.
    rig.harness.state_mut().prefs.background_chime = false;
    rig.harness.state_mut().prefs.volume = 0.0;
    assert!(rig.sound.take().is_empty(), "nothing plays on its own");
    rig.click(PLAY);
    assert_eq!(rig.sound.take(), [SoundAsk::Play(jump_path(), 0)]);
    rig.sound.hear(Heard::Playing(1_250));
    steps(&mut rig);
    assert!(rig.has_label_containing("0:01.2 / 0:02.5"));
    // Pause stops it where it was heard; a step is only the playhead.
    rig.click(PAUSE);
    assert_eq!(rig.sound.take(), [SoundAsk::Stop]);
    rig.click(FORWARD);
    assert!(rig.sound.take().is_empty());
    rig.click(PLAY);
    assert_eq!(rig.sound.take(), [SoundAsk::Play(jump_path(), 1_350)]);
    // At its end the playhead rests there, and Play starts it over.
    rig.sound.hear(Heard::Ended(2_500));
    steps(&mut rig);
    assert!(rig.has_label(PLAY));
    assert!(rig.has_label_containing("0:02.5 / 0:02.5"));
    rig.click(PLAY);
    assert_eq!(rig.sound.take(), [SoundAsk::Play(jump_path(), 0)]);
}

#[test]
fn leaving_the_sound_or_its_file_changing_stops_it() {
    let _trace = tracing_guard();
    let mut rig = jump_page();
    rig.click(PLAY);
    assert_eq!(rig.sound.take(), [SoundAsk::Play(jump_path(), 0)]);
    // The file changed on disk: it is read afresh, and what played stops.
    rig.emit(Event::FileChanged {
        path: SOUND.to_owned(),
        content: FileContent::Media {
            size: 48_000,
            media: MediaKind::Sound,
        },
        by: None,
    });
    steps(&mut rig);
    assert_eq!(rig.sound.take(), [SoundAsk::Stop]);
    read(&mut rig, SOUND, FileAsk::Track, Ok(jump()));
    rig.click(PLAY);
    assert_eq!(rig.sound.take(), [SoundAsk::Play(jump_path(), 0)]);
    // Another page.
    rig.project_screen_mut().ui_state.page = crate::views::Page::ProjectStart;
    steps(&mut rig);
    assert_eq!(rig.sound.take(), [SoundAsk::Stop]);
}

#[test]
fn with_no_sound_output_it_says_so_and_the_playhead_still_moves() {
    let _trace = tracing_guard();
    let mut rig = jump_page();
    rig.sound.silence();
    assert!(!rig.has_label(NO_OUTPUT));
    rig.click(PLAY);
    assert!(rig.has_label(NO_OUTPUT));
    assert!(rig.has_label(PAUSE), "it plays by the clock");
    assert!(rig.sound.take().is_empty());
    // By the clock it reaches the end and rests there: the time says the
    // end, and only the end (the caption leaves the time to the
    // transport), and Play is offered.
    for _ in 0..20 {
        rig.harness.step();
    }
    assert!(rig.has_label(PLAY));
    assert!(rig.has_label_containing("0:02.5 / 0:02.5"));
    assert!(!rig.has_label_containing("0:00.0 / 0:02.5"));
}

#[test]
fn a_play_before_the_output_opens_waits_for_it_and_plays_from_where_pressed() {
    let _trace = tracing_guard();
    let mut rig = jump_page();
    rig.sound.opening(true);
    rig.click(PLAY);
    steps(&mut rig);
    assert!(rig.sound.take().is_empty(), "it waits");
    assert!(
        rig.has_label_containing("0:00.0 / 0:02.5"),
        "held where pressed"
    );
    assert!(!rig.has_label(NO_OUTPUT));
    rig.sound.opening(false);
    steps(&mut rig);
    assert_eq!(rig.sound.take(), [SoundAsk::Play(jump_path(), 0)]);
}

#[test]
fn a_sound_with_nothing_to_play_keeps_the_clock() {
    let _trace = tracing_guard();
    let mut rig = shown(SOUND, MediaKind::Sound, 44_100);
    let silent = TrackInfo {
        duration_ms: Some(2_500),
        peaks: Vec::new(),
        sound: None,
    };
    read(
        &mut rig,
        SOUND,
        FileAsk::Track,
        Ok(FileMedia::Track(silent)),
    );
    rig.click(PLAY);
    assert!(rig.has_label(PAUSE));
    assert!(rig.sound.take().is_empty());
}

/// A panel with a sound and its transport.
const PANEL: &str = "
panel_id: brand
title: Brand Assets
layout: { single: take }
components:
  - slot: take
    component: view.audio
    bind: { item: brand_asset/take }
    controllers: [ctl.transport]
";

/// The panel's sound, `brand_asset/take`, its file fingerprinted `sha`.
fn take(sha: &str) -> SliceItem {
    let mut item = SliceItem::new("brand_asset", "take");
    item.parts.push(SlicePart {
        sha256: Some(sha.to_owned()),
        status: PartStatus::Made,
        ..SlicePart::made("content", "audio/take.wav", "audio/wav")
    });
    item
}

/// Where the worker read the panel's sound.
fn take_path() -> PathBuf {
    PathBuf::from("/project/audio/take.wav")
}

/// A loaded rig showing the panel, saved as `saved`, its slice and its
/// sound answered; and the keys its slice was asked by.
fn panel(saved: Option<ViewState>) -> (Rig, Vec<String>) {
    let mut rig = Setup::default().build().loaded();
    let doc = serde_json::to_string(&panel_spec::from_yaml::<Value>(PANEL).unwrap()).unwrap();
    rig.emit(Event::Workspace(WorkspaceManifest {
        views: vec![view("brand", "Brand Assets", &doc, true)],
    }));
    rig.emit(Event::Panel(PanelEvent::Model(Arc::new(
        ModelSnapshot::default(),
    ))));
    let spec = panel_spec::parse_panel(PANEL).unwrap();
    rig.emit(Event::Panel(PanelEvent::Listed(vec![HostedPanel {
        id: "brand".to_owned(),
        title: "Brand Assets".to_owned(),
        spec: Some(Arc::new(spec)),
        errors: Vec::new(),
        saved,
        can_update: false,
    }])));
    steps(&mut rig);
    rig.click(crate::screens::project::drawer::CLOSE);
    rig.harness
        .query_all_by_label("Brand Assets")
        .find(|node| node.accesskit_node().role() == eframe::egui::accesskit::Role::Tab)
        .expect("the nav row")
        .click();
    steps(&mut rig);
    let keys: Vec<String> = panel_commands(&rig)
        .into_iter()
        .filter_map(|command| match command {
            PanelCommand::Resolve { requests, .. } => Some(requests),
            _ => None,
        })
        .flatten()
        .map(|request| request.key)
        .collect();
    slice(&mut rig, &keys, ("sha-take", 0));
    heard_take(&mut rig, "sha-take");
    (rig, keys)
}

/// The worker's slices for `keys`: the sound at `sha`, read at
/// `generation`.
fn slice(rig: &mut Rig, keys: &[String], (sha, generation): (&str, u64)) {
    let slices = keys
        .iter()
        .map(|key| (key.clone(), ModelSlice::Item { item: take(sha) }))
        .collect();
    rig.emit(Event::Panel(PanelEvent::Slices {
        panel: "brand".to_owned(),
        slices,
        generation,
    }));
    steps(rig);
}

/// The worker read the panel's sound at `sha`.
fn heard_take(rig: &mut Rig, sha: &str) {
    rig.emit(Event::Panel(PanelEvent::Track {
        panel: "brand".to_owned(),
        item: "brand_asset/take".to_owned(),
        slot: "content".to_owned(),
        track: Ok(TrackInfo {
            duration_ms: Some(3_000),
            peaks: vec![0.2, 0.9, 0.4],
            sound: Some(take_path()),
        }),
        sha256: Some(sha.to_owned()),
    }));
    steps(rig);
}

/// Draw a few frames: a pending slice spins, so the shell never settles
/// on its own.
fn steps(rig: &mut Rig) {
    for _ in 0..4 {
        rig.harness.step();
    }
}

/// The panel commands sent since the last call.
fn panel_commands(rig: &Rig) -> Vec<PanelCommand> {
    rig.commands()
        .into_iter()
        .filter_map(|command| match command {
            Command::Panel(command) => Some(command),
            _ => None,
        })
        .collect()
}

#[test]
fn a_panels_sound_plays_from_its_playhead() {
    let _trace = tracing_guard();
    let (mut rig, _) = panel(None);
    assert!(rig.has_label("Timeline, 0:03.0"));
    rig.click(PLAY);
    assert_eq!(rig.sound.take(), [SoundAsk::Play(take_path(), 0)]);
    rig.sound.hear(Heard::Playing(2_000));
    steps(&mut rig);
    assert!(rig.has_label_containing("0:02.0 / 0:03.0"));
    // The window closing stops it.
    eframe::App::on_exit(rig.harness.state_mut());
    assert_eq!(rig.sound.take(), [SoundAsk::Stop]);
}

#[test]
fn a_panel_saved_playing_starts_nothing_and_rests() {
    let _trace = tracing_guard();
    let mut saved = ViewState::default();
    saved.playback.insert(
        "take".to_owned(),
        Playback {
            position_ms: 500,
            playing: true,
        },
    );
    let (mut rig, keys) = panel(Some(saved));
    assert!(rig.sound.take().is_empty(), "nothing plays on load");
    assert!(rig.has_label(PLAY), "it rests");
    let saves: Vec<Playback> = panel_commands(&rig)
        .into_iter()
        .filter_map(|command| match command {
            PanelCommand::SaveViewState { state, .. } => state.playback.get("take").copied(),
            _ => None,
        })
        .collect();
    assert_eq!(
        saves.last(),
        Some(&Playback {
            position_ms: 500,
            playing: false
        })
    );
    // Its file read afresh while it plays stops it.
    rig.click(PLAY);
    assert_eq!(rig.sound.take(), [SoundAsk::Play(take_path(), 500)]);
    slice(&mut rig, &keys, ("sha-take", 1));
    assert!(rig.sound.take().is_empty(), "the same file plays on");
    slice(&mut rig, &keys, ("sha-new", 2));
    assert_eq!(rig.sound.take(), [SoundAsk::Stop]);
    // Read afresh, it rests where it stopped, and plays again from there.
    heard_take(&mut rig, "sha-new");
    assert!(rig.has_label(PLAY));
}
