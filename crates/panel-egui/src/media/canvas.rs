//! `view.image_canvas`: one picture, fitted in a dark well, with the
//! working copy's layers composited over it.
//!
//! Under it, a row with the picture's true size ("2048 x 1157 px") and,
//! with `ctl.navigate`, Zoom out / Zoom in / Fit. What a drag does
//! follows the packs attached and the tool in hand (kept in the
//! instance's view state by `ctl.pixel_edit`): with a painting tool it is
//! a stroke, reported in the picture's pixels when it ends; else, with
//! `ctl.select_region`, it drags out a rectangle; else, with
//! `ctl.navigate`, it pans.
//!
//! An animated part's sheet (the picture its JSON index names) is drawn
//! raw, with its frames' cells outlined from the index read by its
//! `sprite_animation@1` spec (the `grid` prop, on by default; an index
//! that doesn't hold to it shows as invalid over the picture, its cells
//! unmarked), the state picked of the part on the panel ringed and
//! its picked frame outlined wider ([`crate::view::FRAMES`]). Clicking a cell,
//! with no painting tool in hand, picks its state and frame for every view
//! of the part: `view.animation` plays that state and goes to the frame. A secondary drag always pans and a pinch (or
//! a ctrl-scroll) zooms. The selected region is drawn over the picture,
//! and a badge says when the working copy is out of date or has edits.

use egui::{
    Color32, PointerButton, Pos2, Rect, Response, Sense, Stroke, TextureId, Ui, pos2, vec2,
};
use panel_spec::raster::parse_hex;
use panel_spec::slice::{ModelSlice, Region, SliceItem, SlicePart, split_slot};
use serde_json::Value;

use crate::controls::{self, ButtonStyle};
use crate::media::frames::{SheetState, sprite_states};
use crate::media::tileset::{Picture, Sheet};
use crate::media::{
    COULDNT_LOAD, NO_PICTURE, aspect, badge, chosen_file, composite, contained, file_name, is_made,
    is_picture, note, picture_size, well,
};
use crate::states;
use crate::view::{ComponentState, FramePick, Props, ViewComponent, ViewCx, ViewResponse};
use crate::views::flow;

/// The tallest the well gets.
pub const MAX_HEIGHT: f32 = 480.0;
/// The shortest.
pub const MIN_HEIGHT: f32 = 180.0;
/// What a well filling a room with an end leaves under it: its own row
/// (the readout and zoom buttons). Its packs' controls are pinned under
/// the room it was given, so they need none of it.
pub const FILLED_UNDER: f32 = 44.0;
/// What a well filling a room leaves under it when its row isn't drawn (a
/// picture that couldn't be loaded): the caption saying why.
pub const CAPTION_UNDER: f32 = 24.0;
/// The shortest a well filling a room gets, so a short pane keeps the
/// controls pinned under it in view (live run 10's Pixel Art at 1200 x
/// 800 pushed Save out of its pane).
pub const MIN_FILLED: f32 = 96.0;
/// The share of a room with an end the well takes when the picture is not
/// alone in it (details under it, a strip of frames): what follows
/// starts in view.
pub const SHARED: f32 = 0.42;

/// How tall a well of `shape` (width over height) is, `width` wide, in a
/// room `room` tall (infinite when the room has no end); `alone` when the
/// picture has the room to itself. Alone in a room with an end, the well
/// is as tall as the room leaves over its row, whatever the picture's
/// shape (fitted and centred in it): a wide sheet in a tall pane left it
/// blank under a short well. Elsewhere the shape decides, within bounds.
pub fn well_height(width: f32, shape: f32, room: f32, alone: bool) -> f32 {
    let most = match (room.is_finite(), alone) {
        (true, true) => return (room - FILLED_UNDER).max(MIN_FILLED),
        (true, false) => (room * SHARED).clamp(MIN_HEIGHT, MAX_HEIGHT),
        (false, _) => MAX_HEIGHT,
    };
    (width / shape).clamp(MIN_HEIGHT.min(most), most)
}
/// The space between the well's edge and a fitted picture.
pub const PAD: f32 = 8.0;
/// How much one press of Zoom in zooms.
pub const ZOOM_STEP: f32 = 1.25;
/// What the zoom buttons say.
pub const ZOOM_OUT: &str = "Zoom out";
/// What the zoom buttons say.
pub const ZOOM_IN: &str = "Zoom in";
/// What the fit button says.
pub const FIT: &str = "Fit";
/// What a picture says while its texture loads.
pub const LOADING: &str = "Loading...";
/// The badge of a working copy whose file changed under it.
pub const STALE: &str = "Out of date: the file changed outside";

