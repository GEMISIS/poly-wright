use std::path::Path;

use ::image::{Rgba, RgbaImage};
use leviath_core::mime::MimeRegistry;
use panel_spec::path::ProjectPath;
use serde_json::json;

use super::*;
use crate::item::ItemKey;
use crate::kind::animation::files::{Animation, Strip};
use crate::kind::{KindDef, Layout};

/// A hero whose sprite is kept as one sheet of 4x4 frames beside its
/// index: an idle of two frames and a walk of three; and a deck keeping a
/// set of three 8x8 pictures.
fn catalog() -> KindCatalog {
    let kinds: Vec<KindDef> = [
        r#"
id = "hero"
name = "Hero"
[[parts]]
name = "sprite"
accepts = ["image/*"]
contract = "sprite_animation@1"
[parts.spec]
frame_size = "4x4"
states = [{ name = "idle", frames = 2 }, { name = "walk", frames = 3 }]
"#,
        r#"
id = "deck"
name = "Deck"
[[parts]]
name = "cards"
accepts = ["image/*"]
many = true
contract = "image@1"
spec = { width = 8, height = 8, pieces = [{ name = "cover" }, { name = "back" }, { name = "spine" }] }
"#,
    ]
    .iter()
    .map(|text| toml::from_str(text).unwrap())
    .collect();
    let (catalog, problems) = KindCatalog::with_project(kinds);
    assert!(problems.is_empty(), "{problems:?}");
    catalog
}

fn record(key: &str) -> ItemRecord {
    let key = ItemKey::parse(key).unwrap();
    ItemRecord::new(key.kind, key.id)
}

/// The knight, written in the project at `root`: its sheet, its index and
/// its key pose.
fn knight(root: &Path, catalog: &KindCatalog) -> ItemRecord {
    let spec = catalog.slot("hero", "sprite").unwrap().animation().unwrap();
    let frame = || RgbaImage::from_pixel(4, 4, Rgba([9, 9, 9, 255]));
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
    let mut knight = record("hero/knight");
    let layout = Layout::new("art", "{id}/{slot}.{ext}");
    let registry = MimeRegistry::builtin();
    let sprite = ("sprite", &spec);
    animation::write(root, &mut knight, sprite, &layout, &animation, &registry).unwrap();
    knight
}

/// What the check finds of `record`'s every slot in the project at `root`,
/// each file read anew.
fn found(
    catalog: &KindCatalog,
    record: &ItemRecord,
    root: &Path,
) -> Vec<(String, Vec<ContractError>)> {
    let kept = Kept::default();
    let hashed = BTreeMap::new();
    let files = Files {
        root,
        kept: &kept,
        hashed: &hashed,
    };
    let found = findings(catalog, record, &|_| true, &files::unlinked, &files);
    found
        .into_iter()
        .map(|finding| (finding.slot, finding.errors))
        .collect()
}

#[test]
fn a_sprite_is_held_to_its_states_by_the_sheet_its_index_names() {
    let root = tempfile::tempdir().unwrap();
    let catalog = catalog();
    let mut knight = knight(root.path(), &catalog);
    assert!(knight.parts.len() >= 3, "{knight:?}");
    assert_eq!(found(&catalog, &knight, root.path()), Vec::new());
    // The item now asks a state its index hasn't: the index is short of it
    // and the sheet of its row; the key pose beside them is the index's to
    // place, and isn't checked on its own.
    knight.fields.insert(
        "states".to_owned(),
        json!([{"name": "idle", "frames": 2}, {"name": "walk", "frames": 3},
               {"name": "jump", "frames": 2}]),
    );
    let lines = found(&catalog, &knight, root.path());
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert!(lines.iter().all(|(slot, _)| slot == "sprite"));
    assert!(lines[0].1[0].expected.contains("jump"), "{lines:?}");
    assert!(lines[1].1[0].actual.contains("12x8"), "{lines:?}");
}

