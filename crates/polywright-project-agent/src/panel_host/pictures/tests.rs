//! A panel's ask for a file in an item's slot, read the way the panel reads
//! the address: a sprite's slot holds its index, its key pose and its
//! sheet, in that order; a slot may hold a sound or a video beside a
//! picture.

use std::io::Cursor;

use image::{ImageFormat, Rgba, RgbaImage};
use leviath_core::mime::{MimeRegistry, MimeType};
use panel_spec::path::ProjectPath;
use panel_spec::slice::SliceItem;
use polywright_context::ItemStore;
use polywright_context::ids::ItemId;
use polywright_context::item::{ItemKey, ItemRecord, PartRef};
use polywright_context::kind::KindId;
use polywright_context::query::slice_item;
use polywright_context::testing::Seed;
use polywright_core::worker::{Event, PanelCommand, PanelEvent};

use crate::panel_host::tests::wait_for;
use crate::panel_host::track::{self, part_path};
use crate::tests::support::{Rig, Unit};

/// A PNG `width` by `height`.
fn png(width: u32, height: u32) -> Vec<u8> {
    let mut out = Cursor::new(Vec::new());
    RgbaImage::from_pixel(width, height, Rgba([9, 9, 9, 255]))
        .write_to(&mut out, ImageFormat::Png)
        .unwrap();
    out.into_inner()
}

/// A second of silence as a WAV file.
fn wav() -> Vec<u8> {
    let samples = 8000u32;
    let mut out = b"RIFF".to_vec();
    out.extend((36 + samples * 2).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16u32.to_le_bytes());
    out.extend([1, 0, 1, 0]);
    out.extend(8000u32.to_le_bytes());
    out.extend(16000u32.to_le_bytes());
    out.extend([2, 0, 16, 0]);
    out.extend(b"data");
    out.extend((samples * 2).to_le_bytes());
    out.extend(vec![0u8; (samples * 2) as usize]);
    out
}

/// A sprite's index naming `sheet`.
fn index(sheet: &str) -> Vec<u8> {
    format!(
        r#"{{"frame_size":"4x4","fps":8,"storage":"sheet","sheet":"{sheet}","key":"one-sprite-key.png","states":[{{"name":"idle","loop":true,"frames":[{{"x":0,"y":0}}]}}]}}"#
    )
    .into_bytes()
}

/// A unit with the item `figure/one` whose `slot` holds `files`
/// (path, bytes) in that order, written to the project.
fn unit_with(slot: &str, files: Vec<(&str, Vec<u8>)>) -> Unit {
    let unit = Rig::new(Vec::new()).unit();
    let root = unit.service.project.root.clone();
    let registry = MimeRegistry::builtin();
    let mut record = ItemRecord::new(KindId::new("figure").unwrap(), ItemId("one".to_owned()));
    std::fs::create_dir_all(root.join("art")).unwrap();
    for (path, bytes) in files {
        std::fs::write(root.join(path), &bytes).unwrap();
        let path = ProjectPath::new(path).unwrap();
        record
            .parts
            .push(PartRef::detect(slot, path, bytes, &registry));
    }
    unit.rig.store.save_item(&record).unwrap();
    unit
}

/// A unit whose `sprite` slot holds, in this order, its index (naming the
/// sheet), a 4x4 key pose and a 12x8 sheet.
fn unit() -> Unit {
    unit_with(
        "sprite",
        vec![
            ("art/one-sprite.json", index("one-sprite.png")),
            ("art/one-sprite-key.png", png(4, 4)),
            ("art/one-sprite.png", png(12, 8)),
        ],
    )
}

/// What the worker answers for the picture at `address` of `figure/one`:
/// its size, or why not.
fn ask(unit: &Unit, address: &str) -> Result<(u32, u32), String> {
    unit.service.panel(PanelCommand::LoadPicture {
        panel: "p".to_owned(),
        item: "figure/one".to_owned(),
        slot: address.to_owned(),
        sha256: None,
    });
    let picture = wait_for(unit, "the picture", |event| match event {
        Event::Panel(PanelEvent::Picture { picture, .. }) => Some(picture.clone()),
        _ => None,
    });
    picture.map(|picture| (picture.width, picture.height))
}

/// The record of `figure/one`.
fn record(unit: &Unit) -> ItemRecord {
    unit.rig
        .store
        .load_item(&ItemKey::parse("figure/one").unwrap())
        .unwrap()
        .unwrap()
}

/// `figure/one` as the panel's slice shows it.
fn slice(unit: &Unit) -> SliceItem {
    let catalog = unit.service.model().catalog().unwrap();
    slice_item(
        &record(unit),
        &catalog,
        Some(&unit.service.project.root),
        &polywright_context::kind::contracts::files::unlinked,
    )
}

/// The file the worker opens for `address` of `figure/one`.
fn opened(unit: &Unit, address: &str) -> String {
    part_path(
        &unit.service.project.root,
        unit.service.model(),
        "figure/one",
        address,
    )
    .unwrap()
}

