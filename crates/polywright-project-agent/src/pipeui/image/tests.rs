use std::io::Cursor;
use std::sync::Arc;

use image::{ImageFormat, Rgba, RgbaImage};
use pipeui_core::mime::Mime;
use pipeui_core::payload::Payload;
use polywright_testkit::TempProject;

use super::*;

fn png() -> Vec<u8> {
    let picture = RgbaImage::from_pixel(3, 2, Rgba([1, 2, 3, 255]));
    let mut bytes = Cursor::new(Vec::new());
    picture.write_to(&mut bytes, ImageFormat::Png).unwrap();
    bytes.into_inner()
}

#[test]
fn an_image_decodes_from_a_file_or_from_bytes() {
    let temp = TempProject::named("t");
    std::fs::write(temp.path().join("a.png"), png()).unwrap();
    let file = decode(temp.path(), &ImageSource::File("a.png".to_owned())).unwrap();
    assert_eq!((file.width, file.height, file.rgba.len()), (3, 2, 24));
    let payload = Payload::new(Mime::parse("image/png").unwrap(), Arc::from(png()));
    let bytes = decode(temp.path(), &ImageSource::Bytes(payload)).unwrap();
    assert_eq!(bytes, file);
}

#[test]
fn a_missing_or_broken_image_says_why() {
    let temp = TempProject::named("t");
    let missing = decode(temp.path(), &ImageSource::File("none.png".to_owned()));
    assert_eq!(missing.unwrap_err(), "There is no such picture.");
    let payload = Payload::new(Mime::parse("image/png").unwrap(), Arc::from(&b"nope"[..]));
    assert!(decode(temp.path(), &ImageSource::Bytes(payload)).is_err());
}