#[test]
fn a_sprite_s_sheet_gone_or_no_picture_gives_its_index_no_size() {
    let root = tempfile::tempdir().unwrap();
    let catalog = catalog();
    let knight = knight(root.path(), &catalog);
    let sheet =
        crate::kind::animation::files::picture_part(Some(root.path()), &knight, "sprite", "image/")
            .unwrap();
    // One its index names but doesn't keep: the index is checked without
    // a size.
    let mut unkept = knight.clone();
    unkept.parts.remove(sheet);
    assert_eq!(found(&catalog, &unkept, root.path()), Vec::new());
    let sheet = root.path().join(knight.parts[sheet].path.as_str());
    std::fs::remove_file(&sheet).unwrap();
    // Gone, it isn't checked, and the index is checked without a size.
    assert_eq!(found(&catalog, &knight, root.path()), Vec::new());
    std::fs::write(&sheet, b"not a picture").unwrap();
    let lines = found(&catalog, &knight, root.path());
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(format!("{:?}", lines[0].1).contains("isn't a picture"));
}

/// A PNG `side` pixels square.
fn png(side: u32) -> Vec<u8> {
    let mut bytes = Vec::new();
    RgbaImage::new(side, side)
        .write_to(
            &mut std::io::Cursor::new(&mut bytes),
            ::image::ImageFormat::Png,
        )
        .unwrap();
    bytes
}

/// The deck `spring` with a picture in the project at `root` for each of
/// `files`, `side` pixels square, each a part of its cards.
fn spring_of(root: &Path, files: &[(&str, u32)]) -> ItemRecord {
    let mut spring = record("deck/spring");
    std::fs::create_dir_all(root.join("art")).unwrap();
    let registry = MimeRegistry::builtin();
    for (file, side) in files {
        let bytes = png(*side);
        std::fs::write(root.join(file), &bytes).unwrap();
        let path = ProjectPath::new(file).unwrap();
        let part = PartRef::detect("cards", path, bytes, &registry);
        spring.parts.push(part);
    }
    spring
}

/// The deck `spring` with an 8x8 picture in the project at `root` for each
/// of `files`, each a part of its cards.
fn spring(root: &Path, files: &[&str]) -> ItemRecord {
    let sized: Vec<(&str, u32)> = files.iter().map(|file| (*file, 8)).collect();
    spring_of(root, &sized)
}

#[test]
fn a_set_short_of_a_piece_is_a_finding_of_its_slot_said_once() {
    let root = tempfile::tempdir().unwrap();
    let catalog = catalog();
    let whole = ["art/spring-cover.png", "art/spring-back.png"];
    let two = spring(root.path(), &whole);
    let lines = found(&catalog, &two, root.path());
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].1[0].pointer.starts_with("/pieces"), "{lines:?}");
    // A spec the set can't be read by is said by each file, and not again
    // for the set.
    let mut odd = two.clone();
    odd.fields
        .insert("pieces".to_owned(), json!([{"name": "A b"}]));
    assert_eq!(found(&catalog, &odd, root.path()).len(), 2);
    // A file that can't be read isn't checked.
    std::fs::remove_file(root.path().join(whole[0])).unwrap();
    let lines = found(&catalog, &two, root.path());
    assert_eq!(lines.len(), 1, "{lines:?}");
}

/// What `record`'s files, each hashed as recorded, no longer meet in the
/// project at `root`, measured by `kept`.
fn unmet_of(catalog: &KindCatalog, record: &ItemRecord, root: &Path, kept: &Kept) -> Unmet {
    let hashed: BTreeMap<String, String> = record
        .parts
        .iter()
        .map(|part| (part.path.to_string(), part.blob.sha256.clone()))
        .collect();
    let files = Files {
        root,
        kept,
        hashed: &hashed,
    };
    unmet(catalog, record, &files::unlinked, &files)
}

#[test]
fn a_piece_with_no_picture_marks_none_of_the_pictures_there() {
    let root = tempfile::tempdir().unwrap();
    let catalog = catalog();
    let two = spring(
        root.path(),
        &["art/spring-cover.png", "art/spring-back.png"],
    );
    // Each picture is what was asked: none is out of date.
    assert_eq!(
        unmet_of(&catalog, &two, root.path(), &Kept::default()),
        Unmet::default()
    );
    // The gap review says which piece is missing, as it did.
    let lines = found(&catalog, &two, root.path());
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert_eq!(lines[0].1[0].pointer, "/pieces/2");
    assert_eq!(lines[0].1[0].expected, "a picture of the piece \"spine\"");
}

