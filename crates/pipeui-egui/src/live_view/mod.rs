//! The `live_view` element: a live app's frames, placed as `fit` asks in a
//! box with a 1px "live app" outline, under a strip with the app's title
//! and status, and the user's input sent back in frame pixels.
//!
//! ```text
//!   my-sketch                        60 fps ● Live
//! ┌────────────────────────────────────────────────┐
//! │░░░░░░░░┌──────────────────────────────┐░░░░░░░░│
//! │░░░░░░░░│        the app's frame       │░░░░░░░░│
//! │░░░░░░░░└──────────────────────────────┘░░░░░░░░│
//! └────────────────────────────────────────────────┘
//! ```
//!
//! - **Frames** come through [`crate::RenderHost::frames`] for the `src`
//!   descriptor's surface: CPU pixels are uploaded (only what changed),
//!   a GPU texture is drawn as it is. Before `live` the box shows the
//!   `placeholder` and the status; once `ended` the last frame stays,
//!   dimmed. A value of the wrong shape shows an error strip.
//! - **Input** (while the app is connected, and `interactive`): the
//!   pointer and wheel over the frame, mapped into frame pixels, and keys
//!   and text while the view has focus (a click, or hover with `focus_on:
//!   hover`), all but PolyWright's reserved shortcuts. Each message goes to
//!   the host's fast path first, else out on `input`.
//! - **Visibility:** each draw records the pass it was seen in (drawn, on
//!   screen, not clipped away). After every pass [`sweep`] tells the app
//!   `visible: false` for each view that wasn't seen in it, whatever hid it
//!   (a tab, a fold, a split dragged shut), and the next draw that sees it
//!   says `visible: true`. A host that stops drawing a whole panel calls
//!   [`crate::PanelView::hidden`] to the same end.
//! - **Ports:** `size` (the box in pixels, or a fixed `resolution`; the
//!   first at once, then 50 ms after the last change), `state` (status,
//!   frames a second, dropped frames), `focus`, and `snapshot` (a PNG of
//!   the frame, on `capture`).

pub(crate) mod fit;
mod input;
pub(crate) mod keys;
pub(crate) mod overlay;
pub(crate) mod snapshot;
pub(crate) mod upload;

use std::time::Duration;

use egui::{Color32, Id, Rect, Role, Sense, TextureOptions, Ui, Vec2, WidgetInfo, vec2};
use pipeui_core::payload::Payload;
use pipeui_core::wellknown::{
    SURFACE_INPUT, SURFACE_SIZE, SURFACE_STATE, SurfaceDescriptor, SurfaceInput, SurfaceSize,
    SurfaceState, SurfaceStatus,
};
use serde_json::{Value, json};

use crate::decode;
use crate::elements::{Cx, El};
use crate::frame::RESERVED;
use crate::theme::Theme;
use fit::Fit;
use input::{Geometry, Pointer};
use snapshot::{Polled, Snapshot};
use upload::{MAX_SIDE, Shown};

/// What an app view with no `placeholder` says before the first frame.
pub const NO_APP: &str = "Nothing is showing yet";
/// What an app view is called when its app names nothing.
pub const UNTITLED: &str = "Live view";
/// The strip above the box.
const HEADER: f32 = 22.0;
/// The error strip's height.
const STRIP: f32 = 24.0;
/// How long `size` waits for the box to settle.
const SETTLE: f64 = 0.05;
/// How long the frame rate is counted over, in seconds.
const RATE_WINDOW: f64 = 1.0;
/// How often a wanted snapshot looks for its pixels.
const SNAPSHOT_RETRY: Duration = Duration::from_millis(100);
/// The longest title shown.
const TITLE_CHARS: usize = 80;

/// Where a view's app is, as it shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Phase {
    /// No descriptor yet.
    Idle,
    /// The run started; the app isn't connected.
    Waiting,
    /// Frames arrive.
    Live,
    /// Connected, no frame for a while.
    Stalled,
    /// The run is over.
    Ended,
}

impl Phase {
    /// The phase of a descriptor's `status`.
    fn of(status: Option<SurfaceStatus>) -> Self {
        match status {
            None => Self::Idle,
            Some(SurfaceStatus::Waiting) => Self::Waiting,
            Some(SurfaceStatus::Live) => Self::Live,
            Some(SurfaceStatus::Stalled) => Self::Stalled,
            Some(SurfaceStatus::Ended) => Self::Ended,
        }
    }