/// `view.image_canvas`.
pub struct ImageCanvas;

/// Where a picture `size` pixels big is drawn in a well.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Viewport {
    /// The well.
    pub well: Rect,
    /// Where the whole picture lands (it may spill past the well).
    pub shown: Rect,
    /// The picture's size in pixels.
    pub size: [u32; 2],
}

impl Viewport {
    /// The picture fitted in `well`, then panned by `pan` points and
    /// zoomed by `zoom` about its center. A picture smaller than the well
    /// is fitted at a whole scale on whole points, so each of its pixels
    /// is as wide as the next (live run 11's sprite sheet, at 1.25, drew
    /// them one and two points wide).
    pub fn new(well: Rect, size: [u32; 2], pan: [f32; 2], zoom: f32) -> Self {
        let pixels = vec2(size[0] as f32, size[1] as f32);
        let fitted = contained(aspect(pixels), well.shrink(PAD));
        let scale = fitted.width() / pixels.x.max(1.0);
        let fitted = match scale >= 1.0 {
            true => {
                let whole = pixels * scale.floor();
                Rect::from_min_size((fitted.center() - whole / 2.0).round(), whole)
            }
            false => fitted,
        };
        let shown =
            Rect::from_center_size(fitted.center() + vec2(pan[0], pan[1]), fitted.size() * zoom);
        Self { well, shown, size }
    }

    /// The picture's pixel coordinates under `pos`, unclamped.
    pub fn to_pixel(&self, pos: Pos2) -> [f64; 2] {
        let scale = |at: f32, min: f32, len: f32, px: u32| {
            f64::from((at - min) / len.max(f32::EPSILON)) * f64::from(px)
        };
        [
            scale(pos.x, self.shown.left(), self.shown.width(), self.size[0]),
            scale(pos.y, self.shown.top(), self.shown.height(), self.size[1]),
        ]
    }

    /// The pixel under `pos`.
    pub fn pixel(&self, pos: Pos2) -> [i64; 2] {
        self.to_pixel(pos).map(|v| v.floor() as i64)
    }

    /// Where the picture's point `at` lands on screen.
    pub fn to_screen(&self, [x, y]: [f64; 2]) -> Pos2 {
        pos2(
            self.shown.left() + (x / f64::from(self.size[0].max(1))) as f32 * self.shown.width(),
            self.shown.top() + (y / f64::from(self.size[1].max(1))) as f32 * self.shown.height(),
        )
    }

    /// Whether `at` is on the picture.
    pub fn holds(&self, [x, y]: [i64; 2]) -> bool {
        x >= 0 && y >= 0 && x < i64::from(self.size[0]) && y < i64::from(self.size[1])
    }

    /// The rectangle dragged from `a` to `b`, in whole pixels on the
    /// picture, or `None` when it is less than a pixel either way.
    pub fn rect(&self, a: [f64; 2], b: [f64; 2]) -> Option<Region> {
        let side = |p: f64, q: f64, max: u32| {
            let low = p.min(q).floor().clamp(0.0, f64::from(max));
            let high = p.max(q).ceil().clamp(0.0, f64::from(max));
            (high - low >= 1.0).then_some((low, high - low))
        };
        let (x, w) = side(a[0], b[0], self.size[0])?;
        let (y, h) = side(a[1], b[1], self.size[1])?;
        Some(Region::Rect { x, y, w, h })
    }
}

