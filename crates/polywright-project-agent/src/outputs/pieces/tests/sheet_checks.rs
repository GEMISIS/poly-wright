//! A tile sheet landed: cut as pixel art when its cells are small, given
//! one palette, and each tile measured.

use std::collections::BTreeSet;

use image::{Rgba, RgbaImage};

use super::*;
use crate::mend::{Failure, Repair, RepairDiff};

fn png(picture: &RgbaImage) -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    picture.write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

/// A surface drawn edge to edge as a painting, 64 pixels a side: `base`
/// with a different shade at nearly every pixel, in lighter and darker
/// patches so it is no flat color.
fn painted(base: [u8; 3]) -> Vec<u8> {
    png(&RgbaImage::from_fn(64, 64, |x, y| {
        let grain = ((x * 7 + y * 13) % 23) as u8;
        let patch = ((x / 8 + y / 8) % 2) as u8 * 50;
        let shade = |at: usize| base[at].saturating_add(grain).saturating_add(patch);
        Rgba([shade(0), shade(1), shade(2), 255])
    }))
}

/// A surface of one flat color, edge to edge.
fn flat(color: [u8; 3]) -> Vec<u8> {
    let [r, g, b] = color;
    png(&RgbaImage::from_pixel(64, 64, Rgba([r, g, b, 255])))
}

fn sheet_at(dir: &Path) -> RgbaImage {
    image::open(dir.join("art/tilesets/pond.png"))
        .unwrap()
        .to_rgba8()
}

fn pointers(kept: &crate::outputs::Kept) -> Vec<&str> {
    let findings = kept.checked.findings.iter();
    findings
        .flat_map(|finding| &finding.errors)
        .map(|error| error.pointer.as_str())
        .collect()
}

#[test]
fn a_sheet_of_small_cells_is_pixel_art_in_one_palette_whatever_its_spec_says() {
    let (unit, dir) = rig();
    // The kind says only the tile size, as the live run's did.
    let job = packed_pond(&unit, &dir, "", None);
    stage(
        &dir,
        &[
            ("1.png", painted([40, 110, 40])),
            ("2.png", painted([110, 70, 30])),
            ("3.png", painted([30, 60, 150])),
        ],
    );
    let (result, kept) = keep_as(&unit, &record(job), TaskStatus::Succeeded);
    assert_eq!(kept.missing, None, "{:?}", result.notes);
    let sheet = sheet_at(&dir);
    // Every pixel is solid or clear, and the three tiles share 16 colors.
    assert!(sheet.pixels().all(|pixel| pixel[3] == 0 || pixel[3] == 255));
    let colors: BTreeSet<[u8; 3]> = sheet
        .pixels()
        .filter(|pixel| pixel[3] == 255)
        .map(|pixel| [pixel[0], pixel[1], pixel[2]])
        .collect();
    assert!(colors.len() <= 16, "{}", colors.len());
    assert!(colors.len() >= 6, "{}", colors.len());
    // Nothing is wrong with them, and the part holds.
    assert_eq!(pointers(&kept), [""; 0]);
    assert_eq!(
        kept.checked.sound,
        [(key("tileset/pond"), "tiles".to_owned())]
    );
    assert!(
        kept.lines[0].ends_with("piece 3 (water))."),
        "{:?}",
        kept.lines
    );
}

#[test]
fn a_tile_found_wrong_is_a_finding_on_that_tile() {
    let (unit, dir) = rig();
    let job = packed_pond(&unit, &dir, "", None);
    stage(
        &dir,
        &[
            ("1.png", painted([40, 110, 40])),
            ("2.png", flat([110, 70, 30])),
            ("3.png", painted([30, 60, 150])),
        ],
    );
    let (result, kept) = keep_as(&unit, &record(job), TaskStatus::Succeeded);
    assert_eq!(pointers(&kept), ["/drawn/tiles/2"]);
    assert!(kept.checked.sound.is_empty());
    assert!(
        says(
            &result.notes,
            "tileset/pond's tiles doesn't hold to its contract yet:\ntileset/pond's tiles at \
             /drawn/tiles/2: expected a surface with some texture to it, found tile 2 (dirt) is \
             one flat color"
        ),
        "{:?}",
        result.notes
    );
    assert!(
        kept.lines[0]
            .ends_with(" 1 of its tiles were found wrong, and are sent back to be drawn again."),
        "{:?}",
        kept.lines
    );
    // The sheet is kept all the same, and names its hash to the repair.
    assert!(kept.checked.findings[0].sha256.is_some());
    assert_eq!(sheet_at(&dir).get_pixel(20, 4)[3], 255);
}

