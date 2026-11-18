//! Panels' media asks: the same ask while one is decoded shares its
//! decode and every asker hears, a decode with a bug still answers, and
//! the asks echo the `sha256` they were made at.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use polywright_core::Command;
use polywright_core::worker::{Event, PanelCommand, PanelEvent};
use polywright_testkit::wait_until;

use super::*;
use crate::tests::support::{Rig, Unit};

/// Ask for the picture in `brand_asset/shore`'s content at `sha256`, as
/// `panel`.
fn ask_picture(unit: &Unit, panel: &str, sha256: &str) {
    unit.service.panel(PanelCommand::LoadPicture {
        panel: panel.to_owned(),
        item: "brand_asset/shore".to_owned(),
        slot: "content".to_owned(),
        sha256: Some(sha256.to_owned()),
    });
}

/// The pictures answered so far, as (panel, sha256, error).
fn pictures(events: &[Event]) -> Vec<(String, Option<String>, String)> {
    events
        .iter()
        .filter_map(|event| match event {
            Event::Panel(PanelEvent::Picture {
                panel,
                sha256,
                picture,
                ..
            }) => Some((
                panel.clone(),
                sha256.clone(),
                picture.clone().err().unwrap_or_default(),
            )),
            _ => None,
        })
        .collect()
}

#[test]
fn the_same_ask_while_one_is_decoded_shares_its_decode() {
    let unit = Rig::new(Vec::new()).unit();
    let service = &unit.service;
    let gate = Arc::new(std::sync::Mutex::new(()));
    let decodes = Arc::new(AtomicUsize::new(0));
    let held = gate.lock().unwrap();
    {
        let (gate, decodes) = (Arc::clone(&gate), Arc::clone(&decodes));
        *lock(&service.panels.decoding) = Some(Arc::new(move || {
            decodes.fetch_add(1, Ordering::SeqCst);
            drop(gate.lock().unwrap());
        }));
    }
    ask_picture(&unit, "a", "s1");
    ask_picture(&unit, "a", "s1");
    ask_picture(&unit, "b", "s1");
    // At another fingerprint it is another decode.
    ask_picture(&unit, "a", "s2");
    assert_eq!(service.panels.media.asked(), 2);
    assert!(format!("{:?}", service.panels.media).contains("asked: 2"));
    drop(held);
    let mut seen = Vec::new();
    wait_until("every answer", &mut || {
        seen.extend(unit.link.drain());
        pictures(&seen).len() == 3
    });
    let mut answered = pictures(&seen);
    answered.sort();
    let shas: Vec<(&str, Option<&str>)> = answered
        .iter()
        .map(|(panel, sha, _)| (panel.as_str(), sha.as_deref()))
        .collect();
    assert_eq!(
        shas,
        [("a", Some("s1")), ("a", Some("s2")), ("b", Some("s1"))]
    );
    assert_eq!(decodes.load(Ordering::SeqCst), 2, "one decode per ask");
    assert_eq!(service.panels.media.asked(), 0);
}

#[test]
fn a_decode_with_a_bug_still_answers_every_asker() {
    let unit = Rig::new(Vec::new()).unit();
    let service = &unit.service;
    *lock(&service.panels.decoding) = Some(Arc::new(|| panic!("a bug in a decoder")));
    ask_picture(&unit, "a", "s1");
    service.panel(PanelCommand::LoadTrack {
        panel: "a".to_owned(),
        item: "brand_asset/shore".to_owned(),
        slot: "content".to_owned(),
        sha256: None,
    });
    let mut seen = Vec::new();
    wait_until("the answers and the notice", &mut || {
        seen.extend(unit.link.drain());
        let track = seen
            .iter()
            .any(|event| matches!(event, Event::Panel(PanelEvent::Track { .. })));
        track && !pictures(&seen).is_empty()
    });
    assert_eq!(pictures(&seen)[0].2, DECODE_BUG);
    let track = seen.iter().find_map(|event| match event {
        Event::Panel(PanelEvent::Track { track, .. }) => Some(track.clone()),
        _ => None,
    });
    assert_eq!(track.unwrap().unwrap_err(), DECODE_BUG);
    let told = seen.iter().any(|event| {
        matches!(event, Event::Notice { text, .. } if text.contains("decoding a panel's media"))
    });
    assert!(told, "the user is told of the bug");
    // Nothing is left waiting: the next ask decodes again.
    assert_eq!(service.panels.media.asked(), 0);
}

/// A second of 8 kHz mono 16-bit silence with one loud sample, as a WAV.
fn wav() -> Vec<u8> {
    let samples: Vec<i16> = (0..8_000)
        .map(|at| if at == 10 { 20_000 } else { 0 })
        .collect();
    let data: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
    let mut bytes = b"RIFF".to_vec();
    bytes.extend((36 + data.len() as u32).to_le_bytes());
    bytes.extend(b"WAVEfmt ");
    bytes.extend(16_u32.to_le_bytes());
    bytes.extend(1_u16.to_le_bytes());
    bytes.extend(1_u16.to_le_bytes());
    bytes.extend(8_000_u32.to_le_bytes());
    bytes.extend(16_000_u32.to_le_bytes());
    bytes.extend(2_u16.to_le_bytes());
    bytes.extend(16_u16.to_le_bytes());
    bytes.extend(b"data");
    bytes.extend((data.len() as u32).to_le_bytes());
    bytes.extend(data);
    bytes
}