/// A drag in progress, kept in egui's memory for the instance.
#[derive(Debug, Clone, Default, PartialEq)]
struct Gesture {
    /// The pixels a stroke passed, in order.
    points: Vec<[i64; 2]>,
    /// Where it started, in pixels.
    from: [f64; 2],
    /// Where it is now, in pixels.
    to: [f64; 2],
}

/// What a primary drag does on the canvas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// It paints a stroke.
    Paint,
    /// It drags out a region.
    Region,
    /// It pans.
    Pan,
    /// Nothing.
    Still,
}

/// The tool in hand, as `ctl.pixel_edit` keeps it in the instance's state.
pub fn tool(state: &ComponentState) -> &str {
    state
        .get("tool")
        .and_then(Value::as_str)
        .unwrap_or_default()
}

/// Draw a well `ui.available_width()` wide with the picture (or a note),
/// labelled `label` for screen readers.
pub(crate) fn show_picture(
    ui: &mut Ui,
    cx: &ViewCx<'_>,
    picture: (Option<TextureId>, Option<[u32; 2]>),
    view: ([f32; 2], f32),
    label: &str,
    (missing, row): (&str, bool),
) -> (Response, Option<Viewport>) {
    let (texture, size) = picture;
    let width = ui.available_width();
    let shape = size.map_or(4.0 / 3.0, |[w, h]| aspect(vec2(w as f32, h as f32)));
    // A row under it that wrapped (a narrow pane) takes more than its own;
    // with no row, a caption's room is left instead.
    let under = if row {
        under_row(ui, cx)
    } else {
        CAPTION_UNDER
    };
    let room = ui.available_height() - (under - FILLED_UNDER);
    let height = well_height(width, shape, room, cx.fill);
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::click_and_drag());
    well(ui, cx.theme, rect);
    let viewport = match (texture, size) {
        (Some(texture), Some(size)) => {
            let viewport = Viewport::new(rect, size, view.0, view.1);
            let full = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            ui.painter()
                .with_clip_rect(rect)
                .image(texture, viewport.shown, full, Color32::WHITE);
            Some(viewport)
        }
        _ => {
            // Centred in what of the well is in view: a pane shorter than
            // the well clips it, and the words must not sit at its far end.
            note(ui, cx.theme, rect.intersect(ui.clip_rect()), missing);
            None
        }
    };
    let name = label.to_owned();
    response.widget_info(move || egui::WidgetInfo::labeled(egui::Role::Image, true, name.clone()));
    (response, viewport)
}

/// Pan with a secondary drag and zoom with a pinch, when navigation is
/// wanted.
pub(crate) fn navigate(ui: &Ui, cx: &ViewCx<'_>, response: &Response, out: &mut ViewResponse) {
    if !cx.needs.navigate {
        return;
    }
    if response.dragged_by(PointerButton::Secondary) || response.dragged_by(PointerButton::Middle) {
        let delta = response.drag_delta();
        out.pan = Some([delta.x, delta.y]);
    }
    let zoom = ui.input(|input| input.zoom_delta());
    if response.hovered() && zoom != 1.0 {
        out.zoom = Some(zoom);
    }
}

/// The row under a picture: a readout (its size) and, with navigation,
/// the zoom buttons. What it and whatever stands between it and the
/// picture's well (`well`, the well's bottom: why the picture couldn't be
/// loaded) take is kept for the next frame ([`under_row`]).
pub(crate) fn controls_row(
    ui: &mut Ui,
    cx: &ViewCx<'_>,
    (readout, well): (Option<String>, f32),
    out: &mut ViewResponse,
) {
    let row = ui.horizontal_wrapped(|ui| {
        if let Some(readout) = readout {
            ui.label(
                egui::RichText::new(readout)
                    .size(cx.theme.caption_size)
                    .color(cx.theme.text_secondary),
            );
        }
        if !cx.needs.navigate {
            return;
        }
        if controls::button(ui, ZOOM_OUT, ButtonStyle::Secondary, true).clicked() {
            out.zoom = Some(1.0 / ZOOM_STEP);
        }
        if controls::button(ui, ZOOM_IN, ButtonStyle::Secondary, true).clicked() {
            out.zoom = Some(ZOOM_STEP);
        }
        if controls::button(ui, FIT, ButtonStyle::Secondary, true).clicked() {
            out.fit = true;
        }
    });
    let under = row.response.rect.bottom() - well;
    crate::view::keep(ui, cx.id.with(UNDER_ROW), under);
}

