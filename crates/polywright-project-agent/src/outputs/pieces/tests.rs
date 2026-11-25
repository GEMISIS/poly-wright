//! A part's staged pieces, landed on its item.

use polywright_context::testing::Seed;
use std::path::{Path, PathBuf};

use panel_spec::contract::image::PieceSpec;
use polywright_core::TaskId;
use polywright_core::clock::Timestamp;
use polywright_core::kind::pieces::{PieceShape, PiecesJob};
use polywright_core::kind::{KindId, Layout};
use polywright_core::landing::Lander;
use polywright_core::store::{FsStateStore, ItemStore};
use polywright_core::task::{
    ItemPlan, RunOutput, TaskDisposition, TaskLanding, TaskRecord, TaskResult, TaskStatus,
};
use serde_json::json;

use super::*;
use crate::outputs::Kept;
use crate::pieces::tests::hop_kinds;
use crate::tests::animation::drawn;
use crate::tests::kinds::*;
use crate::tests::support::*;

fn task() -> TaskId {
    TaskId("task_1".to_string())
}

/// A rig with live run 6's kinds, but for its tile set's pieces: the
/// pond's three, and the task's workspace open.
fn rig() -> (Unit, PathBuf) {
    let rig = Rig::new(Vec::new());
    for mut kind in hop_kinds() {
        if kind.id.as_str() == "tileset" {
            let pieces = json!([{"name": "grass"}, {"name": "dirt"}, {"name": "stone"}]);
            kind.parts[0].spec.insert("pieces".to_owned(), pieces);
        }
        rig.store.inner.save_kind(&kind).unwrap();
    }
    let workspace = rig.lander.open(&task()).unwrap();
    std::fs::create_dir_all(FsStateStore::new(&workspace.dir).dir()).unwrap();
    (rig.unit(), workspace.dir)
}

/// Three pond pictures, grass, dirt and stone, planned over `held` (the
/// files the set has), or only those missing.
fn job(held: &[String], missing: bool) -> PiecesJob {
    let layout = Layout::new("art/tiles", "{id}-{slot}.{ext}");
    let kind = KindId::new("tileset").unwrap();
    let specs: Vec<PieceSpec> = ["grass", "dirt", "stone"]
        .iter()
        .map(|name| PieceSpec {
            name: (*name).to_owned(),
            look: String::new(),
        })
        .collect();
    let have = |path: &str| held.iter().any(|file| file == path);
    let have = missing.then_some(&have as &dyn Fn(&str) -> bool);
    PiecesJob::named((&kind, "tiles"), ("pond", &layout, "png"), &specs, have).unwrap()
}

