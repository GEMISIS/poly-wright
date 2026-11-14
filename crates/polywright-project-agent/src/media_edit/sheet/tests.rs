//! What the media editor's model is told of a sheet of frames.

use leviath_core::mime::MimeType;
use polywright_context::testing::Seed as _;
use polywright_core::conversation::{FileContext, FilePart};
use polywright_core::store::StateStore as _;

use super::*;
use crate::tests::animation::{animated_kinds, animator, knight_sheet};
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
fn one_frame_s_own_picture_is_changed_at_the_frame_s_size() {
    let (unit, sheet) = knight();
    let pose = key_pose(&unit, &sheet);
    let said = unit
        .service
        .frame_rule(&file(&pose, "image/png", Some(("hero/knight", "sprite"))));
    assert_eq!(
        said.as_deref(),
        Some(
            "The picture is one frame of an animation, 4x4 pixels: PolyWright scales what you \
             make back to that size, so keep its shape and framing, and change only what is \
             asked."
        )
    );
    // Its dispatch is not refused: it is no sheet.
    assert!(unit.service.edit_file(Some(&pose)).is_ok());
}

#[test]
fn any_other_file_is_told_nothing_of_frames() {
    let (unit, sheet) = knight();
    let rule = |file: EditFile| unit.service.frame_rule(&file);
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
    // Nor is an animated part's sheet, which never reaches the editor.
    assert_eq!(
        rule(file(&sheet, "image/png", Some(("hero/knight", "sprite")))),
        None
    );
}

/// The knight's sprite, as a part.
fn sprite() -> FilePart {
    FilePart {
        item: "hero/knight".to_owned(),
        slot: "sprite".to_owned(),
    }
}

#[test]
fn the_file_line_of_an_animated_sheet_names_its_maker_and_the_change_never_the_editor() {
    let (unit, sheet) = knight();
    unit.rig
        .store
        .inner
        .save_specialist(&animator("hero"))
        .unwrap();
    let line = unit
        .service
        .file_line(&FileContext::media(&sheet, "image/png", Some(sprite())));
    // Live run 10: the editor was dispatched for the sheet, and every
    // answer came back another size. The part's maker changes it, from
    // the frames it has.
    assert!(!line.contains("dispatch `media-editor`"), "{line}");
    assert!(
        line.contains(&format!(
            "{sheet} is the sheet of `hero/knight`'s `sprite`, its frames laid out in one \
             picture, so the media editor never changes it as a whole: a change to it is made \
             by the agent that makes that part, `hero-animator`, which redraws its key pose \
             from the one it has, then each frame from the frame it has, with the change. \
             Dispatch `hero-animator` with `target` set to `hero/knight`, `slot` set to \
             `sprite`, the change in `task`, and `animation` set to {{\"change\": true}}; add \
             `state`, and `frame`, to change only those."
        )),
        "{line}"
    );
    // The count of pictures, before anything is spent.
    assert!(
        line.contains(
            "A change of all of it redraws 6 pictures, each paid for: its key pose, then each \
             of the 5 frames it changes."
        ),
        "{line}"
    );
    assert!(
        line.ends_with("Never dispatch the media editor for it."),
        "{line}"
    );
    // One frame's own picture is still the editor's.
    let pose = key_pose(&unit, &sheet);
    let line = unit
        .service
        .file_line(&FileContext::media(&pose, "image/png", Some(sprite())));
    assert!(line.contains("`media-editor`"), "{line}");
    assert!(!line.contains("\"change\": true"), "{line}");
}

