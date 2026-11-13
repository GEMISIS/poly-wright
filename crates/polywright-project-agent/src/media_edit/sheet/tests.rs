//! What the media editor's model is told of a sheet of frames.

use leviath_core::mime::MimeType;
use polywright_context::testing::Seed as _;
use polywright_core::conversation::{FileContext, FilePart};
use polywright_core::kind::animation::files::IndexState;

use super::*;
use crate::tests::animation::{animated_kinds, knight_sheet};
use crate::tests::kinds::with_story;
use crate::tests::support::*;

/// A tile set whose sheet PolyWright packs from its tiles.
const TILESET: &str = "id = \"tileset\"\nname = \"Tile set\"\n[[parts]]\nname = \"tiles\"\n\
                       accepts = [\"image/*\"]\ncontract = \"tile_sheet@1\"\n\
                       spec = { tile_size = 16 }\n";

/// The forest tile set's sheet.
const FOREST: &str = "art/forest.png";

/// The story project with the knight's sprite kept as a sheet in it, and
/// the forest tile set's packed sheet: the unit, and the knight's sheet's
/// path.
fn knight() -> (Unit, String) {
    let rig = Rig::new(Vec::new());
    with_story(&rig);
    for kind in animated_kinds() {
        rig.store.inner.save_kind(&kind).unwrap();
    }
    rig.store
        .inner
        .save_kind(&toml::from_str(TILESET).unwrap())
        .unwrap();
    let (knight, sheet) = knight_sheet(&rig.project.root, [0, 0, 255, 255]);
    rig.store.inner.save_item(&knight).unwrap();
    let bytes = crate::tests::media_edit::picture(32, 16, [0, 128, 0, 255]);
    std::fs::write(rig.project.root.join(FOREST), &bytes).unwrap();
    let mut forest = crate::tests::kinds::item("tileset/forest");
    let at = panel_spec::path::ProjectPath::new(FOREST).unwrap();
    let registry = leviath_core::mime::MimeRegistry::builtin();
    let part = polywright_core::item::PartRef::detect("tiles", at, bytes, &registry);
    forest.parts.push(part);
    rig.store.inner.save_item(&forest).unwrap();
    (rig.unit(), sheet)
}

/// The knight's key pose's path: its picture that is not its sheet.
fn key_pose(unit: &Unit, sheet: &str) -> String {
    let knight = unit.service.item(&ItemKey::parse("hero/knight").unwrap());
    let knight = knight.unwrap().unwrap();
    let pose = knight
        .parts
        .iter()
        .find(|part| part.path.as_str() != sheet && part.blob.mime_type.kind() == "image");
    pose.unwrap().path.as_str().to_owned()
}

/// The file at `path`, of the type `mime`, `item`'s `slot` when named.
fn file(path: &str, mime: &str, part: Option<(&str, &str)>) -> EditFile {
    EditFile {
        path: path.to_owned(),
        mime: MimeType::parse(mime).unwrap(),
        part: part.map(|(item, slot)| FilePart {
            item: item.to_owned(),
            slot: slot.to_owned(),
        }),
    }
}

#[test]
fn the_sheet_of_an_animated_part_is_changed_with_every_frame_kept_in_its_cell() {
    let (unit, sheet) = knight();
    let said = unit
        .service
        .sheet_rule(&file(&sheet, "image/png", Some(("hero/knight", "sprite"))))
        .unwrap();
    assert!(
        said.starts_with("The picture is a sheet of 5 frames, each 4x4 pixels, in "),
        "{said}"
    );
    assert!(
        said.contains("its states, in order, with their frames: idle (2), walk (3)."),
        "{said}"
    );
    assert!(
        said.ends_with(
            "Keep the sheet's size and every frame in its cell: make the change in each frame, \
             and move, add or remove none."
        ),
        "{said}"
    );
    let size = image::image_dimensions(unit.rig.project.root.join(&sheet)).unwrap();
    assert!(
        said.contains(&format!("{}x{} pixels in all", size.0, size.1)),
        "{said}"
    );
}

#[test]
fn one_frame_s_own_picture_is_changed_at_the_frame_s_size() {
    let (unit, sheet) = knight();
    let pose = key_pose(&unit, &sheet);
    let said = unit
        .service
        .sheet_rule(&file(&pose, "image/png", Some(("hero/knight", "sprite"))));
    assert_eq!(
        said.as_deref(),
        Some(
            "The picture is one frame of an animation, 4x4 pixels: keep that size, and change \
             only what is asked."
        )
    );
    // Its dispatch is not refused: it is no sheet.
    assert!(unit.service.edit_file(Some(&pose)).is_ok());
}