#[test]
fn a_picture_whose_piece_was_taken_off_the_list_alone_is_out_of_date() {
    let root = tempfile::tempdir().unwrap();
    let catalog = catalog();
    let files = [
        "art/spring-cover.png",
        "art/spring-back.png",
        "art/spring-spine.png",
    ];
    let mut three = spring(root.path(), &files);
    three.fields.insert(
        "pieces".to_owned(),
        json!([{"name": "cover"}, {"name": "back"}]),
    );
    let unmet = unmet_of(&catalog, &three, root.path(), &Kept::default());
    assert_eq!(
        unmet.files,
        BTreeSet::from(["art/spring-spine.png".to_owned()])
    );
    assert_eq!(unmet.slots["cards"].len(), 1, "{unmet:?}");
    assert!(
        unmet.slots["cards"][0].actual.contains("spine"),
        "{unmet:?}"
    );
}

#[test]
fn one_file_that_breaks_its_contract_marks_none_of_its_siblings() {
    let root = tempfile::tempdir().unwrap();
    let catalog = catalog();
    let mut two = spring_of(
        root.path(),
        &[("art/spring-cover.png", 8), ("art/spring-back.png", 4)],
    );
    two.fields.insert(
        "pieces".to_owned(),
        json!([{"name": "cover"}, {"name": "back"}]),
    );
    let unmet = unmet_of(&catalog, &two, root.path(), &Kept::default());
    assert_eq!(
        unmet.files,
        BTreeSet::from(["art/spring-back.png".to_owned()])
    );
    assert_eq!(unmet.slots["cards"].len(), 1, "{unmet:?}");
}

#[test]
fn a_file_that_could_not_be_measured_is_not_out_of_date_for_that() {
    let root = tempfile::tempdir().unwrap();
    let catalog = catalog();
    let mut two = spring(root.path(), &["art/spring-cover.png"]);
    two.fields
        .insert("pieces".to_owned(), json!([{"name": "cover"}]));
    two.fields.insert("width".to_owned(), json!(16));
    // The first measuring fails for the moment's reasons; the next works.
    let failed = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let once = std::sync::Arc::clone(&failed);
    let kept = Kept::default().measuring_with(move |bytes, mime| {
        match once.swap(true, std::sync::atomic::Ordering::SeqCst) {
            false => Err("its read ran past its time".to_owned()),
            true => crate::measure::facts(bytes, mime),
        }
    });
    // The first look measures it, and that fails.
    assert_eq!(
        unmet_of(&catalog, &two, root.path(), &kept),
        Unmet::default()
    );
    // The gap review still says it couldn't be read.
    let found = {
        let hashed = BTreeMap::new();
        let files = Files {
            root: root.path(),
            kept: &Kept::default().measuring_with(|_, _| Err("no".to_owned())),
            hashed: &hashed,
        };
        findings(&catalog, &two, &|_| true, &files::unlinked, &files)
    };
    assert!(found.iter().all(|finding| !finding.measured), "{found:?}");
    assert!(!found.is_empty());
    // The next look measures again, and holds it to the spec.
    let unmet = unmet_of(&catalog, &two, root.path(), &kept);
    assert_eq!(unmet.files.len(), 1, "{unmet:?}");
    assert!(failed.load(std::sync::atomic::Ordering::SeqCst));
}

#[test]
fn a_file_changed_under_the_read_is_left_as_read() {
    let root = tempfile::tempdir().unwrap();
    let catalog = catalog();
    let mut one = spring(root.path(), &["art/spring-cover.png"]);
    one.fields
        .insert("pieces".to_owned(), json!([{"name": "cover"}]));
    one.fields.insert("width".to_owned(), json!(16));
    // Rewritten after the look that hashed it as recorded.
    std::fs::write(root.path().join("art/spring-cover.png"), png(16)).unwrap();
    let kept = Kept::default();
    assert_eq!(
        unmet_of(&catalog, &one, root.path(), &kept),
        Unmet::default()
    );
    assert_eq!(kept.measures(), 0);
    let recorded = one.parts[0].blob.sha256.clone();
    assert_eq!(
        kept.facts(&recorded, "image/png", Box::new(|| None)),
        None,
        "nothing kept under the recorded hash"
    );
}
