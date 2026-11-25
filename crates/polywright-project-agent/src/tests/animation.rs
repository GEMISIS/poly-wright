//! Animated parts end to end: fixtures for a hero with an animated sprite
//! and the agent that draws it, and a dispatch running on the frames'
//! graph built from that agent's design.

use std::io::Cursor;

use image::{ImageFormat, Rgba, RgbaImage};
use polywright_core::item::ItemRecord;
use polywright_core::kind::{KindDef, KindRef};
use polywright_core::specialist::ProjectSpecialist;

use super::kinds::*;

/// A hero with an animated sprite (pixel art, kept in `art/heroes`), and a
/// slime whose body wiggles (no picture rules, no layout, a frame folder).
pub(crate) fn animated_kinds() -> Vec<KindDef> {
    [
        r#"
id = "hero"
name = "Hero"
[[parts]]
name = "sprite"
accepts = ["image/*"]
contract = "sprite_animation@1"
[parts.spec]
pixel_art = true
alpha = true
frame_size = "4x4"
states = [{ name = "idle", frames = 2 }, { name = "walk", frames = 3 }]
[layout]
folder = "art/heroes"
file = "{id}/{slot}.{ext}"
"#,
        r#"
id = "slime"
name = "Slime"
fields = { type = "object", properties = { hp = { type = "integer" } }, required = ["hp"] }
[[parts]]
name = "body"
accepts = ["image/*"]
contract = "sprite_animation@1"
[parts.spec]
frame_size = "4x4"
storage = "frames"
states = [{ name = "wiggle", frames = 2 }]
"#,
    ]
    .iter()
    .map(|text| toml::from_str(text).unwrap())
    .collect()
}

/// The knight, a hero, written in the project at `root` with its sprite
/// kept as one sheet beside its index: a key pose, an idle of two frames
/// and a walk of three, every frame `color`. The knight, and its sheet's
/// path.
pub(crate) fn knight_sheet(root: &std::path::Path, color: [u8; 4]) -> (ItemRecord, String) {
    use polywright_core::kind::animation::files::{self, Animation, Strip};
    let catalog = polywright_core::kind::KindCatalog::with_project(animated_kinds()).0;
    let spec = catalog.slot("hero", "sprite").unwrap().animation().unwrap();
    let frame = || RgbaImage::from_pixel(4, 4, Rgba(color));
    let strip = |name: &str, count: usize| Strip {
        name: name.to_owned(),
        fps: None,
        looping: true,
        frames: (0..count).map(|_| frame()).collect(),
    };
    let animation = Animation {
        key: Some(frame()),
        states: vec![strip("idle", 2), strip("walk", 3)],
    };
    let mut knight = item("hero/knight");
    let layout = polywright_core::kind::Layout::new("art/heroes", "{id}/{slot}.{ext}");
    let registry = leviath_core::mime::MimeRegistry::builtin();
    let sprite = ("sprite", &spec);
    files::write(root, &mut knight, sprite, &layout, &animation, &registry).unwrap();
    let sheet = files::picture_part(Some(root), &knight, "sprite", "image/").unwrap();
    let sheet = knight.parts[sheet].path.as_str().to_owned();
    (knight, sheet)
}

/// An agent that draws `kind`'s pictures, designed as the storyboard
/// artist is: a plan, then a picture.
pub(crate) fn animator(kind_id: &str) -> ProjectSpecialist {
    ProjectSpecialist {
        id: format!("{kind_id}-animator"),
        produces: vec![KindRef {
            kind: kind(kind_id),
            slot: None,
        }],
        consumes: Vec::new(),
        ..artist()
    }
}

/// A picture on a white background with a red square in its middle, as an
/// image model draws one, `side` pixels a side, as PNG.
pub(crate) fn drawn(side: u32) -> Vec<u8> {
    // Each picture a model draws is its own: one pixel says which, so no
    // two are the same file, as no two frames drawn are.
    static DRAWN: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
    let which = DRAWN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let mut picture = RgbaImage::from_pixel(side, side, Rgba([255, 255, 255, 255]));
    for x in side / 4..side * 3 / 4 {
        for y in side / 4..side * 3 / 4 {
            picture.put_pixel(x, y, Rgba([200, 30, 30, 255]));
        }
    }
    // And its own pose: a dark mark on the square, an eighth of the
    // picture across, stands in another of the sixteen places it has
    // there each time a test draws one, so no two a test draws one after
    // the other are the same picture once they are kept.
    thread_local! {
        static POSE: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    }
    let pose = POSE.replace(POSE.get() + 1);
    let mark = (side / 8).max(1);
    let places = (side / 2 / mark).max(1);
    let (across, down) = (pose % places, pose / places % places);
    let (left, top) = (side / 4 + across * mark, side / 4 + down * mark);
    for (x, y) in (0..mark).flat_map(|y| (0..mark).map(move |x| (left + x, top + y))) {
        picture.put_pixel(x, y, Rgba([40, 20, 20, 255]));
    }
    picture.put_pixel(side / 2, side / 2, Rgba([200, 30, which, 255]));
    let mut out = Cursor::new(Vec::new());
    picture.write_to(&mut out, ImageFormat::Png).unwrap();
    out.into_inner()
}
