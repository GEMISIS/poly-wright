//! A picture as a run is shown it: small enough for one answer.
//!
//! Leviath reads an MCP server's answer a line at a time and refuses a
//! line over 1 MiB. A picture goes in its answer as base64, a third
//! larger than its file, so a 1280x720 PNG of a painted scene (about
//! 1.6 MB) never arrived: live, a filmmaker's every read of its
//! storyboard pictures failed with "line exceeded 1 MiB", and its run
//! ended with no clip. So a picture too large to send is shown scaled
//! down, and the answer says so.

use image::imageops::FilterType;

/// The most bytes of PNG an answer carries: base64 makes them a third
/// more, which with the rest of the answer stays well inside 1 MiB.
pub(super) const MOST: usize = 600 * 1024;

/// `png` as an answer can carry it, with the size it is shown at when it
/// was scaled down to fit `most` bytes. Each pass halves its area until it
/// fits; one that can't be read as a picture is left as it is.
pub(super) fn fitting(png: Vec<u8>, most: usize) -> (Vec<u8>, Option<(u32, u32)>) {
    if png.len() <= most {
        return (png, None);
    }
    let Ok(picture) = image::load_from_memory(&png) else {
        return (png, None);
    };
    let (mut width, mut height) = (picture.width(), picture.height());
    loop {
        // Half the area: each side by about 0.7.
        width = (width * 7 / 10).max(1);
        height = (height * 7 / 10).max(1);
        let small = picture.resize_exact(width, height, FilterType::Triangle);
        let mut out = std::io::Cursor::new(Vec::new());
        small
            .write_to(&mut out, image::ImageFormat::Png)
            .expect("a PNG is written to memory");
        let bytes = out.into_inner();
        if bytes.len() <= most || (width == 1 && height == 1) {
            return (bytes, Some((width, height)));
        }
    }
}

/// What an answer says of a picture shown at the size `shown`; nothing
/// for one that went as it is.
pub(super) fn said(shown: Option<(u32, u32)>) -> String {
    match shown {
        Some((width, height)) => format!(", shown here at {width}x{height} to fit this answer"),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests;
