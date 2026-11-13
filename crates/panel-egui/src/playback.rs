//! The playhead's clock. A timeline component's saved [`Playback`] (in
//! [`panel_spec::ViewState::playback`]) only changes when the user plays,
//! pauses, steps or scrubs; while it plays, where it is now is worked out
//! from when it started, so playing never rewrites the view state every
//! frame. The start is kept in egui's memory, which a restart forgets:
//! the playhead then resumes from its saved place.
//!
//! While the host plays the timeline's sound, the playhead is where the
//! sound is ([`Heard::Playing`]), so the two never drift; when the sound
//! stops of itself (its end, another sound started), the playhead rests
//! where it stopped ([`Heard::Stopped`]), saved.

use egui::{Context, Id};
use panel_spec::slice::Playback;

/// What the host hears of a timeline's sound ([`crate::ViewHost::heard`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Heard {
    /// It plays, this many milliseconds in.
    Playing(u64),
    /// It stopped of itself this many milliseconds in.
    Stopped(u64),
}

/// What a gesture on a timeline (its transport's buttons and knob, a
/// click on it) does to its sound, for the host to follow: what moves the
/// sound is a gesture the user made, never the view state as it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Press {
    /// Play from this far in: Play pressed, or the playhead moved (a
    /// seek, the knob let go) while it plays.
    Play(u64),
    /// Be quiet: Pause, a step, a seek while paused, or the knob taken
    /// hold of.
    Stop,
}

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

/// Where the playhead saved as `saved` is now, with what the host hears
/// of its sound: the sound's place while it plays, else the clock's
/// ([`live`]). The second is `true` when the sound stopped of itself: the
/// playhead rests where it stopped, which is to be saved.
pub fn followed(ctx: &Context, key: Id, saved: Playback, heard: Option<Heard>) -> (Playback, bool) {
    match heard.filter(|_| saved.playing) {
        Some(Heard::Playing(ms)) => (
            Playback {
                position_ms: ms,
                playing: true,
            },
            false,
        ),
        Some(Heard::Stopped(ms)) => (
            Playback {
                position_ms: ms,
                playing: false,
            },
            true,
        ),
        None => (live(ctx, key, saved), false),
    }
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
