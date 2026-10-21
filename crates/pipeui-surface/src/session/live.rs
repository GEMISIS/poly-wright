//! A connection after `welcome`: slot ownership, seq and generation
//! checks, latest-wins, pacing, hidden holds, regeneration and the GPU
//! backend's fallback to `file`.

use std::time::{Duration, Instant};

use serde_json::Map;

use crate::codec::encode;
use crate::event::{EndReason, ErrorCode, Event, FrameReady, Problem};
use crate::frames::{Backend, FrameStore, Handle};
use crate::model::{Layout, Size};
use crate::proto::{ByeReason, Format, Frame, HostMsg, Rect, Resize};
use crate::session::timers::Throttle;

/// The most damage rectangles a frame may carry.
pub const MAX_DAMAGE: usize = 32;

/// What a session sends and reports, gathered until the driver takes it.
#[derive(Debug, Default)]
pub(crate) struct Outbox {
    /// Bytes for the app.
    pub(crate) bytes: Vec<u8>,
    /// Events for the embedder.
    pub(crate) events: Vec<Event>,
    /// Handles to send, each with the line starting at its offset in
    /// `bytes`.
    pub(crate) handles: Vec<(usize, Vec<Handle>)>,
}

impl Outbox {
    /// Queue `message` for the app.
    pub(crate) fn send(&mut self, message: &HostMsg) {
        self.bytes.extend(encode(message));
    }

    /// Queue `message` for the app, with `handles` attached to its line.
    pub(crate) fn send_with(&mut self, message: &HostMsg, handles: Vec<Handle>) {
        if !handles.is_empty() {
            self.handles.push((self.bytes.len(), handles));
        }
        self.send(message);
    }

    /// Report a problem.
    pub(crate) fn problem(&mut self, code: ErrorCode, message: String, hint: &str) {
        self.events
            .push(Event::Error(Problem::new(code, message, hint)));
    }
}

/// Everything a live connection works with besides its own state.
pub(crate) struct Ctx<'a> {
    /// Where messages and events go.
    pub(crate) out: &'a mut Outbox,
    /// The `file` profile's store.
    pub(crate) store: &'a mut dyn FrameStore,
    /// The embedder's GPU backends.
    pub(crate) backends: &'a mut [Box<dyn Backend>],
    /// The session's last generation, bumped for each new one.
    pub(crate) generation: &'a mut u64,
}

/// A connection must end: why, and the `bye` to send first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Fatal {
    /// Why it ended.
    pub(crate) reason: EndReason,
    /// The `bye` to send first.
    pub(crate) bye: ByeReason,
}

/// One generation's frames, ready to announce.
#[derive(Debug)]
pub(crate) struct Setup {
    /// Their layout.
    pub(crate) layout: Layout,
    /// The backend carrying them, or `None` for `file`.
    pub(crate) backend: Option<usize>,
    /// The frames file, for `file`.
    pub(crate) file: Option<String>,
    /// The backend's extra `welcome` or `resize` fields.
    pub(crate) extra: Map<String, serde_json::Value>,
    /// The backend's handles for the announcing line.
    pub(crate) handles: Vec<Handle>,
}

/// Set up the next generation on `backend`, falling back to `file` when it
/// fails. `None` when even the frames file can't be created (reported).
pub(crate) fn setup(
    ctx: &mut Ctx<'_>,
    backend: Option<usize>,
    format: Format,
    size: Size,
    slots: u32,
) -> Option<Setup> {
    *ctx.generation += 1;
    let generation = *ctx.generation;
    let chosen = backend.and_then(|index| ctx.backends.get_mut(index).map(|gpu| (index, gpu)));
    if let Some((index, gpu)) = chosen {
        let layout = Layout::new(gpu.profile(), format, size, slots);
        match gpu.create(generation, &layout) {
            Ok(extra) => {
                return Some(Setup {
                    layout,
                    backend: Some(index),
                    file: None,
                    extra,
                    handles: gpu.take_handles(),
                });
            }
            Err(error) => ctx.out.problem(
                ErrorCode::Backend,
                format!(
                    "the {} profile could not set up generation {generation}: {error}",
                    layout.profile
                ),
                "the view uses the file profile instead; nothing to change in the app",
            ),
        }
    }
    let layout = Layout::new("file", format, size, slots);
    match ctx.store.create(generation, &layout) {
        Ok(path) => Some(Setup {
            layout,
            backend: None,
            file: Some(path),
            extra: Map::new(),
            handles: Vec::new(),
        }),
        Err(error) => {
            ctx.out.problem(
                ErrorCode::Io,
                format!("the host could not create the frames file: {error}"),
                "check that the temp folder is writable and has room; this is not the app's fault",
            );
            None
        }
    }
}