/// The pond's tiles on the repairs ledger, its last attempt found wrong
/// at tiles 2 and 3.
fn on_ledger(unit: &Unit) {
    let diff = |n: u32| RepairDiff {
        check: format!("tile_sheet@1 /drawn/tiles/{n}"),
        expected: "a surface with some texture to it".to_owned(),
        found: format!("tile {n} is one flat color"),
        repair_hint: format!("draw tile {n} again"),
        file: None,
        params: Vec::new(),
        off: None,
    };
    unit.service.repairs().put(Repair {
        item: key("tileset/pond"),
        slot: "tiles".to_owned(),
        agent: "tile-artist".to_owned(),
        asked: "Draw the pond".to_owned(),
        failures: vec![Failure {
            task: TaskId("task_0".to_owned()),
            diffs: vec![diff(2), diff(3)],
            late: false,
        }],
        repairs: Vec::new(),
        running: false,
        sha256: None,
        exhausted: false,
        conversation: None,
    });
}

#[test]
fn a_repair_draws_the_tiles_named_into_the_sheet_and_one_left_undrawn_is_found_again() {
    let (unit, dir) = rig();
    let first = packed_pond(&unit, &dir, "", None);
    stage(
        &dir,
        &[
            ("1.png", painted([40, 110, 40])),
            ("2.png", flat([110, 70, 30])),
            ("3.png", flat([30, 60, 150])),
        ],
    );
    let (_, kept) = keep_as(&unit, &record(first.clone()), TaskStatus::Succeeded);
    assert_eq!(pointers(&kept), ["/drawn/tiles/2", "/drawn/tiles/3"]);
    let grass = sheet_at(&dir).get_pixel(4, 4).0;
    // The repair is planned for those two tiles alone, and hands back one.
    on_ledger(&unit);
    let mut again = first;
    again.only(&[2, 3]);
    assert_eq!(again.pieces.len(), 2);
    let mut repair = record(again);
    let plan = repair
        .landing
        .as_mut()
        .and_then(|landing| landing.items.as_mut());
    plan.unwrap().repairing = Some("Draw the pond".to_owned());
    stage(&dir, &[("2.png", painted([110, 70, 30]))]);
    let (result, kept) = keep_as(&unit, &repair, TaskStatus::Succeeded);
    // Tile 2 holds now; tile 3, not drawn again, is found again as said.
    assert_eq!(pointers(&kept), ["/drawn/tiles/3"]);
    assert_eq!(
        kept.checked.findings[0].errors[0].actual,
        "tile 3 is one flat color"
    );
    assert!(
        says(&result.notes, "piece 3 (water) is missing"),
        "{:?}",
        result.notes
    );
    // The tile nothing drew again is as it was, but for the palette the
    // set now shares.
    let sheet = sheet_at(&dir);
    let now = sheet.get_pixel(4, 4).0;
    let moved = (0..3).map(|at| now[at].abs_diff(grass[at])).max();
    assert!(moved.unwrap() <= 24, "{now:?} {grass:?}");
    assert_eq!(sheet.get_pixel(4, 20)[3], 255);
}