    /// What its badge says.
    pub(crate) fn word(self) -> &'static str {
        match self {
            Self::Idle => "Not running",
            Self::Waiting => "Waiting",
            Self::Live => "Live",
            Self::Stalled => "Stalled",
            Self::Ended => "Ended",
        }
    }

    /// What the box says while it has no frame to show.
    pub(crate) fn detail(self) -> Option<&'static str> {
        match self {
            Self::Idle => None,
            Self::Waiting => Some("Waiting for the program to connect"),
            Self::Live => Some("Waiting for the first frame"),
            Self::Stalled => Some("The program stopped sending frames"),
            Self::Ended => Some("The program has ended"),
        }
    }

    /// Its badge's colour.
    fn colour(self, theme: &Theme) -> Color32 {
        match self {
            Self::Idle | Self::Ended => theme.text_tertiary,
            Self::Waiting => theme.pending,
            Self::Live => theme.ok,
            Self::Stalled => theme.warn,
        }
    }
}

/// The descriptor on `src`, read.
#[derive(Debug)]
struct View {
    /// The descriptor.
    desc: SurfaceDescriptor,
    /// The title it gives, when it gives one.
    title: Option<String>,
    /// The dropped frames it counts, when it counts them.
    dropped: u64,
}

/// Read `src`: `Ok(None)` before a value arrives, an error saying why for a
/// value that isn't a live view.
fn read(payload: Option<&Payload>) -> Result<Option<View>, String> {
    let Some(payload) = payload else {
        return Ok(None);
    };
    let value: Value = payload.as_json().map_err(|why| why.to_string())?;
    let desc: SurfaceDescriptor =
        serde_json::from_value(value.clone()).map_err(|why| why.to_string())?;
    let title = desc.title.as_deref().map(|title| {
        crate::fit::one_line(title)
            .chars()
            .take(TITLE_CHARS)
            .collect()
    });
    let dropped = value["dropped"].as_u64().unwrap_or_default();
    Ok(Some(View {
        desc,
        title,
        dropped,
    }))
}

/// A `"WxH"` resolution, each side 1 to 8192.
fn resolution(text: Option<&str>) -> Option<(u32, u32)> {
    let (width, height) = text?.split_once('x')?;
    let side = |part: &str| {
        part.parse::<u32>()
            .ok()
            .filter(|side| (1..=MAX_SIDE as u32).contains(side))
    };
    Some((side(width)?, side(height)?))
}

/// One app view's state between frames.
#[derive(Debug, Default)]
pub(crate) struct AppState {
    /// Its node, for emitting.
    node: Option<String>,
    /// The surface it shows.
    surface: Option<String>,
    /// Whether the app is connected (live or stalled).
    connected: bool,
    /// Whether it sends input.
    interactive: bool,
    /// The frame it draws.
    shown: Shown,
    /// When the frame-rate window opened, and the frames seen in it.
    window: (f64, u32),
    /// Frames a second, lately.
    fps: f64,
    /// Dropped frames, as the host counts them.
    dropped: u64,
    /// The last `state` emitted.
    sent_state: Option<SurfaceState>,
    /// The last `size` emitted.
    sent_size: Option<SurfaceSize>,
    /// A changed size waiting to settle, and since when.
    settling: Option<(SurfaceSize, f64)>,
    /// Whether it has keyboard focus, as last told.
    focused: bool,
    /// Whether the app was told it is hidden.
    hidden: bool,
    /// The pass it was last seen in.
    drawn: u64,
    /// The pointer, as the app heard of it.
    pointer: Pointer,
    /// A snapshot in progress.
    snapshot: Snapshot,
}

/// Send `event` to the app: the host's fast path, else the `input` port.
/// Nothing goes while the app isn't connected, and only `visible` (the
/// host's, on the fast path alone) while the view isn't interactive.
fn send(cx: &mut Cx<'_>, app: &AppState, event: SurfaceInput) {
    let visibility = matches!(event, SurfaceInput::Visible { .. });
    if !(app.connected && (app.interactive || visibility)) {
        return;
    }
    let (view, surface) = (
        app.node.as_deref().unwrap_or_default(),
        app.surface.as_deref().unwrap_or_default(),
    );
    let fast = cx
        .host
        .frames()
        .is_some_and(|frames| frames.input(view, surface, &event));
    if !fast && app.interactive {
        let value = serde_json::to_value(&event).unwrap_or_default();
        let payload = Payload::json_as(decode::mime(SURFACE_INPUT), &value);
        cx.emit(app.node.as_deref(), "input", payload);
    }
}