/// Ask `ask` of the file `path`, and wait for what reading it gave.
fn read_file(unit: &Unit, path: &str, ask: FileAsk) -> Result<FileMedia, String> {
    unit.service.handle(Command::LoadFileMedia {
        path: path.to_owned(),
        read: 7,
        ask,
    });
    let mut got = None;
    wait_until("the file's media", &mut || {
        got = unit.link.drain().into_iter().find_map(|event| match event {
            Event::FileMedia {
                path: of,
                read: 7,
                ask: asked,
                media,
            } if of == path && asked == ask => Some(media),
            _ => None,
        });
        got.is_some()
    });
    got.unwrap()
}

#[test]
fn the_file_pages_media_is_read_by_its_path_or_says_why_not() {
    let unit = Rig::new(Vec::new()).unit();
    let root = unit.rig.project.root.clone();
    for folder in ["art", "sfx", "clips"] {
        std::fs::create_dir_all(root.join(folder)).unwrap();
    }
    std::fs::write(root.join("art/hero.png"), crate::tests::support::png()).unwrap();
    std::fs::write(root.join("art/torn.png"), b"\x89PNG not really").unwrap();
    std::fs::write(root.join("sfx/beep.wav"), wav()).unwrap();
    std::fs::write(root.join("sfx/torn.wav"), b"RIFF\0\0").unwrap();
    std::fs::write(root.join("clips/torn.mp4"), b"not a movie").unwrap();
    // A name the panels' rules refuse and the editor opens reads all the same.
    std::fs::write(root.join("hero:v2.png"), crate::tests::support::png()).unwrap();
    let named = read_file(&unit, "hero:v2.png", FileAsk::Picture);
    assert!(matches!(named, Ok(FileMedia::Image(_))), "{named:?}");
    let Ok(FileMedia::Image(picture)) = read_file(&unit, "art/hero.png", FileAsk::Picture) else {
        panic!("the picture decodes");
    };
    assert_eq!((picture.width, picture.height), (1, 1));
    let torn = read_file(&unit, "art/torn.png", FileAsk::Picture).unwrap_err();
    assert!(torn.contains("couldn't be read as a picture"), "{torn}");
    let gone = read_file(&unit, "art/gone.png", FileAsk::Picture).unwrap_err();
    assert_eq!(gone, crate::editor::not_there("art/gone.png"));
    std::fs::create_dir(root.join("art/folder.png")).unwrap();
    let folder = read_file(&unit, "art/folder.png", FileAsk::Picture).unwrap_err();
    assert!(folder.contains("is a folder"), "{folder}");
    let Ok(FileMedia::Track(track)) = read_file(&unit, "sfx/beep.wav", FileAsk::Track) else {
        panic!("the sound reads");
    };
    assert_eq!(track.duration_ms, Some(1_000));
    assert!(!track.peaks.is_empty());
    let torn = read_file(&unit, "sfx/torn.wav", FileAsk::Track).unwrap_err();
    assert!(torn.starts_with("sfx/torn.wav: "), "{torn}");
    // A file that isn't there is said one way, whatever was asked.
    for (path, ask) in [
        ("sfx/gone.wav", FileAsk::Track),
        ("clips/gone.mp4", FileAsk::Frame(0)),
    ] {
        let gone = read_file(&unit, path, ask).unwrap_err();
        assert_eq!(gone, crate::editor::not_there(path));
    }
    assert!(read_file(&unit, "clips/torn.mp4", FileAsk::Frame(0)).is_err());
}

#[test]
fn a_bug_reading_the_file_pages_media_still_answers_and_is_told() {
    let unit = Rig::new(Vec::new()).unit();
    *lock(&unit.service.panels.decoding) = Some(Arc::new(|| panic!("a bug in a decoder")));
    unit.service
        .load_file_media("art/hero.png".to_owned(), 1, FileAsk::Picture);
    let mut seen = Vec::new();
    wait_until("the answer and the notice", &mut || {
        seen.extend(unit.link.drain());
        let told = seen.iter().any(|event| {
            matches!(event, Event::Notice { text, .. } if text.contains("picture, sound or video"))
        });
        let answered = seen.iter().any(
            |event| matches!(event, Event::FileMedia { media: Err(why), .. } if why == DECODE_BUG),
        );
        told && answered
    });
}

#[test]
fn every_media_name_the_editor_opens_is_one_the_worker_reads() {
    use polywright_core::project_file::{MEDIA, MediaKind};
    for (extension, kind, _) in MEDIA {
        let read = match kind {
            MediaKind::Picture => crate::pictures::DECODED.contains(&extension),
            MediaKind::Sound => {
                track::SOUNDS.contains(&extension) || track::MOVIES.contains(&extension)
            }
            MediaKind::Video => track::MOVIES.contains(&extension),
        };
        assert!(read, "{extension} opens as a {kind:?} nothing reads");
    }
}