/// A frame held while the view is hidden.
#[derive(Debug, Clone, PartialEq)]
struct Held {
    /// Its slot.
    slot: u32,
    /// Its seq.
    seq: u64,
    /// Its damage.
    damage: Option<Vec<Rect>>,
}

/// A connection after `welcome`.
#[derive(Debug)]
pub(crate) struct Live {
    /// The current generation's layout.
    pub(crate) layout: Layout,
    /// The current generation.
    pub(crate) generation: u64,
    /// The GPU backend carrying frames, or `None` for `file`.
    backend: Option<usize>,
    /// Per slot: whether the app owns it.
    owned: Vec<bool>,
    /// Frames held while hidden, oldest first.
    held: Vec<Held>,
    /// The last frame's seq; 0 before the first.
    last_seq: u64,
    /// The newest copied frame not yet presented.
    awaiting: Option<u64>,
    /// A `shown` withheld while hidden.
    withheld: Option<u64>,
    /// The least time between two `shown`s, when the rate is capped.
    pub(crate) pace: Option<Duration>,
    /// When the last `shown` went.
    last_shown: Option<Instant>,
    /// A `shown` withheld by the cap.
    paced: Option<u64>,
    /// When the last frame arrived, or the view was last shown.
    last_frame: Instant,
    /// Whether the view is stalled.
    pub(crate) stalled: bool,
    /// Whether the next copy must be whole: the first of a generation.
    needs_full: bool,
    /// Frames for replaced generations since the last resize.
    stale: u32,
    /// Frames copied, then replaced before they were presented.
    dropped: u64,
    /// The emit throttle.
    pub(crate) emits: Throttle,
}

impl Live {
    /// A live connection on `setup`'s generation.
    pub(crate) fn new(setup: &Setup, generation: u64, emits: Throttle, now: Instant) -> Self {
        Self {
            owned: vec![true; setup.layout.slots as usize],
            layout: setup.layout.clone(),
            generation,
            backend: setup.backend,
            held: Vec::new(),
            last_seq: 0,
            awaiting: None,
            withheld: None,
            pace: None,
            last_shown: None,
            paced: None,
            last_frame: now,
            stalled: false,
            needs_full: true,
            stale: 0,
            dropped: 0,
            emits,
        }
    }

    /// The `welcome` announcing this connection.
    pub(crate) fn welcome(&self, setup: Setup) -> HostMsg {
        HostMsg::Welcome(crate::proto::Welcome {
            v: crate::proto::VERSION,
            profile: self.layout.profile.clone(),
            format: self.layout.format,
            width: self.layout.width,
            height: self.layout.height,
            scale: self.layout.scale,
            stride: self.layout.stride,
            slots: self.layout.slots,
            file: setup.file,
            slot_bytes: self.layout.slot_bytes,
            generation: self.generation,
            extra: setup.extra,
        })
    }

    /// Move to a new generation at `size`, on the current profile.
    pub(crate) fn resize(&mut self, size: Size, ctx: &mut Ctx<'_>) -> Result<(), Fatal> {
        self.regenerate(size, self.backend, ctx)
    }

    /// Move to a new generation at `size`, on `backend`.
    fn regenerate(
        &mut self,
        size: Size,
        backend: Option<usize>,
        ctx: &mut Ctx<'_>,
    ) -> Result<(), Fatal> {
        let Some(mut setup) = setup(ctx, backend, self.layout.format, size, self.layout.slots)
        else {
            return Err(Fatal {
                reason: EndReason::Io,
                bye: ByeReason::Closed,
            });
        };
        let profile =
            (setup.layout.profile != self.layout.profile).then(|| setup.layout.profile.clone());
        self.generation = *ctx.generation;
        self.layout = setup.layout;
        self.backend = setup.backend;
        self.dropped += self.held.len() as u64;
        self.held.clear();
        self.owned.fill(true);
        self.needs_full = true;
        self.stale = 0;
        let handles = std::mem::take(&mut setup.handles);
        let resize = HostMsg::Resize(Resize {
            width: self.layout.width,
            height: self.layout.height,
            scale: self.layout.scale,
            stride: self.layout.stride,
            slot_bytes: self.layout.slot_bytes,
            file: setup.file,
            generation: self.generation,
            profile,
            extra: setup.extra,
        });
        ctx.out.send_with(&resize, handles);
        Ok(())
    }