/// Tell the app, and the `focus` port, that focus is now `focused`.
fn set_focus(cx: &mut Cx<'_>, app: &mut AppState, focused: bool) {
    app.focused = focused;
    cx.emit(app.node.as_deref(), "focus", Payload::json(&json!(focused)));
    send(cx, app, SurfaceInput::Focus { focused });
}

/// The view stopped showing: let go of the pointer and focus, and tell the
/// app it is hidden.
fn hide(cx: &mut Cx<'_>, app: &mut AppState) {
    app.hidden = true;
    for event in input::lost(&mut app.pointer) {
        send(cx, app, event);
    }
    if app.focused {
        set_focus(cx, app, false);
    }
    send(cx, app, SurfaceInput::Visible { visible: false });
}

/// After a pass: hide every app view not seen in `pass` (every one, for
/// `None`) that the app still thinks shows.
pub(crate) fn sweep(cx: &mut Cx<'_>, pass: Option<u64>) {
    let unseen: Vec<String> = cx
        .store
        .elements
        .iter()
        .filter(|(_, state)| {
            state
                .app
                .as_ref()
                .is_some_and(|app| !app.hidden && Some(app.drawn) != pass)
        })
        .map(|(key, _)| key.clone())
        .collect();
    for key in unseen {
        let mut app = cx.state(&key).app.take().unwrap_or_default();
        hide(cx, &mut app);
        cx.state(&key).app = Some(app);
    }
}

/// Follow the descriptor: a new surface counts its frames afresh, and an
/// app that just connected hears that it has focus, or is hidden.
fn adopt(cx: &mut Cx<'_>, app: &mut AppState, view: Option<&View>, now: f64) {
    if let Some(view) = view
        && app.surface.as_deref() != Some(view.desc.surface.as_str())
    {
        app.surface = Some(view.desc.surface.clone());
        app.shown.version = None;
        app.window = (now, 0);
    }
    let status = view.map(|view| view.desc.status);
    let connected = matches!(status, Some(SurfaceStatus::Live | SurfaceStatus::Stalled));
    let joined = connected && !app.connected;
    app.connected = connected;
    if joined && app.focused {
        send(cx, app, SurfaceInput::Focus { focused: true });
    }
    if joined && app.hidden {
        send(cx, app, SurfaceInput::Visible { visible: false });
    }
}

/// Take the surface's newest frame from the host; why it can't be shown,
/// when it can't.
fn take_frame(ui: &Ui, cx: &mut Cx<'_>, app: &mut AppState, fit: Fit) -> Option<String> {
    let surface = app.surface.as_deref()?;
    let frame = cx.host.frames()?.frame(surface)?;
    app.dropped = frame.dropped;
    let options = match fit {
        Fit::Pixel => TextureOptions::NEAREST,
        _ => TextureOptions::LINEAR,
    };
    match app.shown.take(ui.ctx(), &frame, options) {
        Ok(new) => {
            app.window.1 += u32::from(new);
            None
        }
        Err(why) => Some(why),
    }
}

/// Offer the box's size in pixels (or the fixed `resolution`) on `size`:
/// the first at once, a change once it has held for [`SETTLE`].
fn offer(ui: &Ui, cx: &mut Cx<'_>, app: &mut AppState, el: &El<'_>, content: Rect, now: f64) {
    let scale = ui.ctx().pixels_per_point();
    let side = |points: f32| (points * scale).round().max(1.0) as u32;
    let (width, height) =
        resolution(el.str("resolution")).unwrap_or((side(content.width()), side(content.height())));
    let size = SurfaceSize {
        width,
        height,
        scale: f64::from(scale),
    };
    if app.sent_size == Some(size) {
        app.settling = None;
        return;
    }
    let since = match app.settling {
        Some((settling, since)) if settling == size => since,
        _ if app.sent_size.is_none() => now - SETTLE,
        _ => now,
    };
    if now - since >= SETTLE {
        app.sent_size = Some(size);
        app.settling = None;
        let value = serde_json::to_value(size).unwrap_or_default();
        let payload = Payload::json_as(decode::mime(SURFACE_SIZE), &value);
        cx.emit(app.node.as_deref(), "size", payload);
    } else {
        app.settling = Some((size, since));
        let wait = SETTLE - (now - since);
        ui.ctx()
            .request_repaint_after(Duration::from_secs_f64(wait));
    }
}

