//! A change kept as the file it changes was.

use image::codecs::gif::GifEncoder;
use image::{Delay, Frame, RgbaImage};

use super::*;
use crate::outputs::file_edit::tests::as_format;
use crate::tests::media_edit::picture;

const BLUE: [u8; 4] = [0, 0, 255, 255];
const ORANGE: [u8; 4] = [255, 128, 0, 255];

fn mime(text: &str) -> MimeType {
    MimeType::parse(text).unwrap()
}

/// A GIF of `width` x `height` that moves: two frames.
fn moving(width: u32, height: u32) -> Vec<u8> {
    let mut out = Vec::new();
    let frames = [BLUE, ORANGE].map(|color| {
        let image = RgbaImage::from_pixel(width, height, image::Rgba(color));
        Frame::from_parts(image, 0, 0, Delay::from_numer_denom_ms(100, 1))
    });
    GifEncoder::new(&mut out).encode_frames(frames).unwrap();
    out
}

/// The size and first pixel of the picture `bytes`.
fn looked(bytes: &[u8]) -> ((u32, u32), [u8; 4]) {
    let picture = image::load_from_memory(bytes).unwrap();
    (picture.dimensions(), picture.to_rgba8().get_pixel(0, 0).0)
}

#[test]
fn what_is_no_picture_is_kept_only_in_the_file_s_own_format() {
    let wav = mime("audio/wav");
    assert_eq!(
        fit("a.wav", (b"new", &mime("audio/x-wav")), (b"old", &wav)),
        Ok((b"new".to_vec(), Vec::new()))
    );
    assert!(fit("a.wav", (b"new", &mime("audio/mpeg")), (b"old", &wav)).is_err());
}

#[test]
fn a_picture_no_decoder_reads_is_kept_only_in_the_file_s_own_format() {
    let bmp = mime("image/bmp");
    let before = picture(2, 2, BLUE);
    let odd = b"BM not really".to_vec();
    assert_eq!(
        fit("a.bmp", (&odd, &bmp), (&before, &bmp)),
        Ok((odd.clone(), Vec::new()))
    );
    assert_eq!(
        fit("a.png", (&odd, &bmp), (&before, &mime("image/png"))),
        Err(
            "Nothing landed: PolyWright couldn't read the image/bmp the model made, so a.png was \
             not changed."
                .to_owned()
        )
    );
}

#[test]
fn a_picture_that_moves_keeps_every_frame_or_lands_nothing() {
    let gif = mime("image/gif");
    let before = moving(4, 4);
    // Of the file's format and size: kept as made, nothing said.
    let same = moving(4, 4);
    assert_eq!(
        fit("a.gif", (&same, &gif), (&before, &gif)),
        Ok((same, Vec::new()))
    );
    // At another size: kept as made, every frame, and said.
    let bigger = moving(8, 8);
    let (bytes, notes) = fit("a.gif", (&bigger, &gif), (&before, &gif)).unwrap();
    assert_eq!(bytes, bigger);
    assert_eq!(
        notes,
        [
            "Its size changed from 4x4 to 8x8: it moves, and PolyWright keeps every frame, so it \
          was kept as made."
        ]
    );
    // Of another format: nothing lands.
    assert_eq!(
        fit(
            "a.png",
            (&bigger, &gif),
            (&picture(4, 4, BLUE), &mime("image/png"))
        ),
        Err(
            "Nothing landed: the model answered with a moving image/gif, which PolyWright can't \
             redraw as image/png without losing its frames, so a.png was not changed."
                .to_owned()
        )
    );
    // A still GIF, WebP or PNG is no moving picture.
    for format in [ImageFormat::Gif, ImageFormat::WebP, ImageFormat::Png] {
        assert!(
            !moves(&as_format(&picture(2, 2, BLUE), format)),
            "{format:?}"
        );
    }
    assert!(moves(&before));
    assert!(!moves(&as_format(&picture(2, 2, BLUE), ImageFormat::Jpeg)));
}

#[test]
fn a_still_picture_is_scaled_back_or_kept_at_its_new_shape_and_said() {
    let png = mime("image/png");
    let before = picture(4, 2, BLUE);
    // The same shape, twice the size: back at the file's size.
    let (bytes, notes) = fit("a.png", (&picture(8, 4, ORANGE), &png), (&before, &png)).unwrap();
    assert_eq!(looked(&bytes), ((4, 2), ORANGE));
    assert_eq!(notes, ["The model made it 8x4; it was scaled back to 4x2."]);
    // Another shape: kept as made, said.
    let square = picture(3, 3, ORANGE);
    let (bytes, notes) = fit("a.png", (&square, &png), (&before, &png)).unwrap();
    assert_eq!(bytes, square);
    assert_eq!(
        notes,
        [
            "Its size changed from 4x2 to 3x3: the model made it another shape, so it was kept as \
          made."
        ]
    );
    // A file whose own bytes don't read keeps the size made.
    let (bytes, notes) = fit("a.png", (&square, &png), (b"junk", &png)).unwrap();
    assert_eq!((bytes, notes), (square, Vec::new()));
    assert!(same_shape((400, 200), (402, 200)));
    assert!(!same_shape((400, 200), (200, 200)));
}