/// Where the height the row under a picture took last frame is kept.
const UNDER_ROW: &str = "under row";

/// What the row under the picture of the view drawing with `cx` takes:
/// [`FILLED_UNDER`], or more when it wrapped last frame.
pub(crate) fn under_row(ui: &Ui, cx: &ViewCx<'_>) -> f32 {
    let took: f32 = ui
        .data(|data| data.get_temp(cx.id.with(UNDER_ROW)))
        .unwrap_or(0.0);
    took.max(FILLED_UNDER)
}

/// Draw `region` over the picture.
pub(crate) fn draw_region(ui: &Ui, cx: &ViewCx<'_>, viewport: &Viewport, region: &Region) {
    let Region::Rect { x, y, w, h } = region else {
        return;
    };
    let rect = Rect::from_min_max(
        viewport.to_screen([*x, *y]),
        viewport.to_screen([x + w, y + h]),
    );
    let painter = ui.painter().with_clip_rect(viewport.well);
    painter.rect_filled(rect, 0.0, cx.theme.accent.gamma_multiply(0.15));
    painter.rect_stroke(
        rect,
        0.0,
        Stroke::new(2.0, cx.theme.accent),
        egui::StrokeKind::Outside,
    );
}

/// Follow a primary drag or a click on the picture.
fn gesture(
    ui: &Ui,
    cx: &ViewCx<'_>,
    response: &Response,
    viewport: &Viewport,
    state: &ComponentState,
    out: &mut ViewResponse,
) {
    let tool = match tool(state) {
        "" if cx.needs.paint => "pencil",
        tool => tool,
    };
    let mode = match () {
        _ if cx.needs.paint && matches!(tool, "pencil" | "eraser") => Mode::Paint,
        _ if cx.needs.region => Mode::Region,
        _ if cx.needs.navigate => Mode::Pan,
        _ => Mode::Still,
    };
    let key = cx.id.with("gesture");
    let at = response.interact_pointer_pos();
    if let Some(at) = at.filter(|_| response.drag_started_by(PointerButton::Primary)) {
        let from = viewport.to_pixel(at);
        let start = Gesture {
            points: vec![viewport.pixel(at)],
            from,
            to: from,
        };
        ui.ctx().data_mut(|data| data.insert_temp(key, start));
    }
    let mut now = ui.ctx().data(|data| data.get_temp::<Gesture>(key));
    if let (Some(at), Some(drag)) = (at, now.as_mut())
        && response.dragged_by(PointerButton::Primary)
    {
        let pixel = viewport.pixel(at);
        if drag.points.last() != Some(&pixel) {
            drag.points.push(pixel);
        }
        drag.to = viewport.to_pixel(at);
        if mode == Mode::Pan {
            let delta = response.drag_delta();
            out.pan = Some([delta.x, delta.y]);
        }
        ui.ctx()
            .data_mut(|data| data.insert_temp(key, drag.clone()));
    }
    if let Some(drag) = &now {
        preview(ui, cx, viewport, state, mode, drag);
    }
    if response.drag_stopped_by(PointerButton::Primary) {
        ui.ctx().data_mut(|data| data.remove::<Gesture>(key));
        match (mode, now) {
            (Mode::Paint, Some(drag)) => out.stroke = Some(drag.points),
            (Mode::Region, Some(drag)) => out.region = viewport.rect(drag.from, drag.to),
            _ => {}
        }
    }
    let taps = cx.needs.paint && matches!(tool, "pencil" | "eraser" | "fill" | "picker");
    if let Some(at) = at.filter(|_| response.clicked() && taps) {
        out.tap = Some(viewport.pixel(at)).filter(|pixel| viewport.holds(*pixel));
    }
}

