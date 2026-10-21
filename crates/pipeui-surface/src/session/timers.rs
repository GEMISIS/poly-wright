//! The session's small clocks: the message [`Rate`] window, the resize
//! [`Debounce`], and the per-port emit [`Throttle`].

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use crate::model::{PortData, Size};

/// Counts messages in fixed one-second windows.
#[derive(Debug, Clone)]
pub(crate) struct Rate {
    /// When the current window opened.
    start: Instant,
    /// Messages in it so far.
    count: u32,
}

impl Rate {
    /// A window opening at `now`.
    pub(crate) fn new(now: Instant) -> Self {
        Self {
            start: now,
            count: 0,
        }
    }

    /// Count one message; `true` when the window now holds more than
    /// `limit`.
    pub(crate) fn hit(&mut self, now: Instant, limit: u32) -> bool {
        if now.duration_since(self.start) >= Duration::from_secs(1) {
            *self = Self::new(now);
        }
        self.count += 1;
        self.count > limit
    }
}

/// The first request goes at once; later ones within `window` wait for a
/// quiet `window` and only the latest goes.
#[derive(Debug, Clone)]
pub(crate) struct Debounce {
    /// The quiet period.
    window: Duration,
    /// When a size last went.
    last: Option<Instant>,
    /// The size waiting, and when it goes.
    pending: Option<(Size, Instant)>,
}

impl Debounce {
    /// A debounce with a `window` trailing edge.
    pub(crate) fn new(window: Duration) -> Self {
        Self {
            window,
            last: None,
            pending: None,
        }
    }

    /// Ask for `size`: it comes back when it should apply now.
    pub(crate) fn request(&mut self, size: Size, now: Instant) -> Option<Size> {
        let quiet = self
            .last
            .is_none_or(|last| now.duration_since(last) >= self.window);
        if quiet && self.pending.is_none() {
            self.last = Some(now);
            return Some(size);
        }
        self.pending = Some((size, now + self.window));
        None
    }

    /// The waiting size, once its time has come.
    pub(crate) fn poll(&mut self, now: Instant) -> Option<Size> {
        let (size, due) = self.pending?;
        (due <= now).then(|| {
            self.pending = None;
            self.last = Some(now);
            size
        })
    }

    /// Drop the waiting size and return it.
    pub(crate) fn take(&mut self) -> Option<Size> {
        self.pending.take().map(|(size, _)| size)
    }

    /// When the waiting size goes.
    pub(crate) fn deadline(&self) -> Option<Instant> {
        self.pending.map(|(_, due)| due)
    }
}

/// An emit waiting for its port's gap to pass.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Emit {
    /// The port.
    pub(crate) port: String,
    /// The value's mime.
    pub(crate) mime: String,
    /// The value.
    pub(crate) data: PortData,
}

/// Per port: at most one emit per `gap`, the latest kept.
#[derive(Debug, Clone)]
pub(crate) struct Throttle {
    /// The gap.
    gap: Duration,
    /// Per port: when one last went, and the one waiting.
    ports: BTreeMap<String, (Instant, Option<Emit>)>,
}

impl Throttle {
    /// A throttle with `gap` between emits on a port.
    pub(crate) fn new(gap: Duration) -> Self {
        Self {
            gap,
            ports: BTreeMap::new(),
        }
    }

    /// Offer `emit`: it comes back when it should go now. Otherwise it
    /// replaces any emit already waiting on its port.
    pub(crate) fn offer(&mut self, emit: Emit, now: Instant) -> Option<Emit> {
        match self.ports.get_mut(&emit.port) {
            Some((last, waiting)) if now.duration_since(*last) < self.gap => {
                *waiting = Some(emit);
                None
            }
            _ => {
                self.ports.insert(emit.port.clone(), (now, None));
                Some(emit)
            }
        }
    }

    /// The waiting emits whose gap has passed.
    pub(crate) fn poll(&mut self, now: Instant) -> Vec<Emit> {
        let gap = self.gap;
        let mut due = Vec::new();
        for (last, waiting) in self.ports.values_mut() {
            if waiting.is_some() && now.duration_since(*last) >= gap {
                *last = now;
                due.extend(waiting.take());
            }
        }
        due
    }

    /// When the next waiting emit goes.
    pub(crate) fn deadline(&self) -> Option<Instant> {
        self.ports
            .values()
            .filter(|(_, waiting)| waiting.is_some())
            .map(|(last, _)| *last + self.gap)
            .min()
    }
}