#[test]
fn a_bare_slot_is_the_sheet_and_a_place_names_the_file_at_it() {
    let unit = unit();
    // The bare slot is the sheet, not the index recorded first.
    assert_eq!(ask(&unit, "sprite"), Ok((12, 8)));
    // `slot#n` is the n-th file, as the panel numbers them.
    assert_eq!(ask(&unit, "sprite#2"), Ok((4, 4)));
    assert_eq!(ask(&unit, "sprite#3"), Ok((12, 8)));
    // The index is not a picture, and there is no fourth file.
    assert!(ask(&unit, "sprite#1").is_err());
    assert!(ask(&unit, "sprite#4").unwrap_err().contains("no sprite#4"));
}

#[test]
fn the_worker_resolves_every_address_the_panels_slice_shows() {
    let unit = unit();
    let item = slice(&unit);
    let addresses = item.addresses();
    assert_eq!(addresses, ["sprite#1", "sprite#2", "sprite"]);
    for (address, part) in addresses.iter().zip(&item.parts) {
        let path = opened(&unit, address);
        assert_eq!(Some(path.as_str()), part.path.as_deref(), "{address}");
    }
}

#[test]
fn a_view_of_a_sound_or_a_video_beside_a_picture_opens_that_file_in_either_order() {
    let cover = || ("art/cover.png", png(4, 4));
    let sound = || ("art/take.wav", wav());
    let video = || {
        let mut bytes = vec![0, 0, 0, 24];
        bytes.extend(b"ftypmp42");
        bytes.extend([0u8; 12]);
        ("art/clip.mp4", bytes)
    };
    for (kind, file) in [("audio/", sound()), ("video/", video())] {
        for first in [true, false] {
            let files = match first {
                true => vec![file.clone(), cover()],
                false => vec![cover(), file.clone()],
            };
            let unit = unit_with("take", files);
            let item = slice(&unit);
            let part = item.part_of_type("take", kind).unwrap();
            assert!(part.mime.as_deref().unwrap().starts_with(kind), "{kind}");
            // What the views of each type send, and the file it opens.
            for wanted in [kind, "image/"] {
                let part = item.part_of_type("take", wanted).unwrap();
                let address = item.address_of_part(part);
                let path = opened(&unit, &address);
                assert_eq!(
                    Some(path.as_str()),
                    part.path.as_deref(),
                    "{wanted} {address}"
                );
                let recorded = |path: &str| {
                    record(&unit)
                        .parts
                        .iter()
                        .find(|part| part.path.as_str() == path)
                        .map(|part| part.blob.sha256.clone())
                };
                assert_eq!(recorded(&path), part.sha256, "{address}");
            }
        }
    }
}

#[test]
fn the_sound_beside_a_cover_gives_its_length_by_its_place_not_the_bare_slot() {
    for files in [
        vec![("art/take.wav", wav()), ("art/cover.png", png(4, 4))],
        vec![("art/cover.png", png(4, 4)), ("art/take.wav", wav())],
    ] {
        let unit = unit_with("take", files);
        let item = slice(&unit);
        let sound = item.part_of_type("take", "audio/").unwrap();
        let address = item.address_of_part(sound);
        let (root, store) = (&unit.service.project.root, unit.service.model());
        let info = track::load(root, store, "figure/one", &address).unwrap();
        assert_eq!(info.duration_ms, Some(1000), "{address}");
        // The bare slot is the picture: nothing to time.
        let bare = track::load(root, store, "figure/one", "take").unwrap();
        assert_eq!(bare.duration_ms, None);
    }
}

#[test]
fn the_slice_and_the_worker_agree_on_what_an_index_is() {
    let padded = {
        let mut bytes = index("one-sprite.png");
        bytes.extend(vec![b' '; 300 * 1024]);
        bytes
    };
    // (the index's file, its bytes, a type to give it, the file `sprite` is)
    let cases: [(&str, Vec<u8>, Option<&str>, &str); 4] = [
        (
            "art/one-sprite.json",
            index("one-sprite.png"),
            None,
            "art/one-sprite.png",
        ),
        (
            "art/One-Sprite.JSON",
            index("one-sprite.png"),
            None,
            "art/one-sprite.png",
        ),
        (
            "art/one-sprite.sprite",
            index("one-sprite.png"),
            Some("application/vnd.sprite+json"),
            "art/one-sprite.png",
        ),
        // Over the cap neither side reads it: the first picture is the slot.
        (
            "art/one-sprite.json",
            padded,
            None,
            "art/one-sprite-key.png",
        ),
    ];
    for (name, bytes, mime, shown) in cases {
        let unit = unit_with(
            "sprite",
            vec![
                (name, bytes),
                ("art/one-sprite-key.png", png(4, 4)),
                ("art/one-sprite.png", png(12, 8)),
            ],
        );
        if let Some(mime) = mime {
            let mut record = record(&unit);
            record.parts[0].blob.mime_type = MimeType::parse(mime).unwrap();
            unit.rig.store.save_item(&record).unwrap();
        }
        let item = slice(&unit);
        let by_slice = item.media_part("sprite").and_then(|part| part.path.clone());
        assert_eq!(by_slice.as_deref(), Some(shown), "{name} (slice)");
        assert_eq!(opened(&unit, "sprite"), shown, "{name} (worker)");
    }
}