/// Draw the drag in progress: the stroke so far, or the rectangle.
fn preview(
    ui: &Ui,
    cx: &ViewCx<'_>,
    viewport: &Viewport,
    state: &ComponentState,
    mode: Mode,
    drag: &Gesture,
) {
    let painter = ui.painter().with_clip_rect(viewport.well);
    match mode {
        Mode::Paint => {
            let color = state
                .get("color")
                .and_then(Value::as_str)
                .and_then(parse_hex)
                .map_or(cx.theme.accent, |[r, g, b, a]| {
                    Color32::from_rgba_unmultiplied(r, g, b, a)
                });
            let scale = viewport.shown.width() / viewport.size[0].max(1) as f32;
            let size = state.get("size").and_then(Value::as_f64).unwrap_or(1.0) as f32;
            let points: Vec<Pos2> = drag
                .points
                .iter()
                .map(|[x, y]| viewport.to_screen([*x as f64 + 0.5, *y as f64 + 0.5]))
                .collect();
            painter.line(points, Stroke::new((size * scale).max(1.0), color));
        }
        Mode::Region => {
            if let Some(region) = viewport.rect(drag.from, drag.to) {
                draw_region(ui, cx, viewport, &region);
            }
        }
        Mode::Pan | Mode::Still => {}
    }
}

