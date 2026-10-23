//! Pictures and web surfaces: `image` draws a texture the host decoded;
//! `video`, `audio`, `model3d` and `webview` are rectangles the host places
//! a webview over.

use egui::{Align2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use pipeui_core::payload::Payload;
use pipeui_core::wellknown::{FILE_REF, FileRef};
use serde_json::json;

use crate::elements::{Cx, El};
use crate::host::{ImageRequest, ImageSource, Picture, Surface, placeholder};

/// The tallest an image without a height grows.
pub const MAX_AUTO_HEIGHT: f32 = 480.0;
/// The shape assumed while a picture loads: 4:3.
pub const TILE: f32 = 4.0 / 3.0;
/// A web surface's height when it names neither height nor fill.
pub const SURFACE_HEIGHT: f32 = 240.0;
/// What a picture says while it loads.
pub const LOADING: &str = "Loading...";
/// What an image with no picture says.
pub const NO_PICTURE: &str = "No picture yet";
/// The size of the picture icon in an image with no picture, in points.
const ICON: f32 = 28.0;

/// The path a `src` port's file reference names.
pub fn file_path(port: Option<&Payload>) -> Option<String> {
    port.filter(|payload| payload.mime.essence() == FILE_REF)
        .and_then(|payload| payload.from_json::<FileRef>().ok())
        .map(|file| file.path)
}

/// Where an image element's picture comes from: its `src` port's file
/// reference (`file`) or bytes, else its `src` prop.
pub fn source<'a>(
    port: Option<&'a Payload>,
    file: Option<&'a str>,
    prop: Option<&'a str>,
) -> Option<ImageSource<'a>> {
    let named = |path: &'a str| (!path.is_empty()).then_some(ImageSource::Path(path));
    match (file, port) {
        (Some(path), _) => named(path),
        (None, Some(payload)) => Some(ImageSource::Bytes(payload)),
        (None, None) => prop.and_then(named),
    }
}

/// A picture's shape: width over height.
pub fn aspect(size: Vec2) -> f32 {
    size.x.max(1.0) / size.y.max(1.0)
}

/// The largest rect of `shape` centered in `rect`.
pub fn contained(shape: f32, rect: Rect) -> Rect {
    let fits = aspect(rect.size());
    let size = if shape > fits {
        vec2(rect.width(), rect.width() / shape)
    } else {
        vec2(rect.height() * shape, rect.height())
    };
    Rect::from_center_size(rect.center(), size)
}

/// The part of a picture of `shape` that covers a box of shape `fits`, as
/// texture coordinates.
pub fn cropped(shape: f32, fits: f32) -> Rect {
    if shape > fits {
        let share = fits / shape;
        Rect::from_min_max(
            pos2((1.0 - share) / 2.0, 0.0),
            pos2((1.0 + share) / 2.0, 1.0),
        )
    } else {
        let share = shape / fits;
        Rect::from_min_max(
            pos2(0.0, (1.0 - share) / 2.0),
            pos2(1.0, (1.0 + share) / 2.0),
        )
    }
}

/// A picture; `click` with where it was hit, as fractions of its size.
pub(crate) fn image(ui: &mut Ui, el: &El<'_>, cx: &mut Cx<'_>) {
    let port = cx.value(el.node, "src").cloned();
    let file = file_path(port.as_ref());
    let picture = match source(port.as_ref(), file.as_deref(), el.str("src")) {
        Some(source) => {
            let request = ImageRequest {
                node: el.node,
                source,
                pixels: false,
            };
            cx.host.image(ui.ctx(), &request)
        }
        None => Picture::Missing,
    };
    let shape = picture.ready().map_or(TILE, |(_, size)| aspect(size));
    let width = ui.available_width();
    let height = el.f64("height").map_or_else(
        || (width / shape).min(MAX_AUTO_HEIGHT),
        |height| height as f32,
    );
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    let alt = el.str("alt").unwrap_or_default().to_owned();
    response.widget_info(move || egui::WidgetInfo::labeled(egui::Role::Image, true, alt.clone()));
    draw(ui, el, cx, rect, &picture);
    if let Some(at) = response
        .interact_pointer_pos()
        .filter(|_| response.clicked())
    {
        let x = ((at.x - rect.left()) / rect.width()).clamp(0.0, 1.0);
        let y = ((at.y - rect.top()) / rect.height()).clamp(0.0, 1.0);
        let hit = json!({"x": round(x), "y": round(y)});
        cx.pointer(ui, el.node, "click", Some(hit));
    }
}

