//! Live app views in the project window: pipeui-egui's [`FrameHost`] over
//! the worker's [`SurfaceRegistry`] ([`LiveFrames`]), and the fast path it
//! sends input on ([`FastPath`]).
//!
//! - **Frames** (the `file` profile): a surface's newest frame is copied,
//!   only what changed, from its board into a mirror the renderer borrows.
//!   The board's canvas is RGBA already (the hub swizzles BGRA as it reads
//!   the app's file), so the copy is plain. The board is only ever
//!   `try_lock`ed: while the hub writes it the last mirrored frame shows,
//!   and the window draws again to look.
//! - **Presented:** once a panel is drawn, each frame handed to it is
//!   reported on screen ([`LiveFrames::finish`]), so the app hears `shown`.
//! - **Fast path:** input from a view whose input goes nowhere but the app
//!   it shows ([`pipeui_core::compile::Compiled::fast_input`]) goes
//!   straight to that view's session; anything else is left to the engine,
//!   so each event takes exactly one path. `visible` always goes straight
//!   to [`LiveView::set_visible`], where the command's `hidden` policy is.
//! - **Reserved:** the window's own menu shortcuts never reach an app.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use eframe::egui::{ColorImage, Context, KeyboardShortcut};
use pipeui_core::wellknown::SurfaceInput;
use pipeui_egui::{CpuImage, Damage, Frame, FrameHost, FrameImage};
use pipeui_surface::{Arrived, Canvas, FrameReady, LiveView, SurfaceRegistry};

/// Where a view's input may go beside the engine: the window's live views,
/// and the views (of the panel being drawn) wired straight to their app.
#[derive(Clone, Default)]
pub(crate) struct FastPath {
    /// The window's live views, once the worker sent them.
    registry: Option<Arc<SurfaceRegistry>>,
    /// The `app_view`s whose input may go on the fast path.
    views: BTreeSet<String>,
}

impl FastPath {
    /// The live view `surface`, when it is open and the registry free.
    fn live(&self, surface: &str) -> Option<Arc<LiveView>> {
        self.registry.as_ref()?.get(surface)
    }

    /// Deliver `event` from `view` to `surface`'s app; `false` leaves it to
    /// the engine.
    fn deliver(&self, view: &str, surface: &str, event: &SurfaceInput) -> bool {
        let Some(live) = self.live(surface) else {
            return false;
        };
        let value = serde_json::to_value(event).unwrap_or_default();
        match Arrived::parse(&value) {
            Ok(Arrived::Visible(visible)) => live.set_visible(visible),
            Ok(Arrived::Input(input)) if self.views.contains(view) => {
                live.post_input(vec![input]);
            }
            _ => return false,
        }
        true
    }
}

impl FrameHost for FastPath {
    /// A panel that isn't drawn shows no frames.
    fn frame(&mut self, _surface: &str) -> Option<Frame<'_>> {
        None
    }

    fn input(&mut self, view: &str, surface: &str, event: &SurfaceInput) -> bool {
        self.deliver(view, surface, event)
    }
}

/// One surface's frame, as the renderer borrows it.
#[derive(Debug, Default)]
struct Mirror {
    /// Its size in pixels.
    size: [usize; 2],
    /// Its pixels, RGBA, rows packed.
    rgba: Vec<u8>,
    /// Its version, unique across the window's mirrors; 0 before the
    /// first frame.
    version: u64,
    /// The version its damage counts from.
    base: u64,
    /// What changed since `base`; empty for all of it.
    damage: Vec<Damage>,
    /// Frames dropped, as the host counts them.
    dropped: u64,
    /// The newest frame copied, not yet reported on screen.
    unshown: Option<u64>,
    /// Whether it was handed to the renderer since the last report.
    handed: bool,
}

impl Mirror {
    /// Copy `ready`'s pixels from `canvas`: its damage, or all of it for a
    /// whole frame, a new size or the first frame. It becomes `version`.
    fn copy(&mut self, canvas: &Canvas, ready: &FrameReady, version: u64) {
        let size = [canvas.width as usize, canvas.height as usize];
        let rects = ready
            .damage
            .as_ref()
            .filter(|_| self.size == size && self.version > 0);
        self.damage = match rects {
            Some(rects) => {
                let row = size[0] * 4;
                for rect in rects {
                    let (x, w) = (rect.x as usize * 4, rect.w as usize * 4);
                    for y in rect.y as usize..(rect.y + rect.h) as usize {
                        let span = y * row + x..y * row + x + w;
                        let from = canvas.rgba.get(span.clone()).unwrap_or_default();
                        let to = self.rgba.get_mut(span).unwrap_or_default();
                        to.iter_mut().zip(from).for_each(|(to, from)| *to = *from);
                    }
                }
                let damage = |r: &pipeui_surface::proto::Rect| {
                    [r.x, r.y, r.w, r.h].map(|side| side as usize)
                };
                rects.iter().map(damage).collect()
            }
            None => {
                self.rgba.clone_from(&canvas.rgba);
                Vec::new()
            }
        };
        self.size = size;
        self.base = self.version;
        self.version = version;
        self.dropped = ready.dropped;
        self.unshown = Some(ready.seq);
    }
}

