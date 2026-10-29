//! A picture handed back for an item's sheet of tiles, held to its grid.

use std::path::PathBuf;

use polywright_context::testing::Seed;
use polywright_core::item::ItemRecord;
use polywright_core::store::FsStateStore;
use serde_json::json;

use super::super::tests::{keep, output, plan, record, rig, saved};
use crate::tests::kinds::*;
use crate::tests::support::*;

/// The eight tiles live run 14's pond set named.
const NAMES: [&str; 8] = [
    "grass-top",
    "dirt",
    "stone",
    "wood-platform",
    "water-top",
    "water",
    "leaf",
    "flower",
];

/// A rig whose `tileset` kind keeps one picture of `image` rules in its
/// `tiles` part (`accepts` it takes), and whose `tileset/pond` item, in
/// the project and the task's copy, has the fields `fields`.
fn sheet_rig(accepts: &str, image: &str, fields: serde_json::Value) -> (Unit, PathBuf) {
    kind_rig(
        &format!("[[parts]]\nname = \"tiles\"\naccepts = [\"{accepts}\"]\n{image}\n"),
        fields,
    )
}

/// A rig whose `tileset` kind has the parts `parts`, and whose
/// `tileset/pond` item has the fields `fields`.
fn kind_rig(parts: &str, fields: serde_json::Value) -> (Unit, PathBuf) {
    let (unit, dir) = rig();
    let text = format!(
        "id = \"tileset\"\nname = \"Tile set\"\n{parts}[layout]\nfolder = \"art/tilesets\"\n\
         file = \"{{id}}-{{slot}}.{{ext}}\"\n"
    );
    unit.rig
        .store
        .inner
        .save_kind(&toml::from_str(&text).unwrap())
        .unwrap();
    let mut pond = ItemRecord::new(kind("tileset"), polywright_core::ItemId("pond".into()));
    pond.fields = fields.as_object().unwrap().clone();
    unit.rig.store.inner.save_item(&pond).unwrap();
    FsStateStore::new(&dir).save_item(&pond).unwrap();
    (unit, dir)
}

/// The pond set's fields: 16 pixel tiles, the eight named.
fn pond() -> serde_json::Value {
    json!({"tile_size": 16, "tile_names": NAMES})
}

/// A task aimed at the pond set's tiles.
fn aimed() -> polywright_core::task::TaskRecord {
    let mut plan = plan(&[("tileset", Some("tiles"))], Some("tileset/pond"));
    plan.slot = Some("tiles".to_owned());
    record(plan)
}

/// A picture `width` by `height`, each pixel its column's shade, as
/// `format`.
fn drawn(width: u32, height: u32, format: image::ImageFormat) -> Vec<u8> {
    let pixels = image::RgbaImage::from_fn(width, height, |x, _| {
        image::Rgba([(x % 251) as u8, 90, 40, 255])
    });
    let mut out = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(pixels)
        .write_to(&mut out, format)
        .unwrap();
    out.into_inner()
}

/// The tiles part of the pond set as it landed in `dir`, and its picture.
fn tiles(dir: &std::path::Path) -> Option<(String, image::RgbaImage)> {
    let item = saved(dir, "tileset/pond")?;
    let part = item.parts.iter().find(|part| part.slot == "tiles")?;
    let bytes = std::fs::read(dir.join(part.path.as_str())).unwrap();
    let picture = image::load_from_memory(&bytes).unwrap().to_rgba8();
    Some((part.blob.mime_type.to_string(), picture))
}

#[test]
fn a_picture_that_is_not_the_item_s_grid_of_tiles_is_never_kept_as_its_sheet() {
    // Live run 14: the kind declared no sheet size, the model drew a
    // 4752x528 strip of eight tiles, and it landed as the sheet, trimmed to
    // 4646x468; the tile editor cut it into 16 pixel slivers.
    for image in ["image = { alpha = true, pixel_art = true }", ""] {
        let (unit, dir) = sheet_rig("image/*", image, pond());
        let strip = drawn(4752, 528, image::ImageFormat::WebP);
        unit.rig.backend.inner.on_run_file(Ok(strip));
        let made = vec![output("tiles", "image-1.webp", "image/webp")];
        let notes = keep(&unit, &aimed(), made);
        let said = notes.join("\n");
        assert!(
            said.contains(
                "\"tiles\" wasn't kept: it isn't the item's sheet of tiles: it is 4752x528 \
                 pixels, and a sheet of 8 tiles of 16x16 is 128x16. PolyWright draws a sheet's \
                 tiles one at a time and packs them, so ask for the part again"
            ),
            "{said}"
        );
        assert_eq!(tiles(&dir), None);
    }
}

