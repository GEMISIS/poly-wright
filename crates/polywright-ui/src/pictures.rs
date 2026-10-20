//! The pictures panels show (contract §17.8): a panel's `Image` asks the
//! worker for its file once ([`Command::LoadPicture`]), which reads and
//! decodes it off the UI thread; the decoded picture becomes a texture,
//! kept for the project while it is open. Until then, or when there is no
//! such picture, the Image draws a placeholder.
//!
//! What the shell keeps lives in egui's memory ([`Pictures`]), as the web
//! views' state does, so any panel's tree can draw from it.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use eframe::egui::{self, ColorImage, Context, Id, TextureHandle, TextureOptions};
use polywright_core::Command;
use polywright_core::project_file::PictureLoad;

/// Where a picture stands.
#[derive(Clone)]
pub(crate) enum Shown {
    /// The worker is reading it.
    Loading,
    /// It is ready to draw, at its size in pixels.
    Ready(TextureHandle, [u32; 2]),
    /// There is no such file.
    Missing,
    /// It could not be shown, and why.
    Failed(String),
}

/// What the shell keeps about pictures, in egui's memory.
#[derive(Clone, Default)]
pub(crate) struct Pictures {
    /// The open project's root.
    root: Option<PathBuf>,
    /// Each picture asked for, by its path in the project.
    known: BTreeMap<String, Shown>,
}

/// Where [`Pictures`] is kept.
fn key() -> Id {
    Id::unique("polywright-pictures")
}

/// Read or change the pictures' state.
fn state<R>(ctx: &Context, change: impl FnOnce(&mut Pictures) -> R) -> R {
    ctx.data_mut(|data| change(data.get_temp_mut_or_default::<Pictures>(key())))
}

/// Before the project window draws: the project is `root` (another
/// project's pictures are forgotten), and `arrived` came from the worker.
pub(crate) fn before(ctx: &Context, root: &Path, arrived: Vec<(String, PictureLoad)>) {
    state(ctx, |pictures| {
        if pictures.root.as_deref() != Some(root) {
            pictures.known.clear();
            pictures.root = Some(root.to_path_buf());
        }
    });
    for (path, load) in arrived {
        let shown = match load {
            PictureLoad::Ready(picture) => {
                let size = [picture.width as usize, picture.height as usize];
                let image = ColorImage::from_rgba_unmultiplied(size, &picture.rgba);
                let texture = ctx.load_texture(
                    format!("polywright-picture:{path}"),
                    image,
                    TextureOptions::LINEAR,
                );
                Shown::Ready(texture, [picture.width, picture.height])
            }
            PictureLoad::Missing => Shown::Missing,
            PictureLoad::Failed(why) => Shown::Failed(why),
        };
        state(ctx, |pictures| pictures.known.insert(path, shown));
    }
}

/// The picture at `path` as it stands; the first time, ask the worker for
/// it through `outbox`.
pub(crate) fn get(ctx: &Context, path: &str, outbox: &mut Vec<Command>) -> Shown {
    state(ctx, |pictures| {
        pictures
            .known
            .entry(path.to_owned())
            .or_insert_with(|| {
                outbox.push(Command::LoadPicture(path.to_owned()));
                Shown::Loading
            })
            .clone()
    })
}

/// Whether the picture at `path` is known at all, for tests.
#[cfg(test)]
pub(crate) fn known(ctx: &Context, path: &str) -> bool {
    state(ctx, |pictures| pictures.known.contains_key(path))
}

/// The shape of a picture `[width, height]` pixels: its width over its
/// height.
pub(crate) fn aspect(size: [u32; 2]) -> f32 {
    size[0].max(1) as f32 / size[1].max(1) as f32
}

/// The part of a picture of shape `aspect` (width over height) that fills a
/// box of shape `fits` without stretching, as texture coordinates: all of
/// it when the shapes match.
pub(crate) fn cropped(aspect: f32, fits: f32) -> egui::Rect {
    if aspect > fits {
        let keep = fits / aspect;
        let margin = (1.0 - keep) / 2.0;
        egui::Rect::from_min_max(egui::pos2(margin, 0.0), egui::pos2(1.0 - margin, 1.0))
    } else {
        let keep = aspect / fits;
        let margin = (1.0 - keep) / 2.0;
        egui::Rect::from_min_max(egui::pos2(0.0, margin), egui::pos2(1.0, 1.0 - margin))
    }
}

/// The largest rectangle of shape `aspect` centred in `within`.
pub(crate) fn contained(aspect: f32, within: egui::Rect) -> egui::Rect {
    let fits = within.width() / within.height().max(1.0);
    let size = if aspect > fits {
        egui::vec2(within.width(), within.width() / aspect)
    } else {
        egui::vec2(within.height() * aspect, within.height())
    };
    egui::Rect::from_center_size(within.center(), size)
}

#[cfg(test)]
mod tests;
