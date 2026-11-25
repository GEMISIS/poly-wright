//! The media views: pictures, frames, tiles, timelines and surfaces.
//!
//! - [`ImageCanvas`] (`view.image_canvas`): a picture fitted in a dark
//!   well, with its working copy's layers composited over it, pan and
//!   zoom, and the strokes and regions the user drags out.
//! - [`SpriteSheet`] and [`Animation`] (`view.sprite_sheet`,
//!   `view.animation`): a sprite's frames as a strip, and played.
//! - [`TileSet`] (`view.tile_set`): one tile sheet as its named tiles.
//! - [`TileGrid`] (`view.tile_grid`): cells drawn from linked tiles.
//! - [`Lanes`] and [`Audio`] (`view.lanes`, `view.audio`): clips on lanes
//!   over time, and a sound's waveform, with a playhead.
//! - [`Video`], [`Model3d`], [`PreviewFrame`] and [`Web`]: rectangles the
//!   host fills with frames ([`crate::ViewHost::frame`]) or puts a native
//!   surface over ([`crate::FrameOutput::surfaces`]).
//!
//! Every picture comes from the host, decoded off the frame; nothing here
//! blocks or reads a file.

mod canvas;
mod composite;
pub(crate) mod contracted;
mod frames;
mod surface;
mod tile_cards;
mod tiles;
pub mod tileset;
mod timeline;

use std::borrow::Cow;

use egui::{Rect, Ui, Vec2, vec2};
use panel_spec::slice::{ModelSlice, PartStatus, SliceItem, SlicePart};

use crate::theme::Theme;
use crate::view::{ViewComponent, ViewCx};

pub use canvas::{ImageCanvas, MAX_HEIGHT, MIN_HEIGHT, STALE, Viewport};
pub use composite::{fitted_size, shrink};
pub use frames::{
    Animation, Frame, INVALID_SPRITE, SheetState, SpriteSheet, frame_at, frames_of, sprite_states,
};
pub use surface::{CANT_SHOW, Model3d, PreviewFrame, Video, Web};
pub use tile_cards::{INVALID_SET, NO_TILES, TileSet, tiles_readout};
pub use tiles::{
    CELL as TILE_CELL, CELLS, GRID, Grid, INVALID_MAP, INVALID_ROWS, Look, Read, START_EMPTY,
    Swatch, Target, TileGrid, Unreadable, grid_of, link_of,
};
pub(crate) use tiles::{Drawn, draw_look, tile_hue, tile_picture};
pub use tileset::{Picture, Sheet, Tile, tiles_of};
pub use timeline::{Audio, Lanes};

/// Every media view.
pub fn views() -> Vec<Box<dyn ViewComponent>> {
    vec![
        Box::new(ImageCanvas),
        Box::new(SpriteSheet),
        Box::new(Animation),
        Box::new(TileSet),
        Box::new(TileGrid),
        Box::new(Lanes),
        Box::new(Audio),
        Box::new(Video),
        Box::new(Model3d),
        Box::new(PreviewFrame),
        Box::new(Web),
    ]
}

/// What a media view says when its slot has no file yet.
pub const NOT_MADE: &str = "Not made yet";

/// What a picture says when the worker could not load it.
pub const COULDNT_LOAD: &str = "This picture couldn't be loaded";

/// What a picture says when it has no file yet.
pub const NO_PICTURE: &str = NOT_MADE;

/// The item and part a slice shows a file of: an asset slice's part, or an
/// item's first part whose media type starts with `mime` (any part when
/// the item has no typed ones). The part may not be made yet.
pub fn file_of<'a>(slice: &'a ModelSlice, mime: &str) -> Option<(&'a SliceItem, &'a SlicePart)> {
    match slice {
        ModelSlice::Asset { item, slot } => Some((item, item.part_of_type(slot, mime)?)),
        ModelSlice::Item { item } => item
            .parts
            .iter()
            .find(|part| {
                part.mime
                    .as_deref()
                    .is_none_or(|have| have.starts_with(mime))
            })
            .map(|part| (item, part)),
        _ => None,
    }
}

/// The name of the part `slice` shows (`hero.sprite`: its item and slot,
/// or the item alone for an item's slice), for a panel's views of one part
/// to share their invalid notice; empty for a slice that is no part.
pub fn part_name(slice: &ModelSlice) -> String {
    match slice {
        ModelSlice::Asset { item, slot } => format!("{}.{slot}", item.key),
        ModelSlice::Item { item } => item.key.clone(),
        _ => String::new(),
    }
}

/// The item and part a media view shows, as [`file_of`] finds them; for an
/// asset slice whose item has no file in its slot yet, a part of that
/// slot not made, so the view says so (and its make button still works)
/// rather than that it can't show the slice.
pub fn slot_file<'a>(
    slice: &'a ModelSlice,
    mime: &str,
) -> Option<(&'a SliceItem, Cow<'a, SlicePart>)> {
    if let Some((item, part)) = file_of(slice, mime) {
        return Some((item, Cow::Borrowed(part)));
    }
    let ModelSlice::Asset { item, slot } = slice else {
        return None;
    };
    let missing = SlicePart {
        slot: slot.clone(),
        status: PartStatus::Missing,
        ..SlicePart::default()
    };
    Some((item, Cow::Owned(missing)))
}