impl ViewComponent for ImageCanvas {
    fn id(&self) -> &'static str {
        "view.image_canvas"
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
        if states::stateful(ui, cx.theme, slice, cx.empty_hint) {
            return out;
        }
        let Some((item, part)) = chosen_file(slice, "image/", state) else {
            states::unsupported(ui, cx.theme, self.id(), slice);
            return out;
        };
        let part = part.as_ref();
        let top = ui.cursor().top();
        let badges = badges(cx, item, part);
        // The badges sit beside the row of the slot's pictures, when it
        // has one: a row of their own pushed live run 11's Save out of
        // its pane at 1200 x 800.
        let place = files(ui, cx, slice, part, state, &badges);
        if place.is_none() && !badges.is_empty() {
            ui.horizontal_wrapped(|ui| {
                for (text, color) in &badges {
                    badge(ui, cx.theme, text, *color);
                }
            });
        }
        // A part that is not a picture (the index, with the sheet not landed
        // yet) is not asked for as one, and reads as not made.
        let made = is_made(part) && is_picture(part);
        let texture = made
            .then(|| composite::picture(ui, cx, item, part))
            .flatten();
        let size = made
            .then(|| picture_size(ui, cx, &item.key, &part.slot, texture))
            .flatten();
        let frames = (props.value("grid") != Some(&Value::Bool(false)))
            .then(|| sheet_cells(item, part, size))
            .flatten();
        let noticed = ui.cursor().top();
        let frames = match frames {
            Some(Err(errors)) => {
                let invalid = states::Invalid {
                    title: crate::media::frames::INVALID_SPRITE,
                    errors: &errors,
                    fix: None,
                    part: &super::part_name(slice),
                };
                states::invalid(ui, cx.theme, &invalid);
                None
            }
            Some(Ok(frames)) => Some(frames),
            None => None,
        };
        // What the view needs at least over its pane's pinned controls:
        // what stands over the picture (a sprite's notice whole: never
        // clipped to its title), the least picture and its row.
        // A notice is the view's own: the least picture is left to scroll
        // under it, so its pane grows to the whole card, the pane under it
        // yielding.
        let above = ui.cursor().top() - top;
        // Only a part that is made is asked for, so only it can fail. A
        // picture that couldn't be loaded draws no row under it (nothing
        // to zoom), only a caption saying why.
        let failed = made
            .then(|| cx.host.image_failure(&item.key, &part.slot))
            .flatten();
        out.inert = failed.is_some();
        let under = match failed {
            Some(_) => CAPTION_UNDER,
            None => under_row(ui, cx),
        };
        let picture = if ui.cursor().top() > noticed {
            0.0
        } else {
            MIN_FILLED + under
        };
        crate::view::keep_least_height(ui, cx, above + picture);
        let whole = if picture == 0.0 { above } else { 0.0 };
        crate::view::keep_whole_height(ui, cx, whole);
        let missing = match (made, &failed) {
            (false, _) => NO_PICTURE,
            (true, Some(_)) => COULDNT_LOAD,
            (true, None) => LOADING,
        };
        let label = format!("{} ({})", crate::views::item_title(item), file_name(part));
        let (response, viewport) = show_picture(
            ui,
            cx,
            (texture, size),
            flow::view_of(state),
            &label,
            (missing, failed.is_none()),
        );
        // Under the title, the worker's own words for why.
        if let Some(why) = &failed {
            crate::media::frames::caption(ui, cx.theme, why);
        }
        let sized = |item: &str, slot: &str| cx.host.image_size(item, slot).or(size);
        let sheet = Sheet::of(item, &sized)
            .and_then(Result::ok)
            .filter(|sheet| sheet.slot == part.slot);
        let cut = sheet.as_ref().and_then(tile_cells);
        if let Some(viewport) = &viewport {
            if let Some((key, states)) = &frames {
                draw_frames(ui, cx, viewport, states, state, key);
                let painting = cx.needs.paint && tool(state) != "select";
                let at = response.interact_pointer_pos();
                if let Some(at) = at.filter(|_| response.clicked() && !painting)
                    && let Some(pick) = cell_at(states, viewport.pixel(at))
                {
                    crate::view::pick_frame(state, key, &pick);
                }
            }
            if let Some((tile, cells)) = &cut {
                draw_cells(ui, cx, viewport, *tile);
                // The picked tile of the sheet (a gallery's pick), ringed.
                let at = crate::view::picked(state, &item.key).min(cells.len() - 1);
                let [left, top, right, bottom] = cells[at].map(f64::from);
                let [w, h] = viewport.size.map(f64::from);
                let ring = Rect::from_min_max(
                    viewport.to_screen([left * w, top * h]),
                    viewport.to_screen([right * w, bottom * h]),
                );
                ui.painter().with_clip_rect(viewport.well).rect_stroke(
                    ring,
                    0.0,
                    Stroke::new(2.0, cx.theme.accent),
                    egui::StrokeKind::Outside,
                );
            }
            if let Some(region) = cx.region {
                draw_region(ui, cx, viewport, region);
            }
            gesture(ui, cx, &response, viewport, state, &mut out);
        }
        navigate(ui, cx, &response, &mut out);
        let readout = size.map(|[w, h]| {
            let mut readout = format!("{w} x {h} px");
            if let Some(([tw, th], cells)) = &cut {
                readout.push_str(&format!(", {} tiles of {tw} x {th}", cells.len()));
            }
            if let Some(Picture::NotItsGrid(_)) = sheet.as_ref().map(|sheet| &sheet.picture) {
                let (gw, gh) = sheet.as_ref().map_or((0, 0), |sheet| sheet.spec.size());
                readout.push_str(&format!(", not its spec's {gw} x {gh} grid"));
            }
            if let Some((n, of)) = place {
                readout.push_str(&format!(", {n} of {of}"));
            }
            readout
        });
        if failed.is_none() {
            controls_row(ui, cx, (readout, response.rect.bottom()), &mut out);
        }
        out
    }
}

/// The badges over `item`'s picture `part`: its file changed outside
/// ([`SliceItem::changed_outside`]), its unsaved edits; each with its
/// color.
fn badges(cx: &ViewCx<'_>, item: &SliceItem, part: &SlicePart) -> Vec<(String, Color32)> {
    let layers = part
        .working
        .as_ref()
        .map_or(0, |working| working.layers.len());
    let mut badges = Vec::new();
    if item.changed_outside(part) {
        badges.push((STALE.to_owned(), cx.theme.warn));
    }
    let text = match layers {
        0 => None,
        1 => Some("Unsaved edits: 1 layer".to_owned()),
        n => Some(format!("Unsaved edits: {n} layers")),
    };
    badges.extend(text.map(|text| (text, cx.theme.info)));
    badges
}

