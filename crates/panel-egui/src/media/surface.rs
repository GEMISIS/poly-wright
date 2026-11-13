//! The views the host fills: `view.video`, `view.model3d`,
//! `view.preview_frame` and `view.web`.
//!
//! Each draws what it can from a frame the host hands over
//! ([`crate::ViewHost::frame`]: a video's frame at the playhead, a
//! model's thumbnail, a live preview's latest frame), or a quiet
//! placeholder, and reports its rectangle ([`ViewResponse::surface`]) so
//! the host can put a native surface over it (a player, a 3D viewer, a
//! webview, the running product). Nothing here speaks a surface protocol.

use egui::{Rect, Sense, Ui, vec2};
use panel_spec::slice::ModelSlice;

use crate::media::canvas::{MIN_FILLED, controls_row, navigate, show_picture, under_row};
use crate::media::timeline::{duration_of, strip};
use crate::media::{NOT_MADE, file_name, is_made, note, picture_size, slot_file, well};
use crate::pack::single_item;
use crate::states;
use crate::view::{
    ComponentState, FrameRequest, Props, SurfaceKind, SurfacePlacement, ViewComponent, ViewCx,
    ViewResponse,
};
use crate::views::flow;

/// A video's shape.
pub const WIDESCREEN: f32 = 16.0 / 9.0;
/// The tallest a surface gets when the room has no end.
pub const SURFACE_HEIGHT: f32 = 360.0;
/// The least room a web view grows to fill; in less it is
/// [`SURFACE_HEIGHT`] tall.
pub const MIN_WEB: f32 = 200.0;
/// A video's scrub strip's height.
pub const STRIP: f32 = 24.0;
/// What a video that can't be shown says in its well.
pub const CANT_SHOW: &str = "This video can't be shown";

/// How tall a video's well `width` wide is in a room `room` tall, with
/// `under` left under it (the strip and its gap): alone in a room with an
/// end (`fill`) it is as tall as the room leaves, down to [`MIN_FILLED`],
/// the frame fitted in it; else the frame's own shape, at most
/// [`SURFACE_HEIGHT`].
pub fn video_height(width: f32, room: f32, fill: bool, under: f32) -> f32 {
    match fill && room.is_finite() {
        true => (room - under).max(MIN_FILLED),
        false => (width / WIDESCREEN).min(SURFACE_HEIGHT),
    }
}

/// `view.video`.
pub struct Video;

/// `view.model3d`.
pub struct Model3d;

/// `view.preview_frame`.
pub struct PreviewFrame;

/// `view.web`.
pub struct Web;

/// The placement of `rect` for `kind` showing `source`.
fn placed(
    kind: SurfaceKind,
    source: &str,
    slot: Option<&str>,
    rect: Rect,
) -> Option<SurfacePlacement> {
    Some(SurfacePlacement {
        component: String::new(),
        kind,
        source: source.to_owned(),
        slot: slot.map(str::to_owned),
        rect,
    })
}

/// A well of `shape` as wide as the room, with the frame (or `missing`).
fn framed(
    ui: &mut Ui,
    cx: &ViewCx<'_>,
    texture: Option<egui::TextureId>,
    shape: f32,
    label: &str,
    (missing, height): (&str, Option<f32>),
) -> Rect {
    let width = ui.available_width();
    let height = height.unwrap_or_else(|| (width / shape).min(SURFACE_HEIGHT));
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    well(ui, cx.theme, rect);
    match texture {
        Some(texture) => {
            let at = crate::media::contained(shape, rect);
            let full = Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
            ui.painter().image(texture, at, full, egui::Color32::WHITE);
        }
        None => note(ui, cx.theme, rect, missing),
    }
    let name = label.to_owned();
    response.widget_info(move || egui::WidgetInfo::labeled(egui::Role::Image, true, name.clone()));
    rect
}

impl ViewComponent for Video {
    fn id(&self) -> &'static str {
        "view.video"
    }

    fn render(
        &self,
        ui: &mut Ui,
        cx: &ViewCx<'_>,
        slice: &ModelSlice,
        _props: &Props<'_>,
        _state: &mut ComponentState,
    ) -> ViewResponse {
        let mut out = ViewResponse::default();
        if states::stateful(ui, cx.theme, slice, cx.empty_hint) {
            return out;
        }
        let Some((item, part)) = slot_file(slice, "video/") else {
            states::unsupported(ui, cx.theme, self.id(), slice);
            return out;
        };
        let part = part.as_ref();
        // The exact file the view resolved, not what the bare slot means.
        let address = item.address_of_part(part);
        let made = is_made(part);
        let width = ui.available_width();
        let texture = made
            .then(|| {
                cx.host.frame(&FrameRequest {
                    kind: SurfaceKind::Video,
                    source: &item.key,
                    slot: Some(&address),
                    position_ms: cx.playback.position_ms,
                    playing: cx.playback.playing,
                    max_side: (width * 2.0) as u32,
                })
            })
            .flatten();
        // Frames that can't be read leave nothing to play or scrub.
        let failed = made && cx.host.frames_failed(&item.key, &address);
        out.inert = failed;
        let missing = match (made, failed) {
            (false, _) => NOT_MADE,
            (true, true) => CANT_SHOW,
            (true, false) => file_name(part),
        };
        let label = format!("Video {}", file_name(part));
        // Under the frame: its strip, when there is one.
        let under = match made && !failed {
            true => STRIP + ui.spacing().item_spacing.y,
            false => 0.0,
        };
        // Filling a room with an end it grows to it, as a picture does,
        // and says the least it keeps; else its natural height speaks.
        let room = ui.available_height();
        if cx.fill && room.is_finite() {
            crate::view::keep_least_height(ui, cx, MIN_FILLED + under);
        }
        let height = video_height(width, room, cx.fill, under);
        let well = framed(ui, cx, texture, WIDESCREEN, &label, (missing, Some(height)));
        if made && !failed {
            // A filled well is wider than the frame: the player sits on
            // the frame, not on the well around it.
            let rect = match cx.fill {
                true => crate::media::contained(WIDESCREEN, well),
                false => well,
            };
            out.surface = placed(SurfaceKind::Video, &item.key, Some(&address), rect);
            let duration = duration_of(cx, item, &address);
            strip(ui, cx, (&item.key, &address), duration, STRIP, &mut out);
        }
        out
    }
}