#[test]
fn a_sheet_drawn_to_its_grid_lands_at_its_size_as_png() {
    // At its size, as a WebP its part's rules don't redraw: kept as PNG.
    let (unit, dir) = sheet_rig("image/*", "", pond());
    unit.rig
        .backend
        .inner
        .on_run_file(Ok(drawn(128, 16, image::ImageFormat::WebP)));
    let made = vec![output("tiles", "image-1.webp", "image/webp")];
    assert_eq!(keep(&unit, &aimed(), made), Vec::<String>::new());
    let (mime, sheet) = tiles(&dir).unwrap();
    assert_eq!(
        (mime.as_str(), sheet.dimensions()),
        ("image/png", (128, 16))
    );
    // Pixel art drawn eight times as big is scaled down with hard edges.
    let pixel = "image = { alpha = true, pixel_art = true }";
    let (unit, dir) = sheet_rig("image/*", pixel, pond());
    unit.rig
        .backend
        .inner
        .on_run_file(Ok(drawn(1024, 128, image::ImageFormat::Png)));
    let made = vec![output("tiles", "big.png", "image/png")];
    assert_eq!(keep(&unit, &aimed(), made), Vec::<String>::new());
    let (_, sheet) = tiles(&dir).unwrap();
    assert_eq!(sheet.dimensions(), (128, 16));
    assert_eq!(sheet.get_pixel(3, 0)[0], 28, "the middle of its block");
    // So is any other picture, smoothly.
    let (unit, dir) = sheet_rig("image/png", "", pond());
    unit.rig
        .backend
        .inner
        .on_run_file(Ok(drawn(256, 32, image::ImageFormat::Png)));
    let made = vec![output("tiles", "big.png", "image/png")];
    assert_eq!(keep(&unit, &aimed(), made), Vec::<String>::new());
    assert_eq!(tiles(&dir).unwrap().1.dimensions(), (128, 16));
}

#[test]
fn a_set_that_names_no_tiles_takes_any_whole_number_of_them() {
    let (unit, dir) = sheet_rig("image/png", "", json!({"tile_size": 16}));
    unit.rig
        .backend
        .inner
        .on_run_file(Ok(drawn(64, 32, image::ImageFormat::Png)));
    let made = vec![output("tiles", "t.png", "image/png")];
    assert_eq!(keep(&unit, &aimed(), made), Vec::<String>::new());
    assert_eq!(tiles(&dir).unwrap().1.dimensions(), (64, 32));
    let (unit, dir) = sheet_rig("image/png", "", json!({"tile_size": 16}));
    unit.rig
        .backend
        .inner
        .on_run_file(Ok(drawn(70, 32, image::ImageFormat::Png)));
    let made = vec![output("tiles", "t.png", "image/png")];
    let said = keep(&unit, &aimed(), made).join("\n");
    assert!(
        said.contains("it is 70x32 pixels, which is no whole number of tiles of 16x16"),
        "{said}"
    );
    assert_eq!(tiles(&dir), None);
}

#[test]
fn a_sheet_that_cannot_be_read_or_scaled_is_refused_and_other_parts_are_left_alone() {
    // Bytes that aren't a picture are no sheet.
    let (unit, dir) = sheet_rig("image/*", "", pond());
    unit.rig
        .backend
        .inner
        .on_run_file(Ok(b"\x89PNG\r\n\x1a\n broken".to_vec()));
    let made = vec![output("tiles", "t.png", "image/png")];
    let said = keep(&unit, &aimed(), made).join("\n");
    assert!(
        said.contains("\"tiles\" wasn't kept: PolyWright couldn't make it"),
        "{said}"
    );
    assert_eq!(tiles(&dir), None);
    // A part that keeps no still format keeps its sheet only at its size.
    let (unit, dir) = sheet_rig("image/webp", "", pond());
    unit.rig
        .backend
        .inner
        .on_run_file(Ok(drawn(256, 32, image::ImageFormat::WebP)));
    let made = vec![output("tiles", "t.webp", "image/webp")];
    let said = keep(&unit, &aimed(), made).join("\n");
    assert!(said.contains("drawn 2 times as big"), "{said}");
    let (unit, dir2) = sheet_rig("image/webp", "", pond());
    unit.rig
        .backend
        .inner
        .on_run_file(Ok(drawn(128, 16, image::ImageFormat::WebP)));
    let made = vec![output("tiles", "t.webp", "image/webp")];
    assert_eq!(keep(&unit, &aimed(), made), Vec::<String>::new());
    assert_eq!(tiles(&dir2).unwrap().0, "image/webp");
    assert_eq!(tiles(&dir), None);
    // A part of an item with no tile size is no sheet.
    let (unit, dir) = sheet_rig("image/png", "", json!({"title": "Pond"}));
    unit.rig
        .backend
        .inner
        .on_run_file(Ok(drawn(70, 32, image::ImageFormat::Png)));
    let made = vec![output("tiles", "t.png", "image/png")];
    assert_eq!(keep(&unit, &aimed(), made), Vec::<String>::new());
    assert_eq!(tiles(&dir).unwrap().1.dimensions(), (70, 32));
    // Nor is a part of a kind with two picture parts that no task aims at:
    // a set's cover is a picture of any size.
    let two = "[[parts]]\nname = \"cover\"\naccepts = [\"image/png\"]\n\
               [[parts]]\nname = \"tiles\"\naccepts = [\"image/png\"]\n";
    let (unit, dir) = kind_rig(two, pond());
    unit.rig
        .backend
        .inner
        .on_run_file(Ok(drawn(70, 32, image::ImageFormat::Png)));
    let cover = plan(&[("tileset", Some("cover"))], Some("tileset/pond"));
    let made = vec![output("cover", "c.png", "image/png")];
    assert_eq!(keep(&unit, &record(cover), made), Vec::<String>::new());
    let item = saved(&dir, "tileset/pond").unwrap();
    assert_eq!(item.parts[0].blob.dims(), Some((70, 32)));
    // The one aimed at is held to the grid.
    let (unit, dir) = kind_rig(two, pond());
    unit.rig
        .backend
        .inner
        .on_run_file(Ok(drawn(70, 32, image::ImageFormat::Png)));
    let made = vec![output("tiles", "t.png", "image/png")];
    let said = keep(&unit, &aimed(), made).join("\n");
    assert!(said.contains("is 128x16"), "{said}");
    assert_eq!(tiles(&dir), None);
}