/// The project window's live app views, kept between frames: each
/// surface's frame mirrored by damage, frames reported on screen, the fast
/// path and the reserved shortcuts.
#[derive(Default)]
pub struct LiveFrames {
    /// The fast path, for the panel being drawn.
    fast: FastPath,
    /// Each surface's frame.
    mirrors: BTreeMap<String, Mirror>,
    /// The last version given out.
    versions: u64,
    /// The window's menu shortcuts.
    reserved: Vec<KeyboardShortcut>,
    /// The window, to draw again while a board is busy.
    egui: Context,
}

impl LiveFrames {
    /// The worker's live views now: `registry`. Mirrors of views that
    /// closed are let go (their last frame stays in the renderer's own
    /// texture).
    pub fn set_registry(&mut self, registry: Option<Arc<SurfaceRegistry>>) {
        let open = registry
            .as_ref()
            .and_then(|registry| registry.try_surfaces());
        if let Some(open) = open {
            self.mirrors.retain(|surface, _| open.contains(surface));
        }
        self.fast.registry = registry;
    }

    /// Keep these shortcuts, the window's menus', from every app.
    pub(crate) fn set_reserved(&mut self, reserved: Vec<KeyboardShortcut>) {
        self.reserved = reserved;
    }

    /// A panel whose fast-path views are `views` is about to draw in
    /// `egui`.
    pub fn begin(&mut self, egui: &Context, views: &BTreeSet<String>) {
        self.egui = egui.clone();
        self.fast.views.clone_from(views);
    }

    /// The fast path for a panel whose fast-path views are `views`, owned,
    /// for a panel that stopped drawing.
    pub(crate) fn fast_path(&self, views: &BTreeSet<String>) -> FastPath {
        FastPath {
            registry: self.fast.registry.clone(),
            views: views.clone(),
        }
    }

    /// The panel drew: report each frame it was handed as on screen.
    pub fn finish(&mut self) {
        for (surface, mirror) in &mut self.mirrors {
            let handed = std::mem::take(&mut mirror.handed);
            let seq = mirror.unshown.filter(|_| handed);
            let live = seq.and_then(|_| self.fast.live(surface));
            if let (Some(seq), Some(live)) = (seq, live) {
                mirror.unshown = None;
                live.post_presented(seq);
            }
        }
    }

    /// Bring `surface`'s mirror up to its newest frame, if the registry
    /// and the board are free; else ask to draw again.
    fn refresh(&mut self, surface: &str) {
        let Some(live) = self.fast.live(surface) else {
            return;
        };
        let Some(canvas) = live.board().try_lock() else {
            self.egui.request_repaint();
            return;
        };
        if let Some(ready) = live.take_frame() {
            self.versions += 1;
            let mirror = self.mirrors.entry(surface.to_owned()).or_default();
            mirror.copy(&canvas, &ready, self.versions);
        }
    }
}

impl FrameHost for LiveFrames {
    fn frame(&mut self, surface: &str) -> Option<Frame<'_>> {
        self.refresh(surface);
        let mirror = self.mirrors.get_mut(surface)?;
        mirror.handed = true;
        Some(Frame {
            size: mirror.size,
            version: mirror.version,
            dropped: mirror.dropped,
            image: FrameImage::Cpu(CpuImage {
                rgba: &mirror.rgba,
                stride: mirror.size[0] * 4,
                base: mirror.base,
                damage: &mirror.damage,
            }),
        })
    }

    fn input(&mut self, view: &str, surface: &str, event: &SurfaceInput) -> bool {
        self.fast.deliver(view, surface, event)
    }

    fn readback(&mut self, surface: &str) -> Option<ColorImage> {
        let mirror = self.mirrors.get(surface)?;
        Some(ColorImage::from_rgba_unmultiplied(
            mirror.size,
            &mirror.rgba,
        ))
    }

    fn reserved(&self) -> &[KeyboardShortcut] {
        &self.reserved
    }
}

#[cfg(test)]
mod tests;