/// The side of a file's thumbnail in the row of a slot's files.
pub const FILE_THUMB: f32 = 32.0;

/// For a slot that holds several pictures, a row of them to pick which
/// one the canvas shows (kept as `file` in its view state), the one shown
/// ringed, `badges` after them; its place in the slot and how many there
/// are. `None` for a slot of one picture.
fn files(
    ui: &mut Ui,
    cx: &ViewCx<'_>,
    slice: &ModelSlice,
    shown: &SlicePart,
    state: &mut ComponentState,
    badges: &[(String, Color32)],
) -> Option<(usize, usize)> {
    let ModelSlice::Asset { item, slot } = slice else {
        return None;
    };
    let pictures = item.pictures(slot);
    if pictures.len() < 2 {
        return None;
    }
    let mut picked = None;
    ui.horizontal_wrapped(|ui| {
        for (at, (address, part)) in pictures.iter().enumerate() {
            let (rect, press) =
                ui.allocate_exact_size(vec2(FILE_THUMB, FILE_THUMB), Sense::click());
            ui.painter().rect_filled(rect, 4.0, cx.theme.inset);
            // Only a file that is made is asked for.
            let made = is_made(part);
            let texture = made
                .then(|| cx.host.image(&item.key, address, FILE_THUMB as u32 * 2))
                .flatten();
            if let Some(texture) = texture {
                let full = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                // At its own shape in the square, never stretched to it.
                let shape = picture_size(ui, cx, &item.key, address, Some(texture))
                    .map_or(1.0, |[w, h]| aspect(vec2(w as f32, h as f32)));
                ui.painter()
                    .image(texture, contained(shape, rect), full, Color32::WHITE);
            } else if made && cx.host.image_failure(&item.key, address).is_some() {
                ui.painter().text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    "!",
                    cx.theme.font(cx.theme.body_size),
                    cx.theme.warn,
                );
            }
            let on = *address == shown.slot;
            let stroke = match on {
                true => Stroke::new(2.0, cx.theme.accent),
                false => Stroke::new(1.0, cx.theme.hairline),
            };
            ui.painter()
                .rect_stroke(rect, 4.0, stroke, egui::StrokeKind::Outside);
            let name = file_name(part).to_owned();
            press.widget_info(move || {
                egui::WidgetInfo::selected(egui::Role::Button, true, on, &name)
            });
            if press.clicked() {
                picked = Some(at);
            }
        }
        for (text, color) in badges {
            badge(ui, cx.theme, text, *color);
        }
    });
    if let Some(at) = picked {
        crate::view::pick(state, &item.key, at);
    }
    let at = pictures
        .iter()
        .position(|(address, _)| *address == shown.slot)
        .unwrap_or(0);
    Some((at + 1, pictures.len()))
}

/// When `part` of `item`, `size` big, is the sheet its slot's JSON index
/// names, the key its picks are shared by ([`crate::view::frame_key`])
/// and the states its index cuts it into, read by its spec
/// ([`sprite_states`]); the index's problems when it doesn't hold to it.
type Cells = Result<(String, Vec<SheetState>), Vec<panel_spec::contract::ContractError>>;

fn sheet_cells(item: &SliceItem, part: &SlicePart, size: Option<[u32; 2]>) -> Option<Cells> {
    let (slot, _) = split_slot(&part.slot);
    let sheet = item.sheet(slot)?;
    if sheet.path != part.path {
        return None;
    }
    let key = crate::view::frame_key(&item.key, slot);
    sprite_states(item, slot, size).map(|states| states.map(|states| (key, states)))
}

