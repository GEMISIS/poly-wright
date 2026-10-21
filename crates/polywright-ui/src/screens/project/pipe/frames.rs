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
//! - **GPU frames:** a frame whose layout names a GPU profile is in the
//!   texture the host registered with the renderer ([`GpuTexture`]), which
//!   is handed over as it is. A view that falls back to `file` is mirrored
//!   from its board again, whole. Snapshots read the texture back on a
//!   thread of their own. When a GPU view closes, its last frame is read
//!   back the same way and mirrored as pixels, so the renderer keeps it in
//!   a texture of its own; only then does the mirror let go of the host's
//!   registration.
//! - **Presented:** once a panel is drawn, each frame handed to it is
//!   reported on screen ([`LiveFrames::finish`]), so the app hears `shown`.
//! - **Fast path:** input from a view whose input goes nowhere but the app
//!   it shows ([`pipeui_core::compile::Compiled::fast_input`]) goes
//!   straight to that view's session; anything else is left to the engine,
//!   so each event takes exactly one path. `visible` always goes straight
//!   to [`LiveView::set_visible`], where the command's `hidden` policy is.
//! - **Reserved:** the window's own menu shortcuts never reach an app.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, OnceLock};

use eframe::egui::{ColorImage, Context, KeyboardShortcut, TextureId};
use pipeui_core::wellknown::SurfaceInput;
use pipeui_egui::{CpuImage, Damage, Frame, FrameHost, FrameImage};
use pipeui_surface::{Arrived, Canvas, FrameReady, GpuTexture, LiveView, SurfaceRegistry};

/// The profile whose frames are on the board.
const FILE: &str = "file";

/// A readback's answer, once there is one.
type Answer = Arc<OnceLock<Result<Canvas, String>>>;

/// Answers a readback that never did, as it is dropped: a thread that
/// couldn't start, or one that stopped short.
struct Unanswered(Answer);

impl Drop for Unanswered {
    fn drop(&mut self) {
        let _ = self.0.set(Err("the readback didn't finish".to_owned()));
    }
}

/// A readback in flight, on a thread of its own: polled, never waited on.
#[derive(Debug)]
struct Reading(Answer);

impl Reading {
    /// Read `texture` back.
    fn start(texture: &GpuTexture) -> Self {
        let answer = Answer::default();
        let (unanswered, readback) = (
            Unanswered(Arc::clone(&answer)),
            Arc::clone(&texture.readback),
        );
        let thread = std::thread::Builder::new().name("pipeui-readback".to_owned());
        let _started = thread.spawn(move || {
            let _ = unanswered.0.set(readback());
        });
        Self(answer)
    }

    /// The pixels, or why there are none; `None` while reading.
    fn poll(&self) -> Option<Result<Canvas, String>> {
        self.0.get().cloned()
    }
}

/// `canvas` as an egui image.
fn image(canvas: &Canvas) -> ColorImage {
    let size = [canvas.width as usize, canvas.height as usize];
    ColorImage::from_rgba_unmultiplied(size, &canvas.rgba)
}

/// Where a view's input may go beside the engine: the window's live views,
/// and the views (of the panel being drawn) wired straight to their app.
#[derive(Clone, Default)]
pub(crate) struct FastPath {
    /// The window's live views, once the worker sent them.
    registry: Option<Arc<SurfaceRegistry>>,
    /// The `live_view`s whose input may go on the fast path.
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
    /// The newest frame's texture, when it came by a GPU profile.
    gpu: Option<GpuTexture>,
    /// A snapshot's readback, in flight.
    snapshot: Option<Reading>,
    /// A closed view's last GPU frame, being read back to keep.
    keeping: Option<Reading>,
    /// Whether these pixels are a closed view's last GPU frame, kept.
    kept: bool,
    /// Whether the pixels were handed to the renderer since they were kept.
    taken: bool,
}

impl Mirror {
    /// Copy `ready`'s pixels from `canvas`: its damage, or all of it for a
    /// whole frame, a new size or the first frame. It becomes `version`.
    fn copy(&mut self, canvas: &Canvas, ready: &FrameReady, version: u64) {
        let size = [canvas.width as usize, canvas.height as usize];
        let rects = ready
            .damage
            .as_ref()
            .filter(|_| self.size == size && self.version > 0 && self.gpu.is_none());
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
        self.gpu = None;
        self.size = size;
        self.base = self.version;
        self.version = version;
        self.dropped = ready.dropped;
        self.unshown = Some(ready.seq);
    }