#[test]
fn a_picture_in_another_format_is_redrawn_in_the_file_s_well() {
    let made = picture(4, 2, ORANGE);
    let png = mime("image/png");
    let before = picture(4, 2, BLUE);
    for (to, format) in [
        ("image/jpeg", ImageFormat::Jpeg),
        ("image/jpg", ImageFormat::Jpeg),
        ("image/gif", ImageFormat::Gif),
        ("image/webp", ImageFormat::WebP),
    ] {
        let to = mime(to);
        let (bytes, notes) = fit("a", (&made, &png), (&before, &to)).unwrap();
        assert_eq!(image::guess_format(&bytes).unwrap(), format, "{to}");
        assert_eq!(
            notes,
            [format!(
                "The model made it image/png; it was redrawn as {to}."
            )]
        );
    }
    // JPEG at a quality that keeps the picture: within a step of orange.
    let jpeg = fit("a", (&made, &png), (&before, &mime("image/jpeg")))
        .unwrap()
        .0;
    let pixel = looked(&jpeg).1;
    assert!(
        pixel
            .iter()
            .zip(ORANGE)
            .all(|(got, want)| got.abs_diff(want) <= 4),
        "{pixel:?}"
    );
    // In another format and shape: redrawn, at the size made, both said.
    let webp = mime("image/webp");
    let (bytes, notes) = fit(
        "a.png",
        (&as_format(&picture(3, 3, ORANGE), ImageFormat::WebP), &webp),
        (&before, &png),
    )
    .unwrap();
    assert_eq!(looked(&bytes).0, (3, 3));
    assert_eq!(notes.len(), 2);
    // And of another shape and format, scaled back: both said.
    let (_, notes) = fit(
        "a.png",
        (&as_format(&picture(8, 4, ORANGE), ImageFormat::WebP), &webp),
        (&before, &png),
    )
    .unwrap();
    assert_eq!(
        notes,
        [
            "The model made it image/webp; it was redrawn as image/png.",
            "The model made it 8x4; it was scaled back to 4x2."
        ]
    );
}

#[test]
fn a_picture_of_the_file_s_format_is_never_lost_to_what_polywright_can_t_write() {
    let bmp = mime("image/bmp");
    let png = mime("image/png");
    let before = picture(2, 2, BLUE);
    // Read, but not written again by this build: kept as made, said.
    let made = picture(4, 4, ORANGE);
    let (bytes, notes) = fit("a.bmp", (&made, &bmp), (&before, &bmp)).unwrap();
    assert_eq!(bytes, made);
    assert_eq!(notes.len(), 1);
    assert!(
        notes[0]
            .starts_with("Its size changed from 2x2 to 4x4: PolyWright couldn't scale it back ("),
        "{notes:?}"
    );
    // Of another format, it can't be redrawn: nothing lands.
    let refused = fit("a.bmp", (&made, &png), (&before, &bmp)).unwrap_err();
    assert!(refused.starts_with("Nothing landed: PolyWright can't write image/bmp pictures ("));
    assert_eq!(
        fit("a.x", (&made, &png), (&before, &mime("image/x-none"))),
        Err(
            "Nothing landed: PolyWright can't write image/x-none pictures (no encoder for the \
             type), so a.x was not changed."
                .to_owned()
        )
    );
}

#[test]
fn a_file_that_moves_never_lands_as_a_still() {
    use crate::media_edit::frames::tests::{moving_gif, moving_png, moving_webp};
    let still = |format: ImageFormat| as_format(&picture(4, 4, ORANGE), format);
    for (before, format, to) in [
        (moving_gif(4, 4), ImageFormat::Gif, "image/gif"),
        (moving_png(4, 4), ImageFormat::Png, "image/png"),
        (moving_webp(4, 4), ImageFormat::WebP, "image/webp"),
    ] {
        let to = mime(to);
        assert_eq!(
            fit("a", (&still(format), &to), (&before, &to)),
            Err(
                "Nothing landed: a is an animated picture, and the model answered with one still \
                 frame; landing it would lose its animation, so a was not changed."
                    .to_owned()
            ),
            "{to}"
        );
    }
    // A still file answered with a still is as before.
    let png = mime("image/png");
    let still_file = picture(4, 4, BLUE);
    assert!(fit("a", (&still(ImageFormat::Png), &png), (&still_file, &png)).is_ok());
}

#[test]
fn a_small_picture_is_handed_over_enlarged_in_its_own_format() {
    let png = mime("image/png");
    let small = picture(48, 16, BLUE);
    let (by, copy) = enlarged(&small, &png).unwrap();
    assert_eq!(by, 21);
    assert_eq!(dimensions(&copy), Some((48 * 21, 16 * 21)));
    assert_eq!(looked(&copy).1, BLUE);
    // A JPEG stays a JPEG.
    let jpeg = mime("image/jpeg");
    let small = as_format(&small, ImageFormat::Jpeg);
    let (_, copy) = enlarged(&small, &jpeg).unwrap();
    assert_eq!(image::guess_format(&copy).unwrap(), ImageFormat::Jpeg);
}

#[test]
fn a_picture_at_a_model_s_size_or_none_that_can_be_read_or_written_goes_as_it_is() {
    let png = mime("image/png");
    assert_eq!(enlarged(&picture(600, 600, BLUE), &png), None);
    assert_eq!(enlarged(b"not a picture", &png), None);
    // A small picture that moves is never handed over as one still frame.
    assert_eq!(enlarged(&moving(8, 8), &mime("image/gif")), None);
    // A header that reads, its picture data broken.
    let mut cut = picture(8, 8, BLUE);
    let end = cut.len() - 12;
    cut[41..end].fill(0xff);
    assert_eq!(dimensions(&cut), Some((8, 8)));
    assert_eq!(enlarged(&cut, &png), None);
    // A type PolyWright has no encoder for.
    assert_eq!(
        enlarged(&picture(8, 8, BLUE), &mime("image/x-unknown")),
        None
    );
}