/// A 3 by 2 sheet of brown squares on magenta, as live run 7's dirt tile
/// came back.
fn sheet() -> Vec<u8> {
    let picture = image::RgbaImage::from_fn(160, 108, |x, y| {
        let inside = x % 52 >= 8 && y % 52 >= 8 && x < 156 && y < 104;
        match inside {
            true => image::Rgba([120, 80, 40, 255]),
            false => image::Rgba([255, 0, 255, 255]),
        }
    });
    let mut out = std::io::Cursor::new(Vec::new());
    picture.write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

/// A red disc on a grey margin, as a PNG.
fn disc() -> Vec<u8> {
    let picture = image::RgbaImage::from_fn(64, 64, |x, y| {
        let (dx, dy) = (x as i32 - 32, y as i32 - 32);
        match dx * dx + dy * dy < 24 * 24 {
            true => image::Rgba([200, 30, 30, 255]),
            false => image::Rgba([150, 160, 170, 255]),
        }
    });
    let mut out = std::io::Cursor::new(Vec::new());
    picture.write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

#[test]
fn a_piece_its_spec_calls_a_fill_lands_solid_and_a_subject_cut_out() {
    // Live run 9's tiles all landed solid, the decorations on the pastel
    // squares they were drawn on. The spec says which each piece is.
    let (unit, dir) = rig();
    stage(
        &dir,
        &[("1.png", disc()), ("2.png", disc()), ("3.png", disc())],
    );
    let mut asked = job(&[], false);
    asked.pieces[0].shape = Some(PieceShape::Fill);
    asked.pieces[1].shape = Some(PieceShape::Subject);
    let (result, kept) = keep_as(&unit, &record(asked), TaskStatus::Succeeded);
    assert_eq!(kept.missing, None, "{:?}", result.notes);
    let corner = |n: u32| {
        let path = dir.join(format!(
            "art/tiles/pond-{}.png",
            ["", "grass", "dirt", "stone"][n as usize]
        ));
        image::open(path).unwrap().to_rgba8().get_pixel(0, 0).0
    };
    // The fill is cropped to the disc and solid; the subject is cut out,
    // as is a piece of this slot (which keeps transparency) nothing names.
    assert_eq!(corner(1)[3], 255);
    assert_eq!(corner(2)[3], 0);
    assert_eq!(corner(3)[3], 0);
}

#[test]
fn a_piece_that_is_no_picture_or_all_background_is_not_kept_and_said() {
    let (unit, dir) = rig();
    let backend = &unit.rig.backend.inner;
    for said in [
        "broken: fill. Dirt",
        "blank: subject. A leaf",
        "fine: a disc",
    ] {
        backend.on_run_region(Ok(Some(said.to_owned())));
    }
    let flat = image::RgbaImage::from_pixel(32, 32, image::Rgba([9, 9, 9, 255]));
    let mut blank = std::io::Cursor::new(Vec::new());
    flat.write_to(&mut blank, image::ImageFormat::Png).unwrap();
    stage(
        &dir,
        &[
            ("1.png", b"not a picture".to_vec()),
            ("2.png", blank.into_inner()),
            ("3.png", disc()),
        ],
    );
    let (result, _) = keep_as(&unit, &record(job(&[], false)), TaskStatus::Succeeded);
    let notes = &result.notes;
    assert!(
        says(
            notes,
            "piece 1 (grass) wasn't kept: PolyWright couldn't make it"
        ),
        "{notes:?}"
    );
    assert!(
        says(
            notes,
            "piece 2 (dirt) wasn't kept: PolyWright couldn't make it fit its slot: nothing is left"
        ),
        "{notes:?}"
    );
}

#[test]
fn a_piece_drawn_as_a_sheet_of_pieces_is_not_kept() {
    // Live run 7's dirt and stone tiles: each a sheet of all six tiles,
    // shrunk into one 16x16 tile.
    let (unit, dir) = rig();
    stage(&dir, &[("1.png", drawn(64)), ("2.png", sheet())]);
    let mut asked = job(&[], false);
    asked.pieces.truncate(2);
    let (result, _) = keep_as(&unit, &record(asked), TaskStatus::Succeeded);
    assert!(
        says(
            &result.notes,
            "piece 2 (dirt) wasn't kept: it was drawn as a sheet of 6 pictures, not one piece."
        ),
        "{:?}",
        result.notes
    );
    assert!(says(&result.notes, "piece 2 (dirt) is missing"));
    assert!(!dir.join("art/tiles/pond-dirt.png").exists());
}

/// Packed earth edge to edge, its pebbles strewn in rows, as live run
/// 10's dirt tile came back: a single texture, whose pebbles stand apart
/// once its earth is taken for a background.
fn pebbled_dirt() -> Vec<u8> {
    let picture = image::RgbaImage::from_fn(160, 160, |x, y| {
        let pebble = (5..15).contains(&(x % 20)) && (5..15).contains(&(y % 20));
        match pebble {
            true => image::Rgba([235, 225, 190, 255]),
            false => image::Rgba([170, 100, 40, 255]),
        }
    });
    let mut out = std::io::Cursor::new(Vec::new());
    picture.write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

#[test]
fn a_fill_is_never_taken_for_a_sheet() {
    // Live run 10's dirt: one texture of earth and pebbles, refused as "a
    // sheet of 32 pictures". The plan called it a fill: a surface edge to
    // edge is one piece, whatever its pattern.
    let picture = image::load_from_memory(&pebbled_dirt()).unwrap();
    assert!(
        cutout::sheet(&picture).is_some(),
        "the look-alike reads as one"
    );
    let (unit, dir) = rig();
    stage(&dir, &[("1.png", drawn(64)), ("2.png", pebbled_dirt())]);
    let mut asked = job(&[], false);
    asked.pieces.truncate(2);
    for piece in &mut asked.pieces {
        piece.shape = Some(PieceShape::Fill);
    }
    let (result, kept) = keep_as(&unit, &record(asked), TaskStatus::Succeeded);
    assert_eq!(kept.missing, None, "{:?}", result.notes);
    assert!(dir.join("art/tiles/pond-dirt.png").exists());
}

fn record(job: PiecesJob) -> TaskRecord {
    let plan = ItemPlan {
        repairing: None,
        agent: "sprite-artist".to_string(),
        produces: Vec::new(),
        from: Vec::new(),
        target: Some(key("tileset/pond")),
        slot: Some("tiles".to_string()),
        count: Some(3),
        prompt: "Make three pond tiles".to_string(),
        animation: None,
        pieces: Some(job),
        makes: vec!["image/*".to_string()],
        passed_over: None,
    };
    TaskRecord {
        id: task(),
        conversation: None,
        specialist: "sprite-artist".to_string(),
        title: "Tiles".to_string(),
        instructions: String::new(),
        constraints: Vec::new(),
        workdir: PathBuf::new(),
        branch: None,
        base: None,
        created_at: Timestamp::now(),
        status: TaskStatus::Running { stage: None },
        run_id: Some("run_1".to_string()),
        result: None,
        disposition: TaskDisposition::Pending,
        sub_agents: 0,
        auto_approved: Vec::new(),
        landing: Some(TaskLanding {
            items: Some(plan),
            ..TaskLanding::default()
        }),
        resolves: None,
        ambiguous: false,
        runs_as: None,
        inputs: Default::default(),
        refused: Default::default(),
        never_launched: false,
    }
}

/// Stage `files` (name and bytes) in `dir`'s staging folder, as the run
/// wrote them.
fn stage(dir: &Path, files: &[(&str, Vec<u8>)]) {
    std::fs::create_dir_all(dir.join(STAGING)).unwrap();
    for (name, bytes) in files {
        std::fs::write(dir.join(STAGING).join(name), bytes).unwrap();
    }
}

fn keep_as(unit: &Unit, record: &TaskRecord, status: TaskStatus) -> (TaskResult, Kept) {
    let outputs = ["1.png", "2.png"]
        .iter()
        .map(|name| RunOutput {
            name: (*name).to_string(),
            path: format!("{STAGING}/{name}"),
            mime: "image/png".to_string(),
            sha256: None,
            size: None,
            part: false,
        })
        .collect();
    let mut result = TaskResult {
        outputs,
        ..TaskResult::default()
    };
    let kept = unit.service.keep_outputs(record, &status, &mut result);
    (result, kept)
}

fn says(notes: &[String], text: &str) -> bool {
    notes.iter().any(|note| note.contains(text))
}

#[test]
fn each_staged_piece_lands_cut_to_size_at_its_file_and_a_missing_one_is_said() {
    let (unit, dir) = rig();
    stage(
        &dir,
        &[
            ("2.png", drawn(64)),
            ("1.png", drawn(64)),
            // What the job didn't plan is left out, and said.
            ("7.png", drawn(64)),
            ("notes.txt", b"hi".to_vec()),
        ],
    );
    let (mut result, kept) = keep_as(&unit, &record(job(&[], false)), TaskStatus::Succeeded);
    assert_eq!(kept.missing, None);
    kept.say(&TaskStatus::Succeeded, &mut result);
    let notes = &result.notes;
    for said in [
        ".pw-pieces/7.png was left out",
        ".pw-pieces/notes.txt was left out",
        "Short: 2 of the 3 pieces asked for tileset/pond's tiles were made; piece 3 (stone) is missing. \
         Ask for the rest again with missing.",
    ] {
        assert!(says(notes, said), "{said}: {notes:?}");
    }
    // The set is held to the pieces its spec names, as every other path
    // holds it: the third is said missing at its place in the spec.
    let set = notes
        .iter()
        .find(|note| note.contains("isn't the whole set yet"));
    let set = set.expect("the set is said short");
    assert!(
        set.contains("at /pieces/2: expected a picture of the piece \"stone\", found none"),
        "{set}"
    );
    assert_eq!(set.matches("/pieces/").count(), 1, "{set}");
    // The staged files never land as parts of their own.
    assert_eq!(notes.len(), 4, "{notes:?}");
    assert!(
        result.summary.starts_with(
            "Kept as tileset/pond: 2 of the 3 pieces planned (piece 1 (grass), piece 2 (dirt))."
        ),
        "{}",
        result.summary
    );
    assert!(!dir.join(STAGING).exists(), "the staging folder is gone");
    let pond = made(&dir).load_item(&key("tileset/pond")).unwrap().unwrap();
    let paths: Vec<&str> = pond.parts.iter().map(|part| part.path.as_str()).collect();
    assert_eq!(
        paths,
        ["art/tiles/pond-grass.png", "art/tiles/pond-dirt.png"]
    );
    let tile = image::open(dir.join("art/tiles/pond-dirt.png")).unwrap();
    assert_eq!(
        (tile.width(), tile.height()),
        (16, 16),
        "cut to the part's size"
    );
    assert_eq!(
        tile.to_rgba8().get_pixel(15, 15).0[..3],
        [200, 30, 30],
        "cut out of its background"
    );
}

#[test]
fn a_redrawn_piece_replaces_the_file_it_had_and_the_part_keeps_the_pieces_order() {
    let (unit, dir) = rig();
    let held = [
        "art/tiles/pond-grass.png".to_owned(),
        "art/tiles/pond-dirt.png".to_owned(),
        "art/tiles/pond-stone.png".to_owned(),
    ];
    // The set has its three tiles and an icon; the second tile is redrawn.
    let mut pond = item("tileset/pond");
    for (path, bytes) in [
        (&held[2], drawn(16)),
        (&held[0], drawn(16)),
        (&held[1], drawn(16)),
    ] {
        std::fs::create_dir_all(dir.join("art/tiles")).unwrap();
        std::fs::write(dir.join(path), &bytes).unwrap();
        pond.parts.push(part("tiles", path, "image/png", &bytes));
    }
    FsStateStore::new(&dir).save_item(&pond).unwrap();
    let mut asked = job(&held, false);
    asked.pieces.retain(|piece| piece.n == 2);
    stage(&dir, &[("2.png", drawn(64))]);
    let (mut result, kept) = keep_as(&unit, &record(asked), TaskStatus::Succeeded);
    kept.say(&TaskStatus::Succeeded, &mut result);
    assert!(result.notes.is_empty(), "{:?}", result.notes);
    let pond = made(&dir).load_item(&key("tileset/pond")).unwrap().unwrap();
    let paths: Vec<&str> = pond.parts.iter().map(|part| part.path.as_str()).collect();
    assert_eq!(paths, held.iter().map(String::as_str).collect::<Vec<_>>());
    // The new tile, cut out, in place of the 16x16 one it had, which was
    // a picture with its white background still on it.
    let redrawn = image::open(dir.join(&held[1])).unwrap().to_rgba8();
    assert_eq!(redrawn.get_pixel(0, 0).0[..3], [200, 30, 30]);
}

#[test]
fn nothing_staged_lands_nothing_and_says_so() {
    let (unit, dir) = rig();
    let (_, kept) = keep_as(&unit, &record(job(&[], false)), TaskStatus::Succeeded);
    assert!(kept.missing.unwrap().starts_with("Nothing landed"));
    // A piece that isn't a picture is said, and lands nothing either.
    stage(&dir, &[("1.png", b"not a picture".to_vec())]);
    let (result, kept) = keep_as(&unit, &record(job(&[], false)), TaskStatus::Succeeded);
    assert!(kept.missing.is_some());
    assert!(
        says(&result.notes, "piece 1 (grass) wasn't kept"),
        "{:?}",
        result.notes
    );
    assert!(says(
        &result.notes,
        "none of the pieces of tileset/pond's tiles"
    ));
}

#[test]
fn a_task_that_did_not_succeed_lands_no_piece_and_clears_the_staging_folder() {
    let (unit, dir) = rig();
    stage(&dir, &[("1.png", drawn(64))]);
    let failed = TaskStatus::Failed {
        message: "stopped".to_string(),
    };
    let (_, kept) = keep_as(&unit, &record(job(&[], false)), failed);
    assert!(kept.lines.is_empty());
    assert!(!dir.join(STAGING).exists());
}

#[test]
fn pieces_that_cannot_be_read_written_or_named_are_said_and_two_missing_are_listed() {
    let (unit, dir) = rig();
    let mut asked = job(&[], false);
    asked.pieces[1].path = "../out.png".to_owned();
    // The first piece's staging file is a folder, the second's file has no
    // project path, and the third can't be written where a file stands.
    std::fs::create_dir_all(dir.join(STAGING).join("1.png")).unwrap();
    stage(&dir, &[("2.png", drawn(64)), ("3.png", drawn(64))]);
    std::fs::write(dir.join("art"), "").unwrap();
    let (result, kept) = keep_as(&unit, &record(asked), TaskStatus::Succeeded);
    assert!(kept.lines.is_empty());
    let notes = &result.notes;
    for said in [
        ".pw-pieces/1.png wasn't kept",
        "piece 2 (dirt) wasn't kept",
        "piece 3 (stone) wasn't kept: PolyWright couldn't write art/tiles/pond-stone.png",
    ] {
        assert!(says(notes, said), "{said}: {notes:?}");
    }
    // With the folder back, two of the three missing are both listed.
    std::fs::remove_file(dir.join("art")).unwrap();
    stage(&dir, &[("3.png", drawn(64))]);
    let (result, _) = keep_as(&unit, &record(job(&[], false)), TaskStatus::Succeeded);
    assert!(
        says(
            &result.notes,
            "1 of the 3 pieces asked for tileset/pond's tiles were made; piece 1 (grass), \
             piece 2 (dirt) are missing."
        ),
        "{:?}",
        result.notes
    );
}

#[test]
fn a_part_with_no_picture_rules_keeps_its_pieces_as_drawn_and_an_unread_item_lands_nothing() {
    let (unit, dir) = rig();
    let mut kinds = hop_kinds();
    kinds[0].parts[0].contract = None;
    for kind in &kinds {
        unit.rig.store.inner.save_kind(kind).unwrap();
    }
    stage(&dir, &[("1.png", drawn(32))]);
    let (_, kept) = keep_as(&unit, &record(job(&[], false)), TaskStatus::Succeeded);
    assert_eq!(kept.missing, None);
    let tile = image::open(dir.join("art/tiles/pond-grass.png")).unwrap();
    assert_eq!((tile.width(), tile.height()), (32, 32), "kept as drawn");
    // A record that can't be read, in a task of its own.
    let (unit, dir) = rig();
    stage(&dir, &[("1.png", drawn(32))]);
    unit.rig.store.fail.set("load_item");
    let (result, _) = keep_as(&unit, &record(job(&[], false)), TaskStatus::Succeeded);
    unit.rig.store.fail.clear("load_item");
    assert!(
        says(&result.notes, "PolyWright couldn't read tileset/pond"),
        "{:?}",
        result.notes
    );
    // Nor one the task was given.
    let (unit, dir) = rig();
    let records = dir.join(".polywright/items/tileset");
    std::fs::create_dir_all(&records).unwrap();
    std::fs::write(records.join("pond.yaml"), "not: [yaml").unwrap();
    stage(&dir, &[("1.png", drawn(32))]);
    let (result, _) = keep_as(&unit, &record(job(&[], false)), TaskStatus::Succeeded);
    let said = "PolyWright couldn't read what the task was given: tileset/pond";
    assert!(says(&result.notes, said), "{:?}", result.notes);
}

#[test]
fn a_piece_planned_as_jpeg_lands_as_jpeg() {
    let (unit, dir) = rig();
    let mut kinds = hop_kinds();
    kinds[0].parts[0].contract = None;
    kinds[0].parts[0].accepts = vec!["image/jpeg".to_owned()];
    for kind in &kinds {
        unit.rig.store.inner.save_kind(kind).unwrap();
    }
    let mut asked = job(&[], false);
    asked.pieces.truncate(1);
    asked.pieces[0].path = "art/tiles/pond-tiles.jpg".to_owned();
    stage(&dir, &[("1.png", drawn(32))]);
    let (_, kept) = keep_as(&unit, &record(asked), TaskStatus::Succeeded);
    assert_eq!(kept.missing, None);
    let bytes = std::fs::read(dir.join("art/tiles/pond-tiles.jpg")).unwrap();
    assert_eq!(&bytes[..2], [0xFF, 0xD8], "a JPEG");
}

/// The pond set of a `tile_sheet@1` kind of 16 pixel tiles, two to a row
/// (`spec` the kind's other values), its spec naming three tiles, holding
/// `held` at the sheet's file when there is one; and its job.
fn packed_pond(unit: &Unit, dir: &Path, spec: &str, held: Option<Vec<u8>>) -> PiecesJob {
    use polywright_core::kind::tile_sheet::{SheetSpec, TileSpec};
    let text = format!(
        "id = \"tileset\"\nname = \"Tile Set\"\n[[parts]]\nname = \"tiles\"\n\
         accepts = [\"image/*\"]\ncontract = \"tile_sheet@1\"\n\
         spec = {{ tile_size = 16, columns = 2{spec} }}\n[layout]\nfolder = \"art/tilesets\"\n"
    );
    let kind: polywright_core::kind::KindDef = toml::from_str(&text).unwrap();
    unit.rig.store.inner.save_kind(&kind).unwrap();
    let path = "art/tilesets/pond.png";
    let tiles: Vec<TileSpec> = ["grass", "dirt", "water"]
        .map(|name| TileSpec {
            name: name.to_owned(),
            shape: PieceShape::Fill,
            look: String::new(),
        })
        .to_vec();
    let mut pond = item("tileset/pond");
    pond.fields
        .insert("tiles".to_owned(), serde_json::to_value(&tiles).unwrap());
    if let Some(bytes) = held {
        std::fs::create_dir_all(dir.join("art/tilesets")).unwrap();
        std::fs::write(dir.join(path), &bytes).unwrap();
        pond.parts.push(part("tiles", path, "image/png", &bytes));
    }
    FsStateStore::new(dir).save_item(&pond).unwrap();
    let spec = SheetSpec {
        tile_size: 16,
        columns: 2,
        tiles,
        alpha: true,
        pixel_art: false,
    };
    PiecesJob::packed((&kind.id, "tiles"), path, &spec)
}

/// A 32x32 sheet whose last cell is blue, as a PNG.
fn blue_corner() -> Vec<u8> {
    let picture = image::RgbaImage::from_fn(32, 32, |x, y| match x >= 16 && y >= 16 {
        true => image::Rgba([0, 0, 255, 255]),
        false => image::Rgba([0, 0, 0, 0]),
    });
    let mut out = std::io::Cursor::new(Vec::new());
    picture.write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

#[test]
fn a_sheet_s_pieces_are_packed_into_its_cells_over_the_sheet_it_had() {
    // Live run 12's tile set kept one 128x128 sheet of 16 px tiles: each
    // tile is drawn on its own and packed into its cell, in order.
    let (unit, dir) = rig();
    let job = packed_pond(&unit, &dir, ", pixel_art = true", Some(blue_corner()));
    stage(&dir, &[("1.png", drawn(64)), ("2.png", drawn(64))]);
    let (result, kept) = keep_as(&unit, &record(job), TaskStatus::Succeeded);
    assert_eq!(kept.missing, None, "{:?}", result.notes);
    let sheet = image::open(dir.join("art/tilesets/pond.png"))
        .unwrap()
        .to_rgba8();
    assert_eq!(sheet.dimensions(), (32, 32));
    // Each drawn tile's red middle is in its own cell; the cell nothing
    // drew stays clear, and the one the sheet had stays as it was.
    assert_eq!(sheet.get_pixel(8, 7).0[..3], [200, 30, 30]);
    assert_eq!(sheet.get_pixel(24, 7).0[..3], [200, 30, 30]);
    assert_eq!(sheet.get_pixel(8, 24).0[3], 0);
    assert_eq!(sheet.get_pixel(24, 24).0, [0, 0, 255, 255]);
    assert!(
        says(&result.notes, "piece 3 (water) is missing"),
        "{:?}",
        result.notes
    );
    // The item keeps one file for the part, the sheet, and its own names.
    let pond = made(&dir).load_item(&key("tileset/pond")).unwrap().unwrap();
    let files: Vec<&str> = pond.parts.iter().map(|part| part.path.as_str()).collect();
    assert_eq!(files, ["art/tilesets/pond.png"]);
    assert!(pond.fields.get("tile_names").is_none());
}

#[test]
fn a_sheet_starts_clear_when_it_had_none_of_its_size_and_says_what_it_could_not_keep() {
    // A sheet of another size, or none, starts clear.
    let (unit, dir) = rig();
    let job = packed_pond(&unit, &dir, "", Some(drawn(16)));
    stage(
        &dir,
        &[("1.png", drawn(64)), ("2.png", b"no picture".to_vec())],
    );
    let (result, _) = keep_as(&unit, &record(job), TaskStatus::Succeeded);
    let sheet = image::open(dir.join("art/tilesets/pond.png"))
        .unwrap()
        .to_rgba8();
    assert_eq!(sheet.get_pixel(24, 24).0[3], 0);
    assert!(
        says(&result.notes, "piece 2 (dirt) wasn't kept"),
        "{:?}",
        result.notes
    );
    // A kind that gives only the tile size still packs, the cell's size.
    let (unit, dir) = rig();
    let job = packed_pond(&unit, &dir, "", None);
    stage(&dir, &[("1.png", drawn(64))]);
    let (result, kept) = keep_as(&unit, &record(job), TaskStatus::Succeeded);
    assert_eq!(kept.missing, None, "{:?}", result.notes);
    let sheet = image::open(dir.join("art/tilesets/pond.png"))
        .unwrap()
        .to_rgba8();
    assert_eq!(sheet.dimensions(), (32, 32));
    // A sheet that can't be written is said, and nothing is kept.
    let (unit, dir) = rig();
    let job = packed_pond(&unit, &dir, "", None);
    std::fs::create_dir_all(dir.join("art/tilesets/pond.png")).unwrap();
    stage(&dir, &[("1.png", drawn(64))]);
    let (result, _) = keep_as(&unit, &record(job), TaskStatus::Succeeded);
    assert!(
        says(&result.notes, "tileset/pond's tiles sheet wasn't kept"),
        "{:?}",
        result.notes
    );
}

#[test]
fn a_set_landed_whole_keeps_each_piece_as_a_file_of_its_own_name_and_says_nothing_short() {
    let (unit, dir) = rig();
    stage(
        &dir,
        &[
            ("1.png", drawn(64)),
            ("2.png", drawn(64)),
            ("3.png", drawn(64)),
        ],
    );
    let outputs: Vec<RunOutput> = (1..=3)
        .map(|n| RunOutput {
            name: format!("{n}.png"),
            path: format!("{STAGING}/{n}.png"),
            mime: "image/png".to_string(),
            sha256: None,
            size: None,
            part: false,
        })
        .collect();
    let mut result = TaskResult {
        outputs,
        ..TaskResult::default()
    };
    let record = record(job(&[], false));
    let kept = unit
        .service
        .keep_outputs(&record, &TaskStatus::Succeeded, &mut result);
    assert_eq!(kept.missing, None, "{:?}", result.notes);
    assert!(result.notes.is_empty(), "{:?}", result.notes);
    let pond = made(&dir).load_item(&key("tileset/pond")).unwrap().unwrap();
    let paths: Vec<&str> = pond.parts.iter().map(|part| part.path.as_str()).collect();
    assert_eq!(
        paths,
        [
            "art/tiles/pond-grass.png",
            "art/tiles/pond-dirt.png",
            "art/tiles/pond-stone.png"
        ]
    );
    for path in paths {
        assert!(dir.join(path).is_file(), "{path}");
    }
}

#[test]
fn a_file_of_no_piece_the_set_holds_is_said_extra_when_pieces_land() {
    let (unit, dir) = rig();
    // The set holds a picture no piece of its spec names.
    let mut pond = item("tileset/pond");
    std::fs::create_dir_all(dir.join("art/tiles")).unwrap();
    std::fs::write(dir.join("art/tiles/pond-title.png"), drawn(16)).unwrap();
    pond.parts.push(part(
        "tiles",
        "art/tiles/pond-title.png",
        "image/png",
        &drawn(16),
    ));
    FsStateStore::new(&dir).save_item(&pond).unwrap();
    stage(
        &dir,
        &[
            ("1.png", drawn(64)),
            ("2.png", drawn(64)),
            ("3.png", drawn(64)),
        ],
    );
    let mut result = TaskResult::default();
    let record = record(job(&[], false));
    unit.service
        .keep_outputs(&record, &TaskStatus::Succeeded, &mut result);
    let set = result
        .notes
        .iter()
        .find(|note| note.contains("isn't the whole set yet"));
    let set = set.expect("the extra file is said");
    assert!(set.contains("at /pieces/3"), "{set}");
    assert!(set.contains("another picture of \"title\""), "{set}");
    assert!(!set.contains("found none"), "{set}");
}

mod sheet_checks;