    /// Take in a `frame`.
    pub(crate) fn frame(
        &mut self,
        frame: Frame,
        now: Instant,
        visible: bool,
        ctx: &mut Ctx<'_>,
    ) -> Result<(), Fatal> {
        if frame.generation < self.generation {
            self.stale_frame(&frame, ctx.out);
            return Ok(());
        }
        if frame.generation > self.generation {
            ctx.out.problem(
                ErrorCode::BadFrame,
                format!(
                    "frame seq {} is tagged generation {}, which the host hasn't sent; the current one is {}",
                    frame.seq, frame.generation, self.generation
                ),
                "tag each frame with the generation from the latest welcome or resize",
            );
            return Ok(());
        }
        match self.owned.get(frame.slot as usize).copied() {
            None => {
                ctx.out.problem(
                    ErrorCode::BadFrame,
                    format!(
                        "frame seq {} names slot {}, but the view's slots are 0 to {}",
                        frame.seq,
                        frame.slot,
                        self.layout.slots - 1
                    ),
                    "use only the slots welcome gave you",
                );
                return Ok(());
            }
            Some(false) => {
                ctx.out.problem(
                    ErrorCode::BadFrame,
                    format!(
                        "frame seq {} uses slot {}, which is the host's until it sends release",
                        frame.seq, frame.slot
                    ),
                    "after sending a frame, wait for {\"t\":\"release\"} on that slot before writing it again",
                );
                return Ok(());
            }
            Some(true) => {}
        }
        let expected = self.last_seq + 1;
        self.last_seq = frame.seq;
        if let Some(problem) = self.check(&frame, expected) {
            ctx.out.events.push(Event::Error(problem));
            ctx.out.send(&HostMsg::Release { slot: frame.slot });
            return Ok(());
        }
        self.set_owned(frame.slot, false);
        self.last_frame = now;
        self.stalled = false;
        let held = Held {
            slot: frame.slot,
            seq: frame.seq,
            damage: frame.damage,
        };
        if visible {
            self.show(held, ctx)
        } else {
            self.held.push(held);
            Ok(())
        }
    }

    /// The problem with an owned slot's frame's seq or damage, if any.
    fn check(&self, frame: &Frame, expected: u64) -> Option<Problem> {
        if frame.seq != expected {
            return Some(Problem::new(
                ErrorCode::BadFrame,
                format!("frame seq {} should be {expected}", frame.seq),
                "seq starts at 1 on each connection and goes up by one per frame",
            ));
        }
        let damage = frame.damage.as_deref().unwrap_or_default();
        if damage.len() > MAX_DAMAGE {
            return Some(Problem::new(
                ErrorCode::BadFrame,
                format!(
                    "frame seq {} has {} damage rects; the limit is {MAX_DAMAGE}",
                    frame.seq,
                    damage.len()
                ),
                "merge rects, or leave damage out to mean the whole frame",
            ));
        }
        let (width, height) = (self.layout.width, self.layout.height);
        damage.iter().find(|rect| !rect.fits(width, height)).map(|rect| {
            Problem::new(
                ErrorCode::BadFrame,
                format!(
                    "frame seq {} has damage [{}, {}, {}, {}] outside the {width}x{height} frame",
                    frame.seq, rect.x, rect.y, rect.w, rect.h
                ),
                "each rect is [x, y, w, h] with w and h above 0, x + w <= width and y + h <= height",
            )
        })
    }

    /// Note a frame for a replaced generation. Up to `slots` of them can
    /// be in flight when a resize lands; more is a bug in the app.
    fn stale_frame(&mut self, frame: &Frame, out: &mut Outbox) {
        self.last_seq = self.last_seq.max(frame.seq);
        self.stale += 1;
        if self.stale == self.layout.slots + 1 {
            out.problem(
                ErrorCode::StaleGeneration,
                format!(
                    "frames keep arriving tagged generation {}, but the current one is {}; they are ignored",
                    frame.generation, self.generation
                ),
                "on resize, stop using the old file, map the new one and tag frames with its generation",
            );
        }
    }

