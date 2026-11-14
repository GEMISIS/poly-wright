//! The media editor's change, kept as the file it changes was: its format,
//! its size, and its frames. And the way in: the copy of a small picture
//! its model is handed, enlarged to about a model's size ([`enlarged`]).

use std::io::Cursor;

use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{DynamicImage, GenericImageView as _, ImageFormat};
use leviath_core::mime::MimeType;
use polywright_core::capability::formats::{known_as, same_format};
use polywright_core::kind::enlarge;

use crate::media_edit::frames::moves;

/// How far, as a share of one, a picture's proportions may move and still
/// be the same shape, scaled back to its file's size.
const SAME_SHAPE: f64 = 0.01;

/// The quality a picture redrawn as JPEG is written at: high enough that a
/// redraw does not show.
const JPEG_QUALITY: u8 = 92;

/// `made`, the bytes of the type `kind` a model made of the file `path`,
/// kept as the file was (`before`, of the type `to`): the bytes to write,
/// and what was done to them, a sentence each; or why nothing lands.
///
/// - A sound, a video or anything else that is no picture is kept when
///   it is the file's format, however that is spelled, and refused when
///   it is not: PolyWright converts none of them.
/// - A picture that moves is never cut to one frame: of the file's format
///   it is kept as made, its size said when that changed; of another it
///   is refused. A file that moves answered with a still is refused.
/// - A still picture of another format is redrawn in the file's; one of
///   the same shape is scaled back to the file's pixel size; one of
///   another shape keeps its own, said. A picture of the file's format
///   is never refused for what PolyWright can't do to it: when it can't
///   be scaled back or written, it is kept as made, said.
pub(crate) fn fit(
    path: &str,
    (made, kind): (&[u8], &MimeType),
    (before, to): (&[u8], &MimeType),
) -> Result<(Vec<u8>, Vec<String>), String> {
    let same = same_format(kind.as_str(), to.as_str());
    if to.kind() != "image" {
        return match same {
            true => Ok((made.to_vec(), Vec::new())),
            false => Err(format!(
                "Nothing landed: the model answered with {kind}, and {path} is {to}; PolyWright \
                 can't turn one into the other, so {path} was not changed."
            )),
        };
    }
    // A picture that moves never lands as a still.
    if moves(before) && !moves(made) {
        return Err(format!(
            "Nothing landed: {path} is an animated picture, and the model answered with one \
             still frame; landing it would lose its animation, so {path} was not changed."
        ));
    }
    let Ok(picture) = image::load_from_memory(made) else {
        return match same {
            true => Ok((made.to_vec(), Vec::new())),
            false => Err(format!(
                "Nothing landed: PolyWright couldn't read the {kind} the model made, so {path} \
                 was not changed."
            )),
        };
    };
    let now = picture.dimensions();
    let was = dimensions(before).filter(|was| *was != now);
    let changed = |was: (u32, u32), why: &str| {
        format!(
            "Its size changed from {}x{} to {}x{}: {why}, so it was kept as made.",
            was.0, was.1, now.0, now.1
        )
    };
    if moves(made) {
        return match same {
            true => Ok((
                made.to_vec(),
                was.map(|was| changed(was, "it moves, and PolyWright keeps every frame"))
                    .into_iter()
                    .collect(),
            )),
            false => Err(format!(
                "Nothing landed: the model answered with a moving {kind}, which PolyWright can't \
                 redraw as {to} without losing its frames, so {path} was not changed."
            )),
        };
    }
    let mut notes = Vec::new();
    let (picture, scaled) = match was {
        Some(was) if same_shape(was, now) => {
            let note = format!(
                "The model made it {}x{}; it was scaled back to {}x{}.",
                now.0, now.1, was.0, was.1
            );
            let scaled = picture.resize_exact(was.0, was.1, FilterType::Lanczos3);
            (scaled, Some((was, note)))
        }
        Some(was) => {
            notes.push(changed(was, "the model made it another shape"));
            (picture, None)
        }
        None => (picture, None),
    };
    match (same, scaled) {
        (true, None) => Ok((made.to_vec(), notes)),
        // Of the file's own format, scaled back; kept as made when it
        // can't be written again, rather than lost.
        (true, Some((was, note))) => match encode(&picture, to) {
            Ok(bytes) => Ok((bytes, vec![note])),
            Err(why) => {
                let why = format!("PolyWright couldn't scale it back ({why})");
                Ok((made.to_vec(), vec![changed(was, &why)]))
            }
        },
        (false, scaled) => {
            let bytes = encode(&picture, to).map_err(|why| {
                format!(
                    "Nothing landed: PolyWright can't write {to} pictures ({why}), so {path} \
                     was not changed."
                )
            })?;
            notes.insert(
                0,
                format!("The model made it {kind}; it was redrawn as {to}."),
            );
            notes.extend(scaled.map(|(_, note)| note));
            Ok((bytes, notes))
        }
    }
}

/// The copy of the picture `bytes`, a file of the type `to`, a model is
/// handed to change: enlarged by a whole factor, nearest neighbour, so
/// each of its pixels is a square ([`enlarge::factor`]), written in the
/// file's own format, with that factor. `None` when it is handed over as
/// it is: about a model's size already, a picture that moves (never handed
/// over as one still frame), or one PolyWright can't read or write as `to`.
/// The file itself is never changed.
pub(crate) fn enlarged(bytes: &[u8], to: &MimeType) -> Option<(u32, Vec<u8>)> {
    let by = enlarge::factor(dimensions(bytes));
    if by == 1 || moves(bytes) {
        return None;
    }
    let picture = image::load_from_memory(bytes).ok()?;
    let copy = enlarge::enlarged(&picture.to_rgba8(), by);
    let copy = encode(&DynamicImage::ImageRgba8(copy), to).ok()?;
    Some((by, copy))
}

/// The pixel size of the picture `bytes`, read from its header; `None`
/// when no decoder reads it.
pub(super) fn dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    let reader = image::ImageReader::new(Cursor::new(bytes));
    let guessed = reader.with_guessed_format().ok();
    guessed.and_then(|reader| reader.into_dimensions().ok())
}

/// Whether pictures of the sizes `was` and `now` have the same proportions,
/// to within [`SAME_SHAPE`].
pub(super) fn same_shape(was: (u32, u32), now: (u32, u32)) -> bool {
    let ratio = |(width, height): (u32, u32)| f64::from(width) / f64::from(height.max(1));
    ((ratio(now) - ratio(was)) / ratio(was)).abs() <= SAME_SHAPE
}

/// `picture` encoded as `to`, or why it can't be: JPEG at
/// [`JPEG_QUALITY`]; GIF and WebP from 8-bit RGBA, all their encoders take
/// (WebP is written lossless, all this build can write); anything else as
/// its encoder writes it.
fn encode(picture: &DynamicImage, to: &MimeType) -> Result<Vec<u8>, String> {
    let format = ImageFormat::from_mime_type(known_as(to.as_str()))
        .ok_or_else(|| "no encoder for the type".to_owned())?;
    let mut out = Cursor::new(Vec::new());
    let written = match format {
        ImageFormat::Jpeg => {
            JpegEncoder::new_with_quality(&mut out, JPEG_QUALITY).encode_image(&picture.to_rgb8())
        }
        ImageFormat::Gif | ImageFormat::WebP => {
            DynamicImage::ImageRgba8(picture.to_rgba8()).write_to(&mut out, format)
        }
        _ => picture.write_to(&mut out, format),
    };
    written.map_err(|error| error.to_string())?;
    Ok(out.into_inner())
}

#[cfg(test)]
mod tests;