/// The file a canvas shows of `slice`, as its view state `view` picks it
/// ([`crate::view::picked`]): for a slot that holds several pictures, the
/// picked one, else the one [`slot_file`] finds (an animated part's sheet,
/// never the key pose listed before it: live run 7's sprites opened on
/// their key pose); else what [`slot_file`] finds. The part
/// comes with its address ([`SliceItem::address`]) as its slot, so every
/// picture, layer and change downstream names that one file.
pub fn chosen_file<'a>(
    slice: &'a ModelSlice,
    mime: &str,
    view: &serde_json::Value,
) -> Option<(&'a SliceItem, Cow<'a, SlicePart>)> {
    let (item, part) = slot_file(slice, mime)?;
    let ModelSlice::Asset { slot, .. } = slice else {
        return Some((item, named(item, part)));
    };
    let pictures = item.pictures(slot);
    if pictures.len() < 2 {
        return Some((item, named(item, part)));
    }
    let at = crate::view::picked_at(view, &item.key).unwrap_or_else(|| {
        let shown = pictures
            .iter()
            .position(|(_, picture)| picture.path == part.path);
        shown.unwrap_or_default()
    });
    let (address, picked) = pictures.get(at).unwrap_or(&pictures[0]);
    let mut picked = (*picked).clone();
    picked.slot = address.clone();
    Some((item, Cow::Owned(picked)))
}

/// `part`, a part of `item` a view chose, as its own address
/// ([`SliceItem::address_of_part`]) names it, so what the view asks the
/// host for, paints onto and commits is that file and not what the bare
/// slot would mean.
pub fn named<'a>(item: &SliceItem, part: Cow<'a, SlicePart>) -> Cow<'a, SlicePart> {
    let address = item.address_of_part(&part);
    if address == part.slot {
        return part;
    }
    let mut owned = part.into_owned();
    owned.slot = address;
    Cow::Owned(owned)
}

/// Whether a part is a picture (or its type is not known), so that a view
/// of a picture may ask the host for it as one. An index kept where the
/// sheet has not landed yet is not.
pub fn is_picture(part: &SlicePart) -> bool {
    part.mime
        .as_deref()
        .is_none_or(|mime| mime.starts_with("image/"))
}

/// Whether a part's file is there to show.
pub fn is_made(part: &SlicePart) -> bool {
    !matches!(part.status, PartStatus::Missing)
}

/// The file's name, for captions: the last piece of its path, else its
/// slot.
pub fn file_name(part: &SlicePart) -> &str {
    part.path
        .as_deref()
        .and_then(|path| path.rsplit('/').next())
        .unwrap_or(&part.slot)
}

/// The true pixel size of the picture in `slot` of `item`: the host's
/// word, else its decoded pixels', else the texture's.
pub fn picture_size(
    ui: &Ui,
    cx: &ViewCx<'_>,
    item: &str,
    slot: &str,
    texture: Option<egui::TextureId>,
) -> Option<[u32; 2]> {
    cx.host
        .image_size(item, slot)
        .or_else(|| cx.host.raster(item, slot).map(|r| [r.width, r.height]))
        .or_else(|| {
            let id = texture?;
            let manager = ui.ctx().tex_manager();
            let size = manager.read().meta(id)?.size;
            Some([size[0] as u32, size[1] as u32])
        })
}

/// The largest rect of aspect `shape` (width over height) centered in
/// `rect`.
pub fn contained(shape: f32, rect: Rect) -> Rect {
    let fits = rect.width().max(1.0) / rect.height().max(1.0);
    let size = if shape > fits {
        vec2(rect.width(), rect.width() / shape)
    } else {
        vec2(rect.height() * shape, rect.height())
    };
    Rect::from_center_size(rect.center(), size)
}

/// A size's shape, width over height.
pub fn aspect(size: Vec2) -> f32 {
    size.x.max(1.0) / size.y.max(1.0)
}

/// The dark, rounded well pictures are shown in.
pub fn well(ui: &Ui, theme: &Theme, rect: Rect) {
    ui.painter()
        .rect_filled(rect, theme.radius, theme.inset.gamma_multiply(0.6));
    // A hairline edge: in light themes the inset is close to the card it
    // sits on, and the well would not read as one.
    ui.painter().rect_stroke(
        rect,
        theme.radius,
        egui::Stroke::new(1.0, theme.hairline),
        egui::StrokeKind::Inside,
    );
}

/// A quiet note centered in `rect`, readable by screen readers.
pub fn note(ui: &mut Ui, theme: &Theme, rect: Rect, text: &str) {
    let inner = Rect::from_center_size(rect.center(), vec2(rect.width() - 16.0, 24.0));
    // A child of its own: the note sits over the well already allocated,
    // and must not move the cursor back up into it (what follows the
    // well, such as a pack's buttons, would land on top of it).
    let mut over = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(inner)
            .layout(egui::Layout::top_down(egui::Align::Center)),
    );
    over.add(egui::Label::new(egui::RichText::new(text).color(theme.text_tertiary)).truncate());
}

/// A small colored pill with `text`, in a row of badges.
pub fn badge(ui: &mut Ui, theme: &Theme, text: &str, color: egui::Color32) {
    egui::Frame::NONE
        .fill(color.gamma_multiply(0.18))
        .corner_radius(theme.radius)
        .inner_margin(egui::Margin::symmetric(8, 2))
        .show(ui, |ui| {
            ui.label(
                egui::RichText::new(text)
                    .size(theme.caption_size)
                    .color(color),
            );
        });
}

#[cfg(test)]
mod tests;