    /// Copy or hand over a frame, release its slot and announce it.
    fn show(&mut self, held: Held, ctx: &mut Ctx<'_>) -> Result<(), Fatal> {
        let damage = if self.needs_full { None } else { held.damage };
        let gpu = self.backend.and_then(|index| ctx.backends.get_mut(index));
        let Some(gpu) = gpu else {
            return match ctx.store.copy(held.slot, damage.as_deref()) {
                Ok(()) => {
                    self.announce(held.slot, held.seq, damage, ctx.out);
                    Ok(())
                }
                Err(error) => {
                    ctx.out.problem(
                        ErrorCode::FramesFile,
                        error,
                        "keep the frames file exactly slots × slot_bytes long; write pixels into it, never truncate or resize it",
                    );
                    Err(Fatal {
                        reason: EndReason::FramesFile,
                        bye: ByeReason::Closed,
                    })
                }
            };
        };
        match gpu.frame(held.slot, damage.as_deref()) {
            Ok(()) => {
                self.announce(held.slot, held.seq, damage, ctx.out);
                Ok(())
            }
            Err(error) => {
                ctx.out.problem(
                    ErrorCode::Backend,
                    format!(
                        "the {} profile failed on frame seq {}: {error}",
                        self.layout.profile, held.seq
                    ),
                    "the view falls back to the file profile with a resize; follow it",
                );
                let size = Size::new(self.layout.width, self.layout.height, self.layout.scale);
                self.regenerate(size, None, ctx)
            }
        }
    }

    /// A frame is in: release its slot and tell the embedder.
    fn announce(&mut self, slot: u32, seq: u64, damage: Option<Vec<Rect>>, out: &mut Outbox) {
        self.needs_full = false;
        self.set_owned(slot, true);
        out.send(&HostMsg::Release { slot });
        if self.awaiting.replace(seq).is_some() {
            self.dropped += 1;
        }
        out.events.push(Event::FrameReady(FrameReady {
            slot,
            generation: self.generation,
            seq,
            damage,
            layout: self.layout.clone(),
            dropped: self.dropped,
        }));
    }

    /// Set whether the app owns `slot`.
    fn set_owned(&mut self, slot: u32, owned: bool) {
        let _ = self
            .owned
            .get_mut(slot as usize)
            .map(|entry| std::mem::replace(entry, owned));
    }

    /// The embedder put frame `seq` on screen at `now`. Its `shown` goes
    /// at once, or once the rate cap's gap has passed ([`Live::paced`]),
    /// or when the view is shown again.
    pub(crate) fn presented(&mut self, seq: u64, visible: bool, now: Instant, out: &mut Outbox) {
        if self.awaiting != Some(seq) {
            return;
        }
        self.awaiting = None;
        if !visible {
            self.withheld = Some(seq);
        } else if self.pace_due().is_some_and(|due| due > now) {
            self.paced = Some(seq);
        } else {
            self.shown(seq, now, out);
        }
    }

    /// Send `shown` for `seq` at `now`.
    fn shown(&mut self, seq: u64, now: Instant, out: &mut Outbox) {
        self.last_shown = Some(now);
        out.send(&HostMsg::Shown { seq });
    }

    /// When the cap next lets a `shown` go, if it holds one back now.
    fn pace_due(&self) -> Option<Instant> {
        Some(self.last_shown? + self.pace?)
    }

    /// The `shown` the cap held back, once its gap has passed by `now`,
    /// while the view is `visible`; a hidden view keeps it until shown.
    pub(crate) fn paced(&mut self, now: Instant, visible: bool) -> Option<u64> {
        let due = self.pace_deadline(visible).is_some_and(|due| due <= now);
        let seq = self.paced.filter(|_| due)?;
        self.paced = None;
        self.last_shown = Some(now);
        Some(seq)
    }

    /// When a `shown` the cap held back goes, while the view is `visible`.
    pub(crate) fn pace_deadline(&self, visible: bool) -> Option<Instant> {
        self.paced.filter(|_| visible).and(self.pace_due())
    }

    /// The view was shown again: send what was withheld and copy what was
    /// held.
    pub(crate) fn shown_again(&mut self, now: Instant, ctx: &mut Ctx<'_>) -> Result<(), Fatal> {
        self.last_frame = now;
        if let Some(seq) = self.withheld.take() {
            ctx.out.send(&HostMsg::Shown { seq });
        }
        while !self.held.is_empty() {
            let held = self.held.remove(0);
            self.show(held, ctx)?;
        }
        Ok(())
    }

    /// Mark the view stalled once it has gone `stall` without a frame
    /// while visible; `true` when it just became stalled.
    pub(crate) fn check_stall(
        &mut self,
        now: Instant,
        visible: bool,
        stall: std::time::Duration,
    ) -> bool {
        let due = self
            .stall_deadline(visible, stall)
            .is_some_and(|due| due <= now);
        self.stalled |= due;
        due
    }

    /// When the view stalls, if it is waiting for a frame while visible.
    pub(crate) fn stall_deadline(
        &self,
        visible: bool,
        stall: std::time::Duration,
    ) -> Option<Instant> {
        (visible && !self.stalled).then_some(self.last_frame + stall)
    }
}
