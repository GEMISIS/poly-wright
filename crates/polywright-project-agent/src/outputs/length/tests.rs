use leviath_core::mime::MimeRegistry;
use panel_spec::path::ProjectPath;
use polywright_core::kind::{KindDef, KindId};
use polywright_testkit::TempProject;
use serde_json::json;

use super::*;

/// A mono 16-bit WAV of `seconds` at 8 kHz, silent.
fn wav(seconds: u32) -> Vec<u8> {
    let rate = 8000_u32;
    let data = vec![0_u8; (rate * seconds * 2) as usize];
    let mut out = b"RIFF".to_vec();
    out.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16_u32.to_le_bytes());
    out.extend_from_slice(&1_u16.to_le_bytes());
    out.extend_from_slice(&1_u16.to_le_bytes());
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&(rate * 2).to_le_bytes());
    out.extend_from_slice(&2_u16.to_le_bytes());
    out.extend_from_slice(&16_u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend(data);
    out
}

/// Live run 9's track kind: a length in seconds, another in ms.
fn catalog() -> KindCatalog {
    let mut track = KindDef::new(KindId::new("track").unwrap(), "Track");
    track.fields = Some(json!({"properties": {
        "duration": {"type": "number", "format": "unit:seconds"},
        "tempo": {"type": "integer", "format": "unit:bpm"},
        "title": {"type": "string"},
        "notes": {"type": "string", "format": "textarea"},
    }}));
    let mut clip = KindDef::new(KindId::new("clip").unwrap(), "Clip");
    clip.fields = Some(json!({"properties": {"length": {"type": "number", "format": "unit:ms"}}}));
    let plain = KindDef::new(KindId::new("plain").unwrap(), "Plain");
    KindCatalog::with_project(vec![track, clip, plain]).0
}

/// An item of `kind` with `fields`, and a part of it at `path` holding
/// `bytes`, written in `dir`.
fn landed(
    dir: &Path,
    kind: &str,
    fields: Value,
    (path, bytes): (&str, Vec<u8>),
) -> (ItemRecord, PartRef) {
    let mut item = ItemRecord::new(
        KindId::new(kind).unwrap(),
        polywright_core::ItemId("pond".into()),
    );
    item.fields = fields.as_object().unwrap().clone().into_iter().collect();
    std::fs::write(dir.join(path), &bytes).unwrap();
    let part = PartRef::detect(
        "audio",
        ProjectPath::new(path).unwrap(),
        bytes,
        &MimeRegistry::builtin(),
    );
    (item, part)
}

#[test]
fn a_sound_that_runs_off_its_item_s_length_is_said_and_the_field_kept() {
    // Live run 9's track asked for 20 seconds and its clip ran 30.7.
    let project = TempProject::new();
    let dir = project.path();
    let (item, part) = landed(
        dir,
        "track",
        json!({"duration": 1, "tempo": 120}),
        ("a.wav", wav(3)),
    );
    assert_eq!(
        mismatch(&catalog(), &item, &part, dir).as_deref(),
        Some(
            "track/pond's audio runs 3.0 s, but its duration asks for 1 s. PolyWright kept \
             duration as it was: make the audio again to match it, or set duration to 3.0."
        )
    );
    assert_eq!(item.fields["duration"], json!(1));
    // Within a second, it matches.
    let (item, part) = landed(dir, "track", json!({"duration": 2.5}), ("b.wav", wav(3)));
    assert_eq!(mismatch(&catalog(), &item, &part, dir), None);
    // A length in milliseconds is read as such.
    let (item, part) = landed(dir, "clip", json!({"length": 500}), ("c.wav", wav(3)));
    let said = mismatch(&catalog(), &item, &part, dir).unwrap();
    assert!(
        said.contains("runs 3000 ms, but its length asks for 500 ms"),
        "{said}"
    );
}

#[test]
fn nothing_is_said_without_a_length_to_check() {
    let project = TempProject::new();
    let dir = project.path();
    let catalog = catalog();
    // No length asked, no length field, or a kind with no fields.
    let (item, part) = landed(dir, "track", json!({"tempo": 120}), ("a.wav", wav(3)));
    assert_eq!(mismatch(&catalog, &item, &part, dir), None);
    let (item, part) = landed(dir, "track", json!({"duration": "1"}), ("a.wav", wav(3)));
    assert_eq!(mismatch(&catalog, &item, &part, dir), None);
    let (item, part) = landed(dir, "plain", json!({"duration": 1}), ("b.wav", wav(3)));
    assert_eq!(mismatch(&catalog, &item, &part, dir), None);
    // No sound, or one that can't be read.
    let (item, part) = landed(
        dir,
        "track",
        json!({"duration": 1}),
        ("c.txt", b"hi".to_vec()),
    );
    assert_eq!(mismatch(&catalog, &item, &part, dir), None);
    let mut broken = wav(3);
    broken.truncate(30);
    let (item, part) = landed(dir, "track", json!({"duration": 1}), ("d.wav", broken));
    assert_eq!(mismatch(&catalog, &item, &part, dir), None);
    // A sound with nothing in it can't be measured either.
    let (item, part) = landed(dir, "track", json!({"duration": 1}), ("g.wav", wav(0)));
    assert_eq!(part.blob.mime_type.as_str(), "audio/wav");
    assert_eq!(mismatch(&catalog, &item, &part, dir), None);
    // A movie that isn't one.
    let (item, part) = landed(
        dir,
        "track",
        json!({"duration": 1}),
        ("f.mp4", b"not a movie".to_vec()),
    );
    assert_eq!(mismatch(&catalog, &item, &part, dir), None);
}

#[test]
fn a_sound_s_contract_says_its_length_in_typed_seconds() {
    // An `audio@1` part's spec gives `seconds`, a number: no free-text
    // unit on a field decides it.
    let mut song = KindDef::new(KindId::new("song").unwrap(), "Song");
    let part: polywright_core::kind::PartSlot = serde_json::from_value(json!({
        "name": "audio", "accepts": ["audio/*"], "contract": "audio@1", "spec": {"seconds": 1}
    }))
    .unwrap();
    song.parts.push(part.clone());
    // A sound whose contract says no length.
    let mut noise = KindDef::new(KindId::new("noise").unwrap(), "Noise");
    noise.parts.push(polywright_core::kind::PartSlot {
        spec: serde_json::Map::new(),
        ..part
    });
    let catalog = KindCatalog::with_project(vec![song, noise]).0;
    let project = TempProject::new();
    let dir = project.path();
    let (item, part) = landed(dir, "song", json!({}), ("a.wav", wav(3)));
    let said = mismatch(&catalog, &item, &part, dir).unwrap();
    assert!(
        said.contains("runs 3.0 s, but its seconds asks for 1 s"),
        "{said}"
    );
    // The item's own seconds win; one that breaks the spec says nothing.
    let (item, part) = landed(dir, "song", json!({"seconds": 3}), ("b.wav", wav(3)));
    assert_eq!(mismatch(&catalog, &item, &part, dir), None);
    let (item, part) = landed(dir, "song", json!({"seconds": "x"}), ("c.wav", wav(3)));
    assert_eq!(mismatch(&catalog, &item, &part, dir), None);
    // An item of a kind the catalog hasn't asks for nothing.
    let (item, part) = landed(dir, "ghost", json!({}), ("d.wav", wav(3)));
    assert_eq!(mismatch(&catalog, &item, &part, dir), None);
    let (item, part) = landed(dir, "noise", json!({}), ("e.wav", wav(3)));
    assert_eq!(mismatch(&catalog, &item, &part, dir), None);
}
