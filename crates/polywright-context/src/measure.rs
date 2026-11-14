//! What a file *is*, measured: the one place a part's bytes are read for
//! the facts its contract is checked against
//! ([`panel_spec::contract::check`]).
//!
//! A picture's size and whether it has an alpha channel come from decoding
//! its header (the `image` crate); a sound's length, channels and rate from
//! decoding it packet by packet ([`sound`], Symphonia); a video's size and
//! length from the operating system's decoders ([`media_frames::probe`]);
//! JSON is parsed. Anything else is only its mime type. Nothing here reads
//! a spec: the facts say what the file is, and the check says what it
//! should be. A reader that asks again and again ([`kept`]) keeps what it
//! measured by the file's content, so the same file is measured once.

use std::io::Cursor;
use std::path::Path;

use panel_spec::contract::FileFacts;
use symphonia::core::formats::probe::Hint;

pub mod kept;
pub mod sound;

/// The family of `mime` (`image` of `image/png`).
fn family(mime: &str) -> &str {
    mime.split_once('/').map_or(mime, |(family, _)| family)
}

/// What the file `bytes`, of the type `mime`, is; `Err` with why when it
/// can't be read as a file of that type.
pub fn facts(bytes: &[u8], mime: &str) -> Result<FileFacts, String> {
    match family(mime) {
        "image" => picture(bytes),
        "audio" => sound(Box::new(Cursor::new(bytes.to_vec())), mime),
        "video" => video(bytes, mime, &std::env::temp_dir()),
        "application" if mime == "application/json" => serde_json::from_slice(bytes)
            .map(FileFacts::Json)
            .map_err(|error| format!("it isn't JSON ({error})")),
        _ => Ok(FileFacts::Other {
            mime: mime.to_owned(),
        }),
    }
}

/// What the video `bytes`, of the type `mime`, is. The system's decoders
/// read a file, and know its container by its extension, so the bytes are
/// spilled to one in `dir` named for the type for as long as the probe
/// takes.
fn video(bytes: &[u8], mime: &str, dir: &Path) -> Result<FileFacts, String> {
    let extension = match mime.split_once('/') {
        Some((_, "quicktime")) => "mov",
        Some((_, sub)) => sub.strip_prefix("x-").unwrap_or(sub),
        None => mime,
    };
    let spill = || {
        let mut spilled = tempfile::Builder::new()
            .suffix(&format!(".{extension}"))
            .tempfile_in(dir)?;
        std::io::Write::write_all(&mut spilled, bytes).map(|()| spilled)
    };
    let spilled =
        spill().map_err(|error| format!("couldn't keep the video to measure it: {error}"))?;
    clip(spilled.path())
}

/// What the file at `path`, of the type `mime`, is ([`facts`]); a sound
/// is streamed and a video probed in place, never read whole.
pub fn facts_of(path: &Path, mime: &str) -> Result<FileFacts, String> {
    let open = || std::fs::File::open(path).map_err(|error| format!("{}: {error}", path.display()));
    match family(mime) {
        "audio" => sound(Box::new(open()?), mime),
        "video" => clip(path),
        _ => {
            let bytes =
                std::fs::read(path).map_err(|error| format!("{}: {error}", path.display()))?;
            facts(&bytes, mime)
        }
    }
}

/// The picture `bytes` is: its size and whether it has an alpha channel,
/// from its header alone.
fn picture(bytes: &[u8]) -> Result<FileFacts, String> {
    let not_a_picture = |error| format!("it isn't a picture PolyWright reads ({error})");
    let format = image::guess_format(bytes).map_err(not_a_picture)?;
    let decoder = image::ImageReader::with_format(Cursor::new(bytes), format)
        .into_decoder()
        .map_err(not_a_picture)?;
    let (width, height) = image::ImageDecoder::dimensions(&decoder);
    let alpha = image::ImageDecoder::color_type(&decoder).has_alpha();
    tracing::trace!(?format, width, height, alpha, "measured a picture");
    Ok(FileFacts::Image {
        width,
        height,
        alpha,
    })
}

/// The sound `source`, of the type `mime`, is: how long it runs and how
/// it is sampled, decoded within [`sound::LIMITS`].
fn sound(
    source: Box<dyn symphonia::core::io::MediaSource>,
    mime: &str,
) -> Result<FileFacts, String> {
    let mut hint = Hint::new();
    hint.mime_type(mime);
    let read = sound::read(source, &hint, sound::LIMITS, &mut |_, _| {})?;
    Ok(FileFacts::Audio {
        seconds: read.ms as f64 / 1000.0,
        channels: read.channels,
        sample_rate: read.rate,
    })
}

/// The video at `path` is: its display size and how long it runs.
fn clip(path: &Path) -> Result<FileFacts, String> {
    let info = media_frames::probe(path).map_err(|error| error.to_string())?;
    Ok(FileFacts::Video {
        width: info.width,
        height: info.height,
        seconds: info.duration_ms as f64 / 1000.0,
    })
}

#[cfg(test)]
mod tests;
