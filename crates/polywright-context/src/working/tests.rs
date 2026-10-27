use panel_spec::slice::{Actor, LayerKind};
use serde_json::json;

use super::*;

/// A `width` by `height` PNG of one `color`.
pub(crate) fn png(width: u32, height: u32, color: [u8; 4]) -> Vec<u8> {
    let picture = Raster {
        width,
        height,
        pixels: vec![color; width as usize * height as usize],
    };
    encode(&picture, b"")
}

fn key() -> ItemKey {
    ItemKey::parse("character/mira").unwrap()
}

#[test]
fn a_copy_reads_as_a_view_sees_it() {
    let mut copy = WorkingCopy::over("abc");
    copy.layers.push(LayerInfo {
        id: "l".into(),
        kind: LayerKind::Image,
        actor: Actor::User,
        visible: true,
        payload: json!({"blob": "f00"}),
    });
    let info = copy.info();
    assert_eq!(info.base_sha256.as_deref(), Some("abc"));
    assert_eq!(copy.position("l"), Some(0));
    assert_eq!(copy.position("x"), None);
    assert_eq!(picture_sha256(&copy.layers[0]), Some("f00"));
}

#[test]
fn pictures_encode_as_the_file_was() {
    let red = Raster {
        width: 1,
        height: 1,
        pixels: vec![[255, 0, 0, 255]],
    };
    let as_png = encode(&red, &png(1, 1, [0; 4]));
    assert_eq!(
        image::guess_format(&as_png).unwrap(),
        image::ImageFormat::Png
    );
    assert_eq!(decode(&as_png).unwrap(), red);
    let jpeg = {
        let mut out = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgb8(image::RgbImage::new(1, 1))
            .write_to(&mut out, image::ImageFormat::Jpeg)
            .unwrap();
        out.into_inner()
    };
    let as_jpeg = encode(&red, &jpeg);
    assert_eq!(
        image::guess_format(&as_jpeg).unwrap(),
        image::ImageFormat::Jpeg
    );
    // A format the store does not write becomes PNG.
    let as_bmp = encode(&red, b"BM\0\0\0\0\0\0\0\0\0\0\0\0");
    assert_eq!(
        image::guess_format(&as_bmp).unwrap(),
        image::ImageFormat::Png
    );
    assert!(decode(b"nope").is_err());
}

#[test]
fn copies_keep_on_disk_in_their_slot() {
    let temp = tempfile::tempdir().unwrap();
    let root = Some(temp.path());
    assert_eq!(load(root, &key(), "sheet").unwrap(), None);
    let copy = WorkingCopy::over("abc");
    save(root, &key(), "sheet", Some(&copy)).unwrap();
    let path = copy_path(temp.path(), &key(), "sheet").unwrap();
    assert!(path.ends_with(".polywright/local/working/character/mira/sheet/copy.yaml"));
    assert_eq!(load(root, &key(), "sheet").unwrap(), Some(copy));
    save(root, &key(), "sheet", None).unwrap();
    assert!(!path.parent().unwrap().exists());
    // Removing what is not there is not an error.
    save(root, &key(), "sheet", None).unwrap();
    assert!(copy_path(temp.path(), &key(), "../x").is_err());
}

#[test]
fn copies_that_cannot_be_read_or_written_are_errors() {
    let temp = tempfile::tempdir().unwrap();
    let root = Some(temp.path());
    let path = copy_path(temp.path(), &key(), "sheet").unwrap();
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, "layers: 3").unwrap();
    assert!(load(root, &key(), "sheet").is_err());
    std::fs::remove_file(&path).unwrap();
    std::fs::create_dir(&path).unwrap();
    assert!(load(root, &key(), "sheet").is_err());
    assert!(save(root, &key(), "sheet", None).is_err());
    assert!(save(root, &key(), "sheet", Some(&WorkingCopy::default())).is_err());
    assert!(load(root, &key(), "a/b").is_err());
    assert!(save(root, &key(), "a/b", None).is_err());
    // The marker folder is a file: local state can't be kept.
    let other = tempfile::tempdir().unwrap();
    std::fs::write(other.path().join(crate::MARKER_DIR), "").unwrap();
    assert!(
        save(
            Some(other.path()),
            &key(),
            "sheet",
            Some(&WorkingCopy::default())
        )
        .is_err()
    );
}

#[test]
fn a_store_not_on_disk_keeps_no_copies_or_files() {
    let file = ProjectPath::new("a.png").unwrap();
    assert_eq!(load(None, &key(), "sheet").unwrap(), None);
    assert!(save(None, &key(), "sheet", None).is_err());
    assert_eq!(read_file(None, &file).unwrap(), None);
    assert!(write_file(None, &file, b"x").is_err());
}

#[test]
fn files_read_and_write_whole() {
    let temp = tempfile::tempdir().unwrap();
    let root = Some(temp.path());
    let file = ProjectPath::new("art/a.png").unwrap();
    assert_eq!(read_file(root, &file).unwrap(), None);
    write_file(root, &file, b"one").unwrap();
    assert_eq!(read_file(root, &file).unwrap().unwrap(), b"one");
    std::fs::create_dir_all(temp.path().join("d")).unwrap();
    let dir = ProjectPath::new("d").unwrap();
    assert!(read_file(root, &dir).is_err());
    assert!(write_file(root, &dir, b"x").is_err());
}
