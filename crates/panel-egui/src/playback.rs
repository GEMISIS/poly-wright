//! The playhead's clock. A timeline component's saved [`Playback`] (in
//! [`panel_spec::ViewState::playback`]) only changes when the user plays,
//! pauses, steps or scrubs; while it plays, where it is now is worked out
//! from when it started, so playing never rewrites the view state every
//! frame. The start is kept in egui's memory, which a restart forgets:
//! the playhead then resumes from its saved place.

use egui::{Context, Id};
use panel_spec::slice::Playback;

/// When a saved playback started playing, by the input clock.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Anchor {
    /// The saved playback it started from.
    saved: Playback,
    /// The input clock then, in seconds.
    since: f64,
}

/// Where the playhead saved as `saved` is now: the saved place while
/// paused, and that plus the time since it started while playing. `key`
/// names the clock (one per component instance).
pub fn live(ctx: &Context, key: Id, saved: Playback) -> Playback {
    live_at(ctx, key, saved, ctx.input(|input| input.time))
}

/// [`live`], with the input clock reading `now`.
fn live_at(ctx: &Context, key: Id, saved: Playback, now: f64) -> Playback {
    if !saved.playing {
        ctx.data_mut(|data| data.remove::<Anchor>(key));
        return saved;
    }
    let anchor = ctx.data_mut(|data| {
        let anchor = data
            .get_temp::<Anchor>(key)
            .filter(|anchor| anchor.saved == saved)
            .unwrap_or(Anchor { saved, since: now });
        data.insert_temp(key, anchor);
        anchor
    });
    let elapsed = ((now - anchor.since).max(0.0) * 1000.0) as u64;
    Playback {
        position_ms: saved.position_ms + elapsed,
        playing: true,
    }
}

/// `position` within a looping timeline `duration` long (0 when it has
/// no length).
pub fn looped(position: u64, duration: u64) -> u64 {
    position.checked_rem(duration).unwrap_or(0)
}

/// A time as `m:ss.t`.
pub fn clock(ms: u64) -> String {
    let tenths = ms / 100;
    format!("{}:{:02}.{}", tenths / 600, (tenths / 10) % 60, tenths % 10)
}

#[cfg(test)]
mod tests;