/// Count the frame rate and emit `state` when it changed.
fn report(ui: &Ui, cx: &mut Cx<'_>, app: &mut AppState, view: &View, now: f64) {
    let phase = Phase::of(Some(view.desc.status));
    let (opened, frames) = app.window;
    if now - opened >= RATE_WINDOW {
        let rate = f64::from(frames) / (now - opened);
        app.fps = (rate * 10.0).round() / 10.0;
        app.window = (now, 0);
    }
    if phase == Phase::Live {
        ui.ctx()
            .request_repaint_after(Duration::from_secs_f64(RATE_WINDOW));
    } else {
        app.fps = 0.0;
    }
    let state = SurfaceState {
        status: view.desc.status,
        fps: app.fps,
        dropped: view.dropped.max(app.dropped),
        profile: view.desc.profile,
        width: view.desc.width,
        height: view.desc.height,
    };
    if app.sent_state.as_ref() != Some(&state) {
        let value = serde_json::to_value(&state).unwrap_or_default();
        let payload = Payload::json_as(decode::mime(SURFACE_STATE), &value);
        cx.emit(app.node.as_deref(), "state", payload);
        app.sent_state = Some(state);
    }
}

/// The parts of the element's rect: the strip above, the error strip (when
/// there is a problem), and the box.
fn layout(rect: Rect, problem: bool) -> (Rect, Option<Rect>, Rect) {
    let (header, rest) = rect.split_top_bottom_at_y(rect.top() + HEADER);
    if !problem {
        return (header, None, rest.shrink(1.0));
    }
    let (strip, rest) = rest.split_top_bottom_at_y(rest.top() + STRIP);
    let content = rest.with_min_y((rest.top() + 4.0).min(rest.bottom()));
    (header, Some(strip), content.shrink(1.0))
}

/// The user's input to the app, and focus: what `focus_on` and the
/// pointer say.
fn interact(
    ui: &mut Ui,
    cx: &mut Cx<'_>,
    app: &mut AppState,
    el: &El<'_>,
    id: Id,
    geo: Option<Geometry>,
) {
    let layer = ui.layer_id();
    let ctx = ui.ctx().clone();
    let mine = move |pos| ctx.layer_id_at(pos).is_none_or(|top| top == layer);
    let pointed = geo.map(|geo| input::pointer(ui, &mut app.pointer, &geo, &mine));
    let pointed = pointed.unwrap_or_default();
    for event in pointed.events {
        send(cx, app, event);
    }
    let hover = el.str("focus_on") == Some("hover");
    let wants = match (hover, pointed.pressed) {
        (true, _) => Some(app.pointer.inside),
        (false, pressed) => pressed,
    };
    match wants {
        Some(true) => ui.memory_mut(|memory| memory.request_focus(id)),
        Some(false) => ui.memory_mut(|memory| memory.surrender_focus(id)),
        None => {}
    }
    if app.pointer.inside {
        ui.input_mut(|input| input.smooth_scroll_delta = Vec2::ZERO);
    }
    if ui.memory(|memory| memory.has_focus(id)) {
        let filter = egui::EventFilter {
            tab: false,
            horizontal_arrows: true,
            vertical_arrows: true,
            escape: true,
        };
        ui.memory_mut(|memory| memory.set_focus_lock_filter(id, filter));
        let mut reserved = RESERVED.to_vec();
        if let Some(frames) = cx.host.frames() {
            reserved.extend_from_slice(frames.reserved());
        }
        for event in input::keyboard(ui, &reserved) {
            send(cx, app, event);
        }
    }
}