    /// Show `ready`, a GPU frame in `texture`. It becomes `version`.
    fn texture(&mut self, texture: GpuTexture, ready: &FrameReady, version: u64) {
        self.size = texture.size.map(|side| side as usize);
        self.gpu = Some(texture);
        self.damage.clear();
        self.base = self.version;
        self.version = version;
        self.dropped = ready.dropped;
        self.unshown = Some(ready.seq);
    }

    /// A closed view's mirror: whether to keep it, asking `egui` to draw
    /// again while there is more to do. A GPU frame is read back first and
    /// becomes these pixels, as the next of `versions`; the mirror goes
    /// once the renderer has taken them, or straight away for pixels it
    /// already has.
    fn keep(&mut self, egui: &Context, versions: &mut u64) -> bool {
        let Some(texture) = &self.gpu else {
            return self.kept && !self.taken;
        };
        let reading = self.keeping.get_or_insert_with(|| Reading::start(texture));
        let canvas = reading.poll().transpose().map_err(drop);
        if let Ok(Some(canvas)) = &canvas {
            *versions += 1;
            self.size = [canvas.width as usize, canvas.height as usize];
            self.rgba.clone_from(&canvas.rgba);
            self.damage.clear();
            (self.base, self.version) = (self.version, *versions);
            (self.gpu, self.keeping, self.kept, self.taken) = (None, None, true, false);
        }
        egui.request_repaint();
        canvas.is_ok()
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
            let (egui, versions) = (&self.egui, &mut self.versions);
            self.mirrors
                .retain(|surface, mirror| open.contains(surface) || mirror.keep(egui, versions));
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

    /// Bring `surface`'s mirror up to its newest frame, if the registry,
    /// the board and the texture are free; else ask to draw again.
    fn refresh(&mut self, surface: &str) {
        let Some(live) = self.fast.live(surface) else {
            return;
        };
        let (Some(canvas), Some(texture)) = (live.board().try_lock(), live.texture()) else {
            self.egui.request_repaint();
            return;
        };
        if let Some(ready) = live.take_frame() {
            self.versions += 1;
            let mirror = self.mirrors.entry(surface.to_owned()).or_default();
            match texture.filter(|_| ready.layout.profile != FILE) {
                Some(texture) => mirror.texture(texture, &ready, self.versions),
                None => mirror.copy(&canvas, &ready, self.versions),
            }
        }
    }
}

impl FrameHost for LiveFrames {
    fn frame(&mut self, surface: &str) -> Option<Frame<'_>> {
        self.refresh(surface);
        let mirror = self.mirrors.get_mut(surface)?;
        mirror.handed = true;
        let image = match &mirror.gpu {
            Some(texture) => FrameImage::Texture(TextureId::User(texture.id)),
            None => {
                mirror.taken = true;
                FrameImage::Cpu(CpuImage {
                    rgba: &mirror.rgba,
                    stride: mirror.size[0] * 4,
                    base: mirror.base,
                    damage: &mirror.damage,
                })
            }
        };
        Some(Frame {
            size: mirror.size,
            version: mirror.version,
            dropped: mirror.dropped,
            image,
        })
    }

    fn input(&mut self, view: &str, surface: &str, event: &SurfaceInput) -> bool {
        self.fast.deliver(view, surface, event)
    }

    /// A CPU frame's pixels at once; a GPU frame's once its readback,
    /// started by the first ask, is done.
    fn readback(&mut self, surface: &str) -> Option<ColorImage> {
        let mirror = self.mirrors.get_mut(surface)?;
        let Some(texture) = &mirror.gpu else {
            return Some(ColorImage::from_rgba_unmultiplied(
                mirror.size,
                &mirror.rgba,
            ));
        };
        let reading = mirror
            .snapshot
            .get_or_insert_with(|| Reading::start(texture));
        let done = reading.poll()?;
        mirror.snapshot = None;
        done.ok().map(|canvas| image(&canvas))
    }

    fn reserved(&self) -> &[KeyboardShortcut] {
        &self.reserved
    }
}

#[cfg(test)]
mod tests;
