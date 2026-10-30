//! A panel drawn headless is given its items' files at once: the picture
//! of a slot that keeps a JSON index beside it, a working copy's layer, a
//! sound's timeline and a video's frame.

use std::sync::Arc;

use media_frames::{Frame, FrameError};
use panel_spec::slice::{Actor, EditLayer, LayerKind, Mutation, Origin};
use polywright_context::Envelope;
use polywright_context::testing::Seed;
use polywright_core::item::ItemRecord;
use polywright_testkit::TempProject;
use serde_json::json;

use super::*;
use crate::tests::kinds::{key, part};

/// `width` by `height` pixels of `color`, as PNG bytes.
fn png(width: u32, height: u32, color: [u8; 4]) -> Vec<u8> {
    let picture = image::RgbaImage::from_pixel(width, height, image::Rgba(color));
    let mut out = std::io::Cursor::new(Vec::new());
    picture.write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

/// A project of sprites: `hero`'s sheet is a JSON index then its picture,
/// its sound one PolyWright doesn't read and its movie a video; `index`
/// has only the JSON; `gone`'s file isn't there; `painted` has an image
/// layer pasted over its sheet. Its store.
fn project(dir: &TempProject) -> Store {
    let items = polywright_context::FsItems::new(dir.path());
    std::fs::create_dir_all(items.dir()).unwrap();
    let store = Store::new(Arc::new(items));
    let user = |mutation| Envelope::new(mutation, Actor::User, Origin::System);
    let kind = Mutation::RegisterType {
        kind: "sprite".to_owned(),
        definition: json!({"name": "Sprite", "parts": [
            {"name": "sheet", "accepts": ["*/*"], "many": true},
            {"name": "sound", "accepts": ["*/*"]},
            {"name": "movie", "accepts": ["*/*"]}
        ]}),
    };
    store.apply(user(kind)).unwrap();
    let picture = png(4, 2, [255, 0, 255, 255]);
    let pose = png(1, 1, [0, 0, 255, 255]);
    let files: [(&str, &[u8]); 6] = [
        ("art/hero.json", b"{\"frames\": 4}"),
        (
            "art/keyed.json",
            b"{\"sheet\": \"hero.png\", \"key\": \"pose.png\"}",
        ),
        ("art/pose.png", &pose),
        ("art/hero.png", &picture),
        ("art/song.xyz", b"ID3"),
        ("art/film.mp4", b"not really"),
    ];
    for (path, bytes) in files {
        let file = dir.path().join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, bytes).unwrap();
    }
    let parts = |list: &[(&str, &str, &str)]| -> Vec<_> {
        list.iter()
            .map(|(slot, path, mime)| part(slot, path, mime, b"x"))
            .collect()
    };
    for (id, list) in [
        (
            "hero",
            &[
                ("sheet", "art/hero.json", "application/json"),
                ("sheet", "art/hero.png", "image/png"),
                ("sound", "art/song.xyz", "audio/mpeg"),
                ("movie", "art/film.mp4", "video/mp4"),
            ][..],
        ),
        (
            "index",
            &[("sheet", "art/hero.json", "application/json")][..],
        ),
        (
            "keyed",
            &[
                ("sheet", "art/keyed.json", "application/json"),
                ("sheet", "art/pose.png", "image/png"),
                ("sheet", "art/hero.png", "image/png"),
            ][..],
        ),
        ("gone", &[("sheet", "art/gone.png", "image/png")][..]),
        ("painted", &[("sheet", "art/hero.png", "image/png")][..]),
    ] {
        let mut record = ItemRecord::new(key("sprite/x").kind, key(&format!("sprite/{id}")).id);
        record.parts = parts(list);
        store.backend().save_item(&record).unwrap();
    }
    let encoded = base64::Engine::encode(
        &base64::engine::general_purpose::STANDARD,
        png(1, 1, [0, 255, 0, 255]),
    );
    let paste = Mutation::AddEditLayer {
        item: "sprite/painted".to_owned(),
        slot: "sheet".to_owned(),
        layer: EditLayer {
            id: "pasted".to_owned(),
            kind: LayerKind::Image,
            payload: json!({"base64": encoded, "x": 0, "y": 0}),
            visible: true,
        },
    };
    store.apply(user(paste)).unwrap();
    store
}

#[test]
fn a_slots_picture_is_its_sheet_else_the_first_of_its_files_that_is_one() {
    let dir = TempProject::new();
    let store = project(&dir);
    let media = StoreMedia::new(dir.path(), &store);
    let sheet = media.picture("sprite/hero", "sheet").unwrap();
    assert_eq!((sheet.width, sheet.height), (4, 2));
    assert_eq!(sheet.pixels[0], [255, 0, 255, 255]);
    // The sheet the index names, not the key pose recorded before it.
    let sheet = media.picture("sprite/keyed", "sheet").unwrap();
    assert_eq!((sheet.width, sheet.height), (4, 2));
    // A slot with no picture in it, a file that isn't there, a slot or an
    // item with none, and a key that isn't one.
    for (item, slot) in [
        ("sprite/index", "sheet"),
        ("sprite/gone", "sheet"),
        ("sprite/hero", "other"),
        ("sprite/nobody", "sheet"),
        ("not a key", "sheet"),
    ] {
        assert_eq!(media.picture(item, slot), None, "{item} {slot}");
    }
}

#[test]
fn a_layer_a_sound_and_a_frame_are_read_at_once() {
    let dir = TempProject::new();
    let store = project(&dir);
    let media = StoreMedia {
        frames: Frames::with(Box::new(|path, at_ms, _| {
            if at_ms > 1_000 {
                return Err(FrameError::Decode(format!("{} ends", path.display())));
            }
            Ok(Frame {
                width: 1,
                height: 1,
                rgba: vec![9, 9, 9, 255],
            })
        })),
        ..StoreMedia::new(dir.path(), &store)
    };
    let layer = media.layer("sprite/painted", "sheet", "pasted").unwrap();
    assert_eq!(layer.pixels, vec![[0, 255, 0, 255]]);
    assert_eq!(media.layer("sprite/painted", "sheet", "nope"), None);
    // A sound of a kind PolyWright doesn't read has no timeline to draw,
    // and a slot with no file none at all.
    assert_eq!(
        media.track("sprite/hero", "sound"),
        Some(TrackInfo::default())
    );
    assert_eq!(media.track("sprite/hero", "nothing"), None);
    let frame = media.frame("sprite/hero", "movie", 500).unwrap();
    assert_eq!(frame.pixels, vec![[9, 9, 9, 255]]);
    assert_eq!(media.frame("sprite/hero", "movie", 2_000), None);
}

#[test]
fn no_media_answers_nothing() {
    let none = NoMedia;
    assert_eq!(none.picture("a/b", "c"), None);
    assert_eq!(none.layer("a/b", "c", "d"), None);
    assert_eq!(none.track("a/b", "c"), None);
    assert_eq!(none.frame("a/b", "c", 0), None);
}