/// Draw an app view: see the module docs.
pub(crate) fn live_view(ui: &mut Ui, el: &El<'_>, cx: &mut Cx<'_>) {
    let theme = cx.host.theme().clone();
    let height = crate::media::surface_height(ui, el);
    let (_, rect) = ui.allocate_space(vec2(ui.available_width(), height));
    let mut app = cx.state(el.key).app.take().unwrap_or_default();
    app.node = el.node.map(str::to_owned);
    app.interactive = el.bool("interactive", true);
    let inbox = el
        .node
        .and_then(|node| cx.store.inbox.remove(node))
        .unwrap_or_default();
    let (pass, now) = (ui.ctx().cumulative_pass_nr(), ui.input(|input| input.time));
    let read = read(cx.value(el.node, "src"));
    let view = read.as_ref().ok().and_then(Option::as_ref);
    adopt(cx, &mut app, view, now);
    let fit = Fit::parse(el.str("fit"));
    let bad_frame = take_frame(ui, cx, &mut app, fit);
    let problem = match &read {
        Err(why) => Some(format!("This view's src isn't a live view: {why}")),
        Ok(_) => bad_frame,
    };
    let (header, strip, content) = layout(rect, problem.is_some());
    let phase = Phase::of(view.map(|view| view.desc.status));
    let title = view
        .and_then(|view| {
            view.title
                .clone()
                .or_else(|| Some(view.desc.producer.clone()))
        })
        .filter(|title| !title.is_empty())
        .unwrap_or_else(|| UNTITLED.to_owned());
    let id = el.id().with("app");
    let sense = if app.interactive {
        Sense::click_and_drag()
    } else {
        Sense::hover()
    };
    let response = ui.interact(content, id, sense);
    let label = format!("{title}: {}", phase.word());
    response.widget_info(move || WidgetInfo::labeled(Role::Application, true, label.clone()));
    let ppp = ui.ctx().pixels_per_point();
    let size = app.shown.texture.map(|(_, size)| size).or_else(|| {
        view.filter(|view| view.desc.width > 0 && view.desc.height > 0)
            .map(|view| vec2(view.desc.width as f32, view.desc.height as f32))
    });
    let geo = size.map(|size| Geometry {
        content,
        dest: fit::place(fit, size, content, ppp),
        size,
    });
    let seen = ui.is_rect_visible(content) && content.width() >= 1.0 && content.height() >= 1.0;
    if seen {
        app.drawn = pass;
        if app.hidden {
            app.hidden = false;
            send(cx, &app, SurfaceInput::Visible { visible: true });
        }
    }
    for (port, _) in inbox {
        match port.as_str() {
            "focus" if app.interactive => ui.memory_mut(|memory| memory.request_focus(id)),
            "capture" => app.snapshot = Snapshot::Wanted,
            _ => {}
        }
    }
    if seen && app.interactive {
        interact(ui, cx, &mut app, el, id, geo);
        offer(ui, cx, &mut app, el, content, now);
    }
    let focused = ui.memory(|memory| memory.has_focus(id));
    if focused != app.focused {
        set_focus(cx, &mut app, focused);
    }
    if let Some(view) = view {
        report(ui, cx, &mut app, view, now);
    }
    let surface = app.surface.clone().unwrap_or_default();
    match app.snapshot.poll(cx.host.frames(), &surface) {
        Polled::Done(png) => {
            let payload = Payload::new(decode::mime("image/png"), png.into());
            cx.emit(el.node, "snapshot", payload);
        }
        Polled::Busy => ui.ctx().request_repaint_after(SNAPSHOT_RETRY),
        Polled::Idle => {}
    }
    let rate = (phase == Phase::Live && app.fps > 0.0).then_some(app.fps);
    let badge_colour = match view.and_then(|view| view.desc.error.as_ref()) {
        Some(_) => theme.error,
        None => phase.colour(&theme),
    };
    overlay::header(
        ui,
        &theme,
        header,
        &title,
        (phase.word(), badge_colour, rate),
    );
    if let (Some(strip), Some(problem)) = (strip, &problem) {
        overlay::strip(ui, &theme, strip, problem);
    }
    overlay::well(ui, &theme, content);
    let error = view
        .and_then(|view| view.desc.error.as_ref())
        .map(|error| (error.message.clone(), theme.error));
    match (app.shown.texture, geo) {
        (Some((texture, _)), Some(geo)) if phase != Phase::Idle => {
            let ended = phase == Phase::Ended;
            let tint = if ended {
                overlay::DIMMED
            } else {
                Color32::WHITE
            };
            overlay::frame(ui, content, texture, geo.dest, tint);
            if ended {
                let lines: Vec<_> = phase
                    .detail()
                    .map(|detail| (detail.to_owned(), theme.text))
                    .into_iter()
                    .chain(error)
                    .collect();
                overlay::note(ui, &theme, id.with("note"), content, &lines);
            }
        }
        _ => {
            let placeholder = el.str("placeholder").unwrap_or(NO_APP).to_owned();
            let detail = phase
                .detail()
                .map(|detail| (detail.to_owned(), theme.text_tertiary));
            let lines: Vec<_> = std::iter::once((placeholder, theme.text_secondary))
                .chain(detail)
                .chain(error)
                .collect();
            overlay::note(ui, &theme, id.with("note"), content, &lines);
        }
    }
    overlay::outline(ui, &theme, content, app.focused);
    cx.state(el.key).app = Some(app);
}
