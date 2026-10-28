//! Panels' media asks: the same ask while one is decoded shares its
//! decode and every asker hears, a decode with a bug still answers, and
//! the asks echo the `sha256` they were made at.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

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

#[test]
fn only_media_commands_are_media_asks() {
    let cancel = PanelCommand::Cancel {
        panel: "a".to_owned(),
        run: 1,
    };
    assert_eq!(Ask::of(cancel.clone()), Err(cancel));
    let layer = PanelCommand::LoadLayer {
        panel: "a".to_owned(),
        item: "art/a".to_owned(),
        slot: "content".to_owned(),
        layer: "l".to_owned(),
    };
    let (panel, ask) = Ask::of(layer).unwrap();
    assert_eq!(panel, "a");
    assert!(matches!(ask, Ask::Layer { .. }));
}