#[test]
fn any_other_file_is_told_nothing_of_frames() {
    let (unit, sheet) = knight();
    let rule = |file: EditFile| unit.service.sheet_rule(&file);
    // A loose picture; a part whose item names none, or none the project
    // holds; a part with no contract; and a tile sheet, no animation.
    assert_eq!(rule(file(&sheet, "image/png", None)), None);
    assert_eq!(
        rule(file(&sheet, "image/png", Some(("no key", "sprite")))),
        None
    );
    assert_eq!(
        rule(file(&sheet, "image/png", Some(("hero/nobody", "sprite")))),
        None
    );
    assert_eq!(
        rule(file(
            "art/mira.png",
            "image/png",
            Some(("character/mira", "sheet"))
        )),
        None
    );
    assert_eq!(
        rule(file(FOREST, "image/png", Some(("tileset/forest", "tiles")))),
        None
    );
}

#[test]
fn a_tile_sheet_is_never_changed_as_a_whole_and_nothing_runs() {
    let (unit, _) = knight();
    let refused = unit.service.edit_file(Some(FOREST)).unwrap_err();
    assert_eq!(
        refused,
        "art/forest.png is the `tiles` part of `tileset/forest`, a tile sheet PolyWright packs \
         from its tiles, each drawn alone, so it is never changed as a whole: a tile is \
         changed, or made again, by the agent that makes them, with `target` and `slot`. \
         Nothing ran."
    );
    // The Project Agent is told so, and offered no editor.
    let part = FilePart {
        item: "tileset/forest".to_owned(),
        slot: "tiles".to_owned(),
    };
    let line = unit
        .service
        .file_line(&FileContext::media(FOREST, "image/png", Some(part)));
    assert!(line.contains("a tile sheet PolyWright packs"), "{line}");
    assert!(
        line.ends_with("Never dispatch the media editor for it."),
        "{line}"
    );
    assert!(!line.contains("dispatch `media-editor`"), "{line}");
    assert!(unit.rig.backend.started().is_empty());
}

#[test]
fn a_sheet_unlike_its_spec_is_made_again_first_and_nothing_runs() {
    let (unit, sheet) = knight();
    // The sheet on disk is twice as wide as the spec's states lay out.
    let full = unit.rig.project.root.join(&sheet);
    let (width, height) = image::image_dimensions(&full).unwrap();
    let wide = crate::tests::media_edit::picture(width * 2, height, [0, 0, 255, 255]);
    std::fs::write(&full, wide).unwrap();
    let refused = unit.service.edit_file(Some(&sheet)).unwrap_err();
    assert!(
        refused.starts_with(&format!(
            "{sheet} is the sheet of `hero/knight`'s `sprite`, and it isn't the sheet that part \
             asks for ("
        )),
        "{refused}"
    );
    assert!(
        refused.ends_with(
            "so it can't be changed in place: it has to be made again first, by the agent that \
             makes it. Nothing ran."
        ),
        "{refused}"
    );
    assert!(unit.rig.backend.started().is_empty());
    // A sheet that can't be read any more is not refused for it here.
    std::fs::remove_file(&full).unwrap();
    let part = FilePart {
        item: "hero/knight".to_owned(),
        slot: "sprite".to_owned(),
    };
    assert_eq!(
        unit.service.part_refusal(&sheet, "image/png", Some(&part)),
        None
    );
}

/// A state named `name` with `frames`.
fn state(name: &str, frames: Vec<Frame>) -> IndexState {
    IndexState {
        name: name.to_owned(),
        fps: None,
        looping: true,
        frames,
    }
}

#[test]
fn a_sheet_s_frames_are_its_cells_each_counted_once() {
    let (unit, _) = knight();
    let knight = unit.service.item(&ItemKey::parse("hero/knight").unwrap());
    let knight = knight.unwrap().unwrap();
    let (_, index) = load_index(&unit.rig.project.root, &knight, "sprite").unwrap();
    let cell = |x: u32, y: u32| Frame::Cell { x, y };
    let own = || Frame::File {
        file: "idle-1.png".to_owned(),
    };
    // Two states share a cell; a frame of its own file is not in the
    // sheet.
    let shared = Index {
        states: vec![
            state("idle", vec![cell(0, 0), cell(4, 0), own()]),
            state("walk", vec![cell(4, 0), cell(8, 0)]),
        ],
        ..index.clone()
    };
    let said = rule(&shared, None).unwrap();
    assert!(
        said.starts_with(
            "The picture is a sheet of 3 frames, each 4x4 pixels, in 3 columns and 1 rows;"
        ),
        "{said}"
    );
    assert!(said.contains("idle (2), walk (2)."), "{said}");
    // Its size unread, the sheet is told without it.
    assert!(!said.contains("in all"), "{said}");
    // An index of frame files alone names no sheet.
    let files = Index {
        states: vec![state("idle", vec![own()])],
        ..index
    };
    assert_eq!(rule(&files, None), None);
}
