use std::io::Cursor;

use image::{ImageFormat, Rgba, RgbaImage};

use super::*;

/// A `width` by `height` picture encoded as `format`.
fn encoded(width: u32, height: u32, format: ImageFormat) -> Vec<u8> {
    let picture = RgbaImage::from_pixel(width, height, Rgba([200, 40, 60, 255]));
    let mut bytes = Cursor::new(Vec::new());
    match format {
        ImageFormat::Jpeg => image::DynamicImage::ImageRgba8(picture)
            .to_rgb8()
            .write_to(&mut bytes, format),
        _ => picture.write_to(&mut bytes, format),
    }
    .expect("encodes");
    bytes.into_inner()
}

#[test]
fn png_and_jpeg_pictures_decode_to_their_pixels() {
    let PictureLoad::Ready(png) = decode("a.png", &encoded(3, 2, ImageFormat::Png)) else {
        panic!("decodes");
    };
    assert_eq!((png.width, png.height, png.rgba.len()), (3, 2, 24));
    assert_eq!(&png.rgba[..4], &[200, 40, 60, 255]);
    let PictureLoad::Ready(jpeg) = decode("b.JPG", &encoded(4, 4, ImageFormat::Jpeg)) else {
        panic!("decodes");
    };
    assert_eq!((jpeg.width, jpeg.height), (4, 4));
}

#[test]
fn gif_and_webp_pictures_decode_too() {
    let PictureLoad::Ready(gif) = decode("a.gif", &encoded(2, 3, ImageFormat::Gif)) else {
        panic!("decodes");
    };
    assert_eq!((gif.width, gif.height), (2, 3));
    let PictureLoad::Ready(webp) = decode("b.WEBP", &encoded(5, 1, ImageFormat::WebP)) else {
        panic!("decodes");
    };
    assert_eq!((webp.width, webp.height), (5, 1));
    assert_eq!(&webp.rgba[..4], &[200, 40, 60, 255]);
}

#[test]
fn a_large_picture_is_scaled_down_to_its_longest_side() {
    let PictureLoad::Ready(wide) = decode("w.png", &encoded(MAX_SIDE * 2, 8, ImageFormat::Png))
    else {
        panic!("decodes");
    };
    assert_eq!((wide.width, wide.height), (MAX_SIDE, 4));
}

#[test]
fn what_is_not_a_picture_here_says_why() {
    assert_eq!(
        decode("a.bmp", b"BM"),
        PictureLoad::Failed("PolyWright can't show .bmp pictures yet.".to_owned())
    );
    assert_eq!(
        decode("noext", b""),
        PictureLoad::Failed("PolyWright can't show . pictures yet.".to_owned())
    );
    assert!(matches!(
        decode("a.png", b"not a png"),
        PictureLoad::Failed(why) if why.starts_with("a.png couldn't be read as a picture: ")
    ));
}

#[test]
fn a_project_picture_is_loaded_missing_or_refused() {
    let temp = tempfile::tempdir().expect("temp");
    std::fs::create_dir_all(temp.path().join("art")).expect("dir");
    std::fs::write(
        temp.path().join("art/a.png"),
        encoded(2, 2, ImageFormat::Png),
    )
    .expect("write");
    assert!(matches!(
        load(temp.path(), "art/a.png", 1 << 20),
        PictureLoad::Ready(Picture { width: 2, .. })
    ));
    assert_eq!(
        load(temp.path(), "art/b.png", 1 << 20),
        PictureLoad::Missing
    );
    assert_eq!(
        load(temp.path(), "art/a.txt", 1 << 20),
        PictureLoad::Failed("art/a.txt isn't a picture PolyWright shows.".to_owned())
    );
    assert!(matches!(
        load(temp.path(), "art/a.png", 4),
        PictureLoad::Failed(why) if why.contains("more than")
    ));
}

#[test]
fn only_a_picture_inside_the_project_is_a_project_image() {
    assert!(is_project_image("art/a.PNG"));
    assert!(!is_project_image("art/a.txt"));
    assert!(!is_project_image("art/noext"));
    assert!(!is_project_image("../a.png"));
    assert!(!is_project_image("/a.png"));
}