/// `value` to three decimals.
fn round(value: f32) -> f64 {
    (f64::from(value) * 1000.0).round() / 1000.0
}

/// Draw `picture` in `rect` as the element's `fit` asks, or a note.
fn draw(ui: &mut Ui, el: &El<'_>, cx: &Cx<'_>, rect: Rect, picture: &Picture) {
    let theme = cx.host.theme();
    let note = match picture {
        Picture::Ready(texture, size) => {
            let shape = aspect(*size);
            let full = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            let (at, uv) = match el.str("fit") {
                Some("cover") => (rect, cropped(shape, aspect(rect.size()))),
                Some("fill") => (rect, full),
                _ => (contained(shape, rect), full),
            };
            egui::Image::from_texture((*texture, at.size()))
                .uv(uv)
                .paint_at(ui, at);
            return;
        }
        Picture::Loading | Picture::Pixels(_) => LOADING.to_owned(),
        // The file its src port names, else its src prop; a picture named
        // by neither is one not made yet.
        Picture::Missing => {
            match file_path(cx.value(el.node, "src")).or(el.str("src").map(str::to_owned)) {
                Some(path) if !path.is_empty() => format!("Missing: {path}"),
                _ => return empty(ui, el, cx, rect),
            }
        }
        Picture::Failed(why) => why.clone(),
    };
    placeholder(ui, theme, el.id().with("note"), rect, &note);
}

/// What an image with no picture yet shows: a quiet well with a picture
/// icon over the element's `empty` note (else [`NO_PICTURE`]), and its
/// `alt` text under that.
fn empty(ui: &mut Ui, el: &El<'_>, cx: &Cx<'_>, rect: Rect) {
    let theme = cx.host.theme();
    let note = el.str("empty").unwrap_or(NO_PICTURE).to_owned();
    let response = ui.interact(rect, el.id().with("note"), Sense::hover());
    let painter = ui.painter();
    painter.rect(
        rect,
        theme.radius,
        theme.inset,
        Stroke::new(1.0, theme.hairline),
        StrokeKind::Inside,
    );
    let alt = el.str("alt").filter(|alt| !alt.is_empty());
    let line = theme.caption_size + 4.0;
    let lines = 1.0 + f32::from(u8::from(alt.is_some()));
    let icon = (rect.height() * 0.3).min(ICON);
    let top = rect.center().y - (icon + 8.0 + lines * line) / 2.0;
    let at = pos2(rect.center().x, top + icon / 2.0);
    let icon_rect = Rect::from_center_size(at, vec2(icon, icon));
    let controls = cx.host.controls();
    controls.icon(painter, icon_rect, "image", theme.text_tertiary);
    let text = pos2(rect.center().x, top + icon + 8.0);
    let font = theme.font(theme.caption_size);
    painter.text(
        text,
        Align2::CENTER_TOP,
        &note,
        font.clone(),
        theme.text_secondary,
    );
    if let Some(alt) = alt {
        let below = text + vec2(0.0, line);
        painter.text(below, Align2::CENTER_TOP, alt, font, theme.text_tertiary);
    }
    response.widget_info(move || egui::WidgetInfo::labeled(egui::Role::Label, true, note.clone()));
}

/// The height a surface takes: its `height`, the rest of the panel with
/// `fill`, else [`SURFACE_HEIGHT`].
pub(crate) fn surface_height(ui: &Ui, el: &El<'_>) -> f32 {
    let available = ui.available_height();
    match el.f64("height") {
        Some(height) => height as f32,
        None if el.bool("fill", false) && available.is_finite() => available.max(120.0),
        None => SURFACE_HEIGHT,
    }
}

/// A web surface: a rectangle of the asked height (or the rest of the
/// panel, with `fill`) the host places a webview over.
pub(crate) fn surface(ui: &mut Ui, el: &El<'_>, cx: &mut Cx<'_>) {
    let height = surface_height(ui, el);
    let (_, rect) = ui.allocate_space(vec2(ui.available_width(), height));
    let inbox = el
        .node
        .and_then(|node| cx.store.inbox.remove(node))
        .unwrap_or_default();
    let values = cx.values(el.node).clone();
    let emitted = cx.host.surface(
        ui,
        Surface {
            key: el.key,
            node: el.node,
            kind: &el.element.kind,
            rect,
            element: el.element,
            values: &values,
            inbox,
        },
    );
    for (port, payload) in emitted {
        cx.emit(el.node, &port, payload);
    }
}