#[test]
fn a_sheet_of_large_tiles_that_are_not_pixel_art_keeps_its_own_colors() {
    use polywright_core::kind::tile_sheet::{SheetSpec, TileSpec};
    let (unit, dir) = rig();
    let kind: polywright_core::kind::KindDef = toml::from_str(
        "id = \"tileset\"\nname = \"Tile Set\"\n[[parts]]\nname = \"tiles\"\n\
         accepts = [\"image/*\"]\ncontract = \"tile_sheet@1\"\n\
         spec = { tile_size = 96, columns = 2 }\n[layout]\nfolder = \"art/tilesets\"\n",
    )
    .unwrap();
    unit.rig.store.inner.save_kind(&kind).unwrap();
    let tiles: Vec<TileSpec> = ["grass", "dirt"]
        .map(|name| TileSpec {
            name: name.to_owned(),
            shape: PieceShape::Fill,
            look: String::new(),
        })
        .to_vec();
    let mut pond = item("tileset/pond");
    pond.fields
        .insert("tiles".to_owned(), serde_json::to_value(&tiles).unwrap());
    FsStateStore::new(&dir).save_item(&pond).unwrap();
    let spec = SheetSpec {
        tile_size: 96,
        columns: 2,
        tiles,
        alpha: true,
        pixel_art: false,
    };
    let job = PiecesJob::packed((&kind.id, "tiles"), "art/tilesets/pond.png", &spec);
    stage(
        &dir,
        &[
            ("1.png", painted([40, 110, 40])),
            ("2.png", painted([110, 70, 30])),
        ],
    );
    let (result, kept) = keep_as(&unit, &record(job), TaskStatus::Succeeded);
    assert_eq!(kept.missing, None, "{:?}", result.notes);
    assert_eq!(pointers(&kept), [""; 0]);
    // Scaled smoothly, in as many colors as that makes: no palette is
    // forced on a painting.
    let sheet = sheet_at(&dir);
    assert_eq!(sheet.dimensions(), (192, 96));
    let colors: BTreeSet<[u8; 3]> = sheet
        .pixels()
        .map(|pixel| [pixel[0], pixel[1], pixel[2]])
        .collect();
    assert!(colors.len() > 32, "{}", colors.len());
}

#[test]
fn a_set_measured_wrong_is_reviewed_by_eye_tile_by_tile() {
    let (unit, dir) = rig();
    let job = packed_pond(&unit, &dir, "", None);
    stage(
        &dir,
        &[
            ("1.png", painted([40, 110, 40])),
            ("2.png", flat([110, 70, 30])),
            ("3.png", painted([30, 60, 150])),
        ],
    );
    // Measuring finds the dirt flat, so the set is shown to a model that
    // reads pictures, which finds the grass wrong too.
    let answer = serde_json::json!({"problems": [
        {"picture": 1, "problem": "It is water, not grass; draw grass."}
    ]});
    let call = call("review", crate::sheet_look::SUBMIT_REVIEW, answer);
    unit.rig.reasoner.push(calls(vec![call]));
    let (result, kept) = keep_as(&unit, &record(job.clone()), TaskStatus::Succeeded);
    assert_eq!(pointers(&kept), ["/drawn/tiles/2", "/drawn/tiles/1"]);
    assert!(
        !says(&result.notes, "reviewed by eye"),
        "{:?}",
        result.notes
    );
    let asked = unit.rig.reasoner.requests();
    let polywright_backend::TurnItem::User { text, .. } = &asked[0].history[0] else {
        panic!("a user turn");
    };
    assert!(
        text.starts_with("The tiles of tileset/pond's tiles, a tile set"),
        "{text}"
    );
    assert!(
        text.ends_with("1: tile 1 (grass)\n2: tile 2 (dirt)\n3: tile 3 (water)"),
        "{text}"
    );
    // With no model to ask, it is said, and what was measured stands.
    stage(&dir, &[("2.png", flat([110, 70, 30]))]);
    let (result, kept) = keep_as(&unit, &record(job), TaskStatus::Succeeded);
    assert_eq!(pointers(&kept), ["/drawn/tiles/2"]);
    assert!(
        says(
            &result.notes,
            "tileset/pond's tiles weren't reviewed by eye: the model that reads pictures failed:"
        ),
        "{:?}",
        result.notes
    );
    // A tile is said to its review as its set names and describes it.
    let tile = tiles::Tile {
        n: 3,
        name: "moss",
        shape: PieceShape::Fill,
        look: " A mossy cap. ",
        pixels: RgbaImage::new(2, 2),
    };
    let cell = shown(&tile);
    assert_eq!(cell.label, "tile 3 (moss): A mossy cap.");
    assert_eq!(cell.pointer, "/drawn/tiles/3");
}
