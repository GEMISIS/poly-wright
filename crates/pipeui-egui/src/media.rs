//! Pictures and web surfaces: `image` draws a texture the host decoded;
//! `video`, `audio`, `model3d` and `webview` are rectangles the host places
//! a webview over; `app_view` is a placeholder for a live app's frames.

use egui::{Rect, Sense, Ui, Vec2, pos2, vec2};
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
pub const NO_PICTURE: &str = "No picture";
/// What an app view with no `placeholder` says.
pub const NO_APP: &str = "The app isn't showing yet";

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
    match (file, port) {
        (Some(path), _) => Some(ImageSource::Path(path)),
        (None, Some(payload)) => Some(ImageSource::Bytes(payload)),
        (None, None) => prop.map(ImageSource::Path),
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
            };
            cx.host.image(ui.ctx(), &request)
        }
        None => Picture::Failed(NO_PICTURE.to_owned()),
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
        Picture::Loading => LOADING.to_owned(),
        Picture::Missing => format!("Missing: {}", el.str("src").unwrap_or_default()),
        Picture::Failed(why) => why.clone(),
    };
    placeholder(ui, theme, el.id().with("note"), rect, &note);
}

/// The height a surface takes: its `height`, the rest of the panel with
/// `fill`, else [`SURFACE_HEIGHT`].
fn surface_height(ui: &Ui, el: &El<'_>) -> f32 {
    let available = ui.available_height();
    match el.f64("height") {
        Some(height) => height as f32,
        None if el.bool("fill", false) && available.is_finite() => available.max(120.0),
        None => SURFACE_HEIGHT,
    }
}

/// A live app view, a placeholder for now: its `placeholder` text (or
/// [`NO_APP`]), with the view's status once its command reports one. Its
/// frames and input come in a later renderer.
pub(crate) fn app_view(ui: &mut Ui, el: &El<'_>, cx: &mut Cx<'_>) {
    let height = surface_height(ui, el);
    let (_, rect) = ui.allocate_space(vec2(ui.available_width(), height));
    let note = el.str("placeholder").unwrap_or(NO_APP);
    let status = cx
        .value(el.node, "src")
        .and_then(|payload| payload.as_json().ok())
        .and_then(|descriptor| descriptor["status"].as_str().map(str::to_owned));
    let note = match status {
        Some(status) => format!("{note} ({status})"),
        None => note.to_owned(),
    };
    placeholder(ui, cx.host.theme(), el.id().with("note"), rect, &note);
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
