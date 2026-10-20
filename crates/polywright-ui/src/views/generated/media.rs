//! An Image in a generated panel (contract §17.8): drawn natively from a
//! texture the worker decoded ([`crate::pictures`]), with a quiet
//! placeholder while it loads, or naming what is wrong when there is no
//! picture to show, and its caption under it.
//!
//! Its box: an Image without a height is as wide as its container and as
//! tall as its picture's shape makes it, at most [`MAX_AUTO_HEIGHT`]. One
//! with a height is that tall, and as wide as its container, except in a
//! row, where it is a tile: as wide as the picture's shape (`contain`), or
//! a 4:3 tile (`cover`), so a row of them reads as a gallery. `contain`
//! shows all of the picture in the box; `cover` fills the box, cropped.

use eframe::egui::{self, Rect, Role, Sense, Stroke, StrokeKind, Ui, WidgetInfo, vec2};
use polywright_a2ui::ImageFit;

use super::TreeCtx;
use crate::icons::{self, Icon};
use crate::pictures::{self, Shown, aspect, contained, cropped};
use crate::theme::{Text, colors, radius, space};
use crate::widgets::fit;

/// The tallest an Image without a height grows.
pub(crate) const MAX_AUTO_HEIGHT: f32 = 480.0;

/// The shape assumed while a picture loads, or when there is none: 4:3.
pub(crate) const TILE: f32 = 4.0 / 3.0;

/// What a picture says while it loads.
pub(crate) const LOADING: &str = "Loading…";

/// What an Image whose binding names no picture says.
pub(crate) const NO_PICTURE: &str = "No picture";

/// One Image.
pub(crate) struct ImageNode<'a> {
    /// Its id, stable across renders.
    pub(crate) id: &'a str,
    /// Its picture, if it names one.
    pub(crate) src: Option<&'a str>,
    /// What it shows.
    pub(crate) alt: &'a str,
    /// The line under it.
    pub(crate) caption: Option<&'a str>,
    /// How it fills its box.
    pub(crate) fit: ImageFit,
    /// How tall its box is.
    pub(crate) height: Option<u32>,
}

/// Draw `image`.
pub(crate) fn image(ui: &mut Ui, image: &ImageNode<'_>, ctx: &mut TreeCtx<'_, '_>) {
    let shown = match image.src {
        Some(src) => pictures::get(ui.ctx(), src, ctx.out.outbox),
        None => Shown::Failed(NO_PICTURE.to_owned()),
    };
    let shape = match &shown {
        Shown::Ready(_, size) => aspect(*size),
        _ => TILE,
    };
    let available = ui.available_width();
    let size = match image.height.map(|height| height as f32) {
        None => {
            let width = available;
            vec2(width, (width / shape).min(MAX_AUTO_HEIGHT))
        }
        Some(height) if ctx.in_row => {
            let tile = match image.fit {
                ImageFit::Contain => shape,
                ImageFit::Cover => TILE,
            };
            vec2((height * tile).min(available), height)
        }
        Some(height) => vec2(available, height),
    };
    ui.push_id(image.id, |ui| {
        ui.vertical(|ui| {
            ui.set_width(size.x);
            ui.spacing_mut().item_spacing.y = space::S4;
            let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
            let alt = image.alt.to_owned();
            response.widget_info(|| WidgetInfo::labeled(Role::Image, true, alt.clone()));
            draw(ui, rect, &shown, image);
            if let Some(caption) = image.caption.filter(|caption| !caption.is_empty()) {
                let p = colors(ui);
                ui.add(egui::Label::new(Text::Caption.color(caption, p.text_secondary)).wrap());
            }
        });
    });
}

/// Draw the picture `shown` in `rect`, as `image` asks, or its placeholder.
fn draw(ui: &Ui, rect: Rect, shown: &Shown, image: &ImageNode<'_>) {
    let p = colors(ui);
    ui.painter().rect(
        rect,
        radius::CARD,
        p.inset,
        Stroke::new(1.0, p.hairline),
        StrokeKind::Inside,
    );
    let (icon, note) = match shown {
        Shown::Ready(texture, size) => {
            let shape = aspect(*size);
            let fits = rect.width() / rect.height().max(1.0);
            let (at, uv) = match image.fit {
                ImageFit::Contain => (
                    contained(shape, rect),
                    egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                ),
                ImageFit::Cover => (rect, cropped(shape, fits)),
            };
            egui::Image::from_texture((texture.id(), at.size()))
                .uv(uv)
                .corner_radius(radius::CARD)
                .paint_at(ui, at);
            return;
        }
        Shown::Loading => (Icon::Spinner, LOADING.to_owned()),
        Shown::Missing => {
            let src = image.src.unwrap_or_default();
            let name = src.rsplit('/').next().unwrap_or(src);
            (Icon::Warning, format!("Missing: {name}"))
        }
        Shown::Failed(why) => (Icon::Warning, why.clone()),
    };
    let tint = match icon {
        Icon::Warning => p.warning,
        _ => p.text_tertiary,
    };
    let center = rect.center();
    let room = (rect.width() - 2.0 * space::S12).max(0.0);
    if rect.height() >= 64.0 {
        icons::paint(
            ui.painter(),
            Rect::from_center_size(center - vec2(0.0, 12.0), vec2(18.0, 18.0)),
            icon,
            tint,
        );
    }
    let (line, _) = fit::line(ui, &note, Text::Caption.font(), room);
    let below = match rect.height() >= 64.0 {
        true => 8.0,
        false => -line.size().y / 2.0,
    };
    let at = center + vec2(-line.size().x / 2.0, below);
    ui.painter().galley(at, line, p.text_secondary);
}
