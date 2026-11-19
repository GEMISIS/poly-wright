//! A picture a run handed back, redrawn in a format its slot keeps, or
//! made to fit its slot's picture rules ([`super::cutout`]).

use leviath_core::mime::MimeType;
use polywright_core::kind::ImageSpec;
use polywright_core::kind::pieces::PieceShape;

use super::{STILL_FORMATS, cutout};

/// `bytes`, a picture, redrawn as `to` (one of [`STILL_FORMATS`]).
pub(crate) fn redraw(bytes: &[u8], to: &MimeType) -> Result<Vec<u8>, String> {
    draw(load(bytes, to)?, to)
}

/// `bytes` as a picture; `to` is what it was to become.
fn load(bytes: &[u8], to: &MimeType) -> Result<image::DynamicImage, String> {
    image::load_from_memory(bytes).map_err(failed(to))
}

/// What a picture that can't be made `to` says.
fn failed(to: &MimeType) -> impl Fn(image::ImageError) -> String + '_ {
    move |error| format!("PolyWright couldn't make it {to}: {error}")
}

/// `picture` encoded as `to` (one of [`STILL_FORMATS`]).
pub(super) fn draw(picture: image::DynamicImage, to: &MimeType) -> Result<Vec<u8>, String> {
    let (picture, format) = match to.as_str() {
        "image/jpeg" => (
            image::DynamicImage::ImageRgb8(picture.to_rgb8()),
            image::ImageFormat::Jpeg,
        ),
        _ => (picture, image::ImageFormat::Png),
    };
    let mut out = std::io::Cursor::new(Vec::new());
    picture
        .write_to(&mut out, format)
        .map(|()| out.into_inner())
        .map_err(failed(to))
}

/// The format a picture made to fit its rules is kept in: `mime` when it
/// is one of [`STILL_FORMATS`], else PNG, which keeps a cut-out's
/// transparency.
pub(super) fn still(mime: &MimeType) -> MimeType {
    match STILL_FORMATS.contains(&mime.as_str()) {
        true => mime.clone(),
        false => MimeType::parse(STILL_FORMATS[0]).expect("PNG is a mime type"),
    }
}

/// `bytes`, a picture, made to fit `spec` and kept as `to` (PNG or JPEG).
pub(super) fn made_to_fit(
    bytes: &[u8],
    spec: &ImageSpec,
    to: &MimeType,
) -> Result<Vec<u8>, String> {
    let fitted = cutout::fit(&load(bytes, to)?, spec)
        .map_err(|problem| format!("PolyWright couldn't make it fit its slot: {problem}"))?;
    // A picture whose part keeps no transparency is kept without the
    // channel: a run that measured one on a scene took it for a fault.
    let fitted = match spec.alpha {
        true => fitted,
        false => image::DynamicImage::ImageRgb8(fitted.to_rgb8()),
    };
    draw(fitted, to)
}

/// `bytes`, a piece of a part that keeps several still pictures, made to
/// fit `spec` as what it is (`shape`, the word its plan wrote for it) and
/// kept as `to`: see-through only as a PNG ([`cutout::fit_piece`]).
pub(super) fn piece_to_fit(
    bytes: &[u8],
    spec: &ImageSpec,
    (shape, to): (Option<PieceShape>, &MimeType),
) -> Result<Vec<u8>, String> {
    draw(piece_fitted(bytes, spec, (shape, to))?, to)
}

/// `bytes`, a piece, made to fit `spec` as what it is (`shape`) for a file
/// of the type `to`: see-through only as a PNG ([`cutout::fit_piece`]).
pub(super) fn piece_fitted(
    bytes: &[u8],
    spec: &ImageSpec,
    (shape, to): (Option<PieceShape>, &MimeType),
) -> Result<image::DynamicImage, String> {
    let clear = to.as_str() == STILL_FORMATS[0];
    cutout::fit_piece(&load(bytes, to)?, spec, (shape, clear))
        .map_err(|problem| format!("PolyWright couldn't make it fit its slot: {problem}"))
}