impl ViewComponent for Model3d {
    fn id(&self) -> &'static str {
        "view.model3d"
    }

    fn render(
        &self,
        ui: &mut Ui,
        cx: &ViewCx<'_>,
        slice: &ModelSlice,
        _props: &Props<'_>,
        _state: &mut ComponentState,
    ) -> ViewResponse {
        let mut out = ViewResponse::default();
        if states::stateful(ui, cx.theme, slice, cx.empty_hint) {
            return out;
        }
        let Some((item, part)) = slot_file(slice, "model/") else {
            states::unsupported(ui, cx.theme, self.id(), slice);
            return out;
        };
        if !is_made(&part) {
            framed(ui, cx, None, WIDESCREEN, "3D model", (NOT_MADE, None));
            return out;
        }
        let address = item.address_of_part(&part);
        let side = (ui.available_width() * 2.0) as u32;
        let texture = cx
            .host
            .frame(&FrameRequest {
                kind: SurfaceKind::Model,
                source: &item.key,
                slot: Some(&address),
                position_ms: 0,
                playing: false,
                max_side: side,
            })
            .or_else(|| cx.host.image(&item.key, &address, side));
        let missing = format!("3D model {}", file_name(&part));
        let rect = framed(ui, cx, texture, WIDESCREEN, &missing, (&missing, None));
        out.surface = placed(SurfaceKind::Model, &item.key, Some(&address), rect);
        out
    }
}

impl ViewComponent for PreviewFrame {
    fn id(&self) -> &'static str {
        "view.preview_frame"
    }

    fn render(
        &self,
        ui: &mut Ui,
        cx: &ViewCx<'_>,
        slice: &ModelSlice,
        props: &Props<'_>,
        state: &mut ComponentState,
    ) -> ViewResponse {
        let mut out = ViewResponse::default();
        let bound = single_item(slice).map(|(item, _)| item.key.clone());
        let source = props
            .str("command")
            .map(str::to_owned)
            .or(bound)
            .unwrap_or_default();
        // It grows to its room, as a canvas does: it needs the least well
        // and the row under it.
        crate::view::keep_least_height(ui, cx, MIN_FILLED + under_row(ui, cx));
        let texture = cx.host.frame(&FrameRequest {
            kind: SurfaceKind::Preview,
            source: &source,
            slot: None,
            position_ms: cx.playback.position_ms,
            playing: false,
            max_side: (ui.available_width() * 2.0) as u32,
        });
        let size = picture_size(ui, cx, &source, "", texture);
        let (response, viewport) = show_picture(
            ui,
            cx,
            (texture, size),
            flow::view_of(state),
            "Live preview",
            ("Not running: start it to see it here", true),
        );
        out.surface = placed(
            SurfaceKind::Preview,
            &source,
            None,
            viewport.map_or(response.rect, |v| v.shown),
        );
        navigate(ui, cx, &response, &mut out);
        if cx.needs.navigate && response.dragged_by(egui::PointerButton::Primary) {
            let delta = response.drag_delta();
            out.pan = Some([delta.x, delta.y]);
        }
        controls_row(ui, cx, (None, response.rect.bottom()), &mut out);
        out
    }
}

impl ViewComponent for Web {
    fn id(&self) -> &'static str {
        "view.web"
    }

    fn render(
        &self,
        ui: &mut Ui,
        cx: &ViewCx<'_>,
        _slice: &ModelSlice,
        props: &Props<'_>,
        _state: &mut ComponentState,
    ) -> ViewResponse {
        let entry = props.str("entry").unwrap_or_default();
        // It grows to its room, needing at least [`MIN_WEB`] of it.
        crate::view::keep_least_height(ui, cx, MIN_WEB);
        let room = ui.available_height();
        let height = if room.is_finite() && room >= MIN_WEB {
            room
        } else {
            SURFACE_HEIGHT
        };
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
        well(ui, cx.theme, rect);
        // The page's name in the corner: the middle is the host's, which
        // puts the page there (or says why it can't).
        ui.painter().text(
            rect.left_top() + vec2(12.0, 10.0),
            egui::Align2::LEFT_TOP,
            entry,
            cx.theme.font(cx.theme.caption_size),
            cx.theme.text_tertiary,
        );
        let name = format!("Web view: {entry}");
        ui.interact(rect, cx.id.with("web"), Sense::hover())
            .widget_info(move || egui::WidgetInfo::labeled(egui::Role::Image, true, name.clone()));
        ViewResponse {
            surface: placed(SurfaceKind::Web, entry, None, rect),
            ..ViewResponse::default()
        }
    }
}

#[cfg(test)]
mod tests;