/// A tile sheet's tile size and its tiles' cells, as fractions of the
/// picture (`[left, top, right, bottom]`); none when the picture is not
/// exactly its spec's grid, so not cut.
fn tile_cells(sheet: &Sheet) -> Option<([u32; 2], Vec<[f32; 4]>)> {
    let cells: Vec<[f32; 4]> = (0..sheet.spec.tiles.len())
        .filter_map(|at| sheet.uv(at))
        .map(|uv| [uv.min.x, uv.min.y, uv.max.x, uv.max.y])
        .collect();
    let side = sheet.spec.tile_size;
    (!cells.is_empty()).then_some(([side, side], cells))
}

/// The state and frame whose cell holds `pixel`, the first that does.
fn cell_at(states: &[SheetState], [x, y]: [i64; 2]) -> Option<FramePick> {
    states.iter().find_map(|state| {
        let frame = state.cells.iter().position(|[left, top, w, h]| {
            let (left, top) = (i64::from(*left), i64::from(*top));
            (left..left + i64::from(*w)).contains(&x) && (top..top + i64::from(*h)).contains(&y)
        })?;
        Some(FramePick {
            state: state.name.clone(),
            frame: Some(frame),
        })
    })
}

/// How wide the picked frame's outline is on a sheet: a step past its
/// state's ring, so it stands out without a fill.
const PICKED_WIDTH: f32 = 3.0;

/// How much of the accent tints the picked frame: barely, so its art
/// reads as it is.
const PICKED_TINT: f32 = 0.06;

/// Outline each frame's cell of an animated part's sheet over it: the
/// state picked of the part (`key`) ringed in the accent, its picked frame
/// outlined wider and barely tinted (never washed over, which hid the
/// art), the others faint.
fn draw_frames(
    ui: &Ui,
    cx: &ViewCx<'_>,
    viewport: &Viewport,
    states: &[SheetState],
    state: &ComponentState,
    key: &str,
) {
    let painter = ui.painter().with_clip_rect(viewport.well);
    let picked = crate::view::frame_picked(state, key);
    let faint = Stroke::new(1.0, cx.theme.accent.gamma_multiply(0.35));
    let ring = Stroke::new(2.0, cx.theme.accent);
    let chosen = Stroke::new(PICKED_WIDTH, cx.theme.accent);
    for sheet_state in states {
        let on = picked
            .as_ref()
            .filter(|pick| pick.state == sheet_state.name);
        for (n, [x, y, w, h]) in sheet_state.cells.iter().enumerate() {
            let [x, y, w, h] = [x, y, w, h].map(|v| f64::from(*v));
            let rect = Rect::from_min_max(
                viewport.to_screen([x, y]),
                viewport.to_screen([x + w, y + h]),
            );
            let stroke = match on {
                Some(pick) if pick.frame == Some(n) => {
                    painter.rect_filled(rect, 0.0, cx.theme.accent.gamma_multiply(PICKED_TINT));
                    chosen
                }
                Some(_) => ring,
                None => faint,
            };
            painter.rect_stroke(rect, 0.0, stroke, egui::StrokeKind::Inside);
        }
    }
}

/// Draw the lines between a tile sheet's `tile`-sized cells over the
/// picture.
fn draw_cells(ui: &Ui, cx: &ViewCx<'_>, viewport: &Viewport, tile: [u32; 2]) {
    let painter = ui.painter().with_clip_rect(viewport.well);
    let stroke = Stroke::new(1.0, cx.theme.accent.gamma_multiply(0.5));
    let [w, h] = viewport.size.map(f64::from);
    let [tw, th] = tile.map(f64::from);
    let mut x = tw;
    while x < w {
        painter.line_segment(
            [viewport.to_screen([x, 0.0]), viewport.to_screen([x, h])],
            stroke,
        );
        x += tw;
    }
    let mut y = th;
    while y < h {
        painter.line_segment(
            [viewport.to_screen([0.0, y]), viewport.to_screen([w, y])],
            stroke,
        );
        y += th;
    }
}

#[cfg(test)]
mod tests;