#[test]
fn a_dispatch_of_the_editor_for_a_sheet_is_refused_before_any_run() {
    let (unit, sheet) = knight();
    // With no agent that makes the part: said, and that one can be made.
    let refused = unit.service.edit_file(Some(&sheet)).unwrap_err();
    assert_eq!(
        refused,
        format!(
            "{sheet} is the sheet of `hero/knight`'s `sprite`, its frames laid out in one \
             picture, so the media editor never changes it as a whole: a change to it is made \
             by the agent that makes that part, which redraws each frame from the one it has, \
             and no agent of this project makes it. Tell the user so, and that an agent can be \
             created to make it; dispatch nothing for it now. Nothing ran."
        )
    );
    // With one: whom to dispatch, and how.
    unit.rig
        .store
        .inner
        .save_specialist(&animator("hero"))
        .unwrap();
    let refused = unit.service.edit_file(Some(&sheet)).unwrap_err();
    assert!(
        refused.contains("Dispatch `hero-animator` with `target`"),
        "{refused}"
    );
    assert!(refused.ends_with("Nothing ran."), "{refused}");
    // Two agents that make it are both named; one for another slot of
    // the kind, or another kind, is not.
    let mut other = animator("hero");
    other.id = "hero-painter".to_owned();
    unit.rig.store.inner.save_specialist(&other).unwrap();
    let mut elsewhere = animator("hero");
    elsewhere.id = "hero-iconist".to_owned();
    elsewhere.produces[0].slot = Some("icon".to_owned());
    unit.rig.store.inner.save_specialist(&elsewhere).unwrap();
    unit.rig
        .store
        .inner
        .save_specialist(&animator("slime"))
        .unwrap();
    let refused = unit.service.edit_file(Some(&sheet)).unwrap_err();
    assert!(
        refused.contains("Dispatch `hero-animator` or `hero-painter` with"),
        "{refused}"
    );
    assert!(!refused.contains("hero-iconist") && !refused.contains("slime"));
    assert!(unit.rig.backend.started().is_empty());
    // A part whose item doesn't parse is made by no one.
    let none = FilePart {
        item: "no key".to_owned(),
        slot: "sprite".to_owned(),
    };
    assert!(unit.service.part_makers(&none).is_empty());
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
    // The words a change by its maker is refused with too (one check).
    assert!(
        refused.starts_with("`hero/knight`'s `sprite` doesn't hold to its contract as it stands ("),
        "{refused}"
    );
    assert!(
        refused.ends_with(
            "so it can't be changed: it has to be made again, or have its missing frames drawn, \
             first, by the agent that makes it. Nothing ran."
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
    assert_eq!(unit.service.part_refusal(&sheet, Some(&part)), None);
}

/// The media editor's task that changed `path`, `item`'s `slot`.
fn edited(path: &str) -> polywright_core::task::TaskRecord {
    let mut task = crate::tests::records::task(1, polywright_core::TaskStatus::Succeeded, &[]);
    task.landing = Some(polywright_core::task::TaskLanding {
        edit: Some(polywright_core::task::FileEdit {
            path: path.to_owned(),
            mime: "image/png".to_owned(),
            handed: None,
        }),
        ..polywright_core::task::TaskLanding::default()
    });
    task
}

/// `item`'s `slot` on the repair ledger, the media editor's.
fn editor_repair(item: &str, slot: &str) -> crate::mend::Repair {
    crate::mend::Repair {
        item: ItemKey::parse(item).unwrap(),
        slot: slot.to_owned(),
        agent: polywright_agents::MEDIA_EDITOR_ID.to_owned(),
        asked: "Add an outline.".to_owned(),
        failures: Vec::new(),
        repairs: Vec::new(),
        running: false,
        sha256: None,
        exhausted: false,
        conversation: None,
    }
}

#[test]
fn the_editor_s_capped_report_offers_what_the_part_s_maker_can_do() {
    use polywright_core::kind::animation::files::{self, Animation, Strip};
    let (unit, sheet) = knight();
    for kind in ["hero", "slime", "character"] {
        let agent = animator(kind);
        unit.rig.store.inner.save_specialist(&agent).unwrap();
    }
    // A still part: made again from the item's fields, a new picture.
    let still = unit.service.editor_maker(
        &edited("art/mira.png"),
        &editor_repair("character/mira", "sheet"),
    );
    assert_eq!(
        still.as_deref(),
        Some(
            "Have character-animator make character/mira's sheet again from the item's \
             fields, asking for the change: a new picture, not this one changed."
        )
    );
    // An animated part's key pose: its frames, redrawn from what it has.
    let pose = key_pose(&unit, &sheet);
    let frames = unit
        .service
        .editor_maker(&edited(&pose), &editor_repair("hero/knight", "sprite"));
    assert_eq!(
        frames.as_deref(),
        Some(
            "Have hero-animator, which makes hero/knight's sprite, redraw its frames from the \
             ones it has, with the change: dispatch it with `target`, `slot` and `animation` \
             {\"change\": true}."
        )
    );
    // A frame's own file: that frame, from the one it has.
    let catalog = polywright_core::kind::KindCatalog::with_project(animated_kinds()).0;
    let spec = catalog.slot("slime", "body").unwrap().animation().unwrap();
    let frame = || image::RgbaImage::from_pixel(4, 4, image::Rgba([9, 9, 9, 255]));
    let animation = Animation {
        key: Some(frame()),
        states: vec![Strip {
            name: "wiggle".to_owned(),
            fps: None,
            looping: true,
            frames: vec![frame(), frame()],
        }],
    };
    let mut blob = crate::tests::kinds::item("slime/blob");
    blob.fields.insert("hp".to_owned(), serde_json::json!(3));
    let layout = polywright_core::kind::Layout::new("art/slimes", "{id}/{slot}.{ext}");
    let registry = leviath_core::mime::MimeRegistry::builtin();
    let root = &unit.rig.project.root;
    files::write(
        root,
        &mut blob,
        ("body", &spec),
        &layout,
        &animation,
        &registry,
    )
    .unwrap();
    unit.rig.store.inner.save_item(&blob).unwrap();
    let second = blob
        .parts
        .iter()
        .map(|part| part.path.as_str().to_owned())
        .find(|path| path.ends_with("wiggle-2.png"))
        .unwrap();
    let one = unit
        .service
        .editor_maker(&edited(&second), &editor_repair("slime/blob", "body"));
    assert_eq!(
        one.as_deref(),
        Some(
            "Have slime-animator, which makes slime/blob's body, redraw its wiggle frame 2 from \
             the one it has, with the change: dispatch it with `target`, `slot` and `animation` \
             {\"change\": true, \"state\": \"wiggle\", \"frame\": 2}."
        )
    );
    // A task that names no file is offered the part's frames.
    let mut bare = edited(&second);
    bare.landing = None;
    let any = unit
        .service
        .editor_maker(&bare, &editor_repair("slime/blob", "body"));
    assert!(any.unwrap().contains("redraw its frames"));
    // A maker's own report needs none, and nor does a part no agent makes.
    let mut repair = editor_repair("hero/knight", "sprite");
    repair.agent = "hero-animator".to_owned();
    assert_eq!(unit.service.editor_maker(&edited(&pose), &repair), None);
    let nobody = editor_repair("tileset/forest", "tiles");
    assert_eq!(unit.service.editor_maker(&edited(FOREST), &nobody), None);
}
