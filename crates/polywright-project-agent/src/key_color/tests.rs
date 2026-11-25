//! The key color a subject is drawn on.

use image::Rgba;
use leviath_core::mime::MimeRegistry;
use panel_spec::path::ProjectPath;
use polywright_core::item::PartRef;

use super::*;
use crate::tests::kinds::item;

/// The live run of 2026-11-19's Moss Slime run row.
const SLIME: &[u8] = include_bytes!("../outputs/cutout/fixtures/moss-slime-run.png");

/// The same run's Fiona run row: a red cape over a blue tunic.
const FIONA: &[u8] = include_bytes!("../outputs/cutout/fixtures/fiona-run.png");

fn picture(bytes: &[u8]) -> RgbaImage {
    image::load_from_memory(bytes).unwrap().to_rgba8()
}

fn flat(color: [u8; 4]) -> RgbaImage {
    RgbaImage::from_pixel(4, 4, Rgba(color))
}

#[test]
fn the_key_is_the_one_farthest_from_the_subject_s_pictures() {
    // Nothing known: magenta.
    assert_eq!(choose(&[], "").said(), "magenta (#FF00FF)");
    // A green slime is drawn on magenta; a purple one on green; a pink
    // one beside a green one on blue.
    assert_eq!(choose(&[picture(SLIME)], "").said(), "magenta (#FF00FF)");
    let purple = flat([150, 60, 200, 255]);
    assert_eq!(
        choose(std::slice::from_ref(&purple), "").said(),
        "green (#00FF00)"
    );
    let (pink, green) = (flat([230, 60, 200, 255]), flat([60, 200, 60, 255]));
    assert_eq!(choose(&[pink, green], "").said(), "blue (#0000FF)");
    // Fiona's blue tunic rules blue out, and her red cape is no magenta.
    assert_eq!(choose(&[picture(FIONA)], "").said(), "magenta (#FF00FF)");
    // What is see-through is no color of the subject.
    let ghost = flat([255, 0, 255, 0]);
    assert_eq!(choose(&[ghost], "").said(), "magenta (#FF00FF)");
}

#[test]
fn with_no_picture_to_tell_the_words_asked_for_do() {
    assert_eq!(choose(&[], "A pink pig").said(), "green (#00FF00)");
    assert_eq!(
        choose(&[], "A purple wizard on mossy stones").said(),
        "blue (#0000FF)"
    );
    // Named twice counts twice: the key named least.
    assert_eq!(
        choose(&[], "A violet, purple and pink bird over green water").said(),
        "green (#00FF00)"
    );
    // A word that only begins like a color's is not it.
    assert_eq!(
        choose(&[], "A pinkerton skyscraper").said(),
        "magenta (#FF00FF)"
    );
    // A picture says more than words do.
    let purple = flat([150, 60, 200, 255]);
    assert_eq!(choose(&[purple], "green").said(), "green (#00FF00)");
}

#[test]
fn an_item_s_pictures_are_those_of_its_parts_that_can_be_read() {
    let root = tempfile::tempdir().unwrap();
    let registry = MimeRegistry::builtin();
    let mut slime = item("hero/slime");
    let mut part = |slot: &str, path: &str, bytes: &[u8]| {
        std::fs::write(root.path().join(path), bytes).unwrap();
        let at = ProjectPath::new(path).unwrap();
        let part = PartRef::detect(slot, at, bytes.to_vec(), &registry);
        slime.parts.push(part);
    };
    part("reference", "slime.png", SLIME);
    part("notes", "slime.md", b"A moss slime.");
    part("sprite", "gone.png", FIONA);
    std::fs::remove_file(root.path().join("gone.png")).unwrap();
    let pictures = pictures_of(root.path(), &slime);
    assert_eq!(pictures.len(), 1);
    assert_eq!(pictures[0].dimensions(), (192, 32));
    // A file that is no picture, whatever its record says, tells nothing.
    std::fs::write(root.path().join("slime.png"), b"not a picture").unwrap();
    assert!(pictures_of(root.path(), &slime).is_empty());
}

#[test]
fn a_task_s_key_is_chosen_from_its_item_s_pictures_fields_and_words() {
    let root = tempfile::tempdir().unwrap();
    // No item: the task's words alone.
    assert_eq!(for_item(root.path(), None, "A pink pig"), "green (#00FF00)");
    // An item's fields count as its words do.
    let mut imp = item("hero/imp");
    imp.fields.insert("look".to_owned(), "a violet imp".into());
    assert_eq!(
        for_item(root.path(), Some(&imp), "Animate it"),
        "green (#00FF00)"
    );
    // And its pictures over both: the slime's green rules green out, and
    // of the two keys left its words name magenta's.
    std::fs::write(root.path().join("slime.png"), SLIME).unwrap();
    let at = ProjectPath::new("slime.png").unwrap();
    let registry = MimeRegistry::builtin();
    imp.parts
        .push(PartRef::detect("reference", at, SLIME.to_vec(), &registry));
    assert_eq!(
        for_item(root.path(), Some(&imp), "Animate it"),
        "blue (#0000FF)"
    );
}
